//! 録画メインループ
//!
//! - ターゲットアプリを起動
//! - rdev で OS グローバルイベントを受信（別スレッド）
//! - mpsc チャネル経由でイベントを翻訳器に流す
//! - Ctrl+Alt+Q で停止 → YAML 出力

use crate::translator::Translator;
use anneal_core::config::{
    GlobalSettings, NativeTestDef, ProfileOverrides, TestDefinition, TestHooks,
};
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// 録画オプション
#[derive(Debug, Clone)]
pub struct RecorderOptions {
    /// テスト対象実行ファイル
    pub executable: PathBuf,
    /// 起動引数
    pub args: Vec<String>,
    /// 出力 YAML ファイル
    pub output: PathBuf,
    /// テスト名（YAML内の name フィールド）
    pub test_name: String,
    /// アプリ起動後の待機秒数（録画開始まで）
    pub launch_wait_secs: u64,
}

/// 録画を開始
pub fn record(opts: RecorderOptions) -> Result<()> {
    println!("================================================================");
    println!("  Anneal Recorder - 操作レコーディング");
    println!("================================================================");
    println!("  対象実行ファイル: {}", opts.executable.display());
    println!("  出力先: {}", opts.output.display());
    println!();
    println!("  操作:");
    println!("    [F12]         スクリーンショットマーカーを挿入");
    println!("    [Ctrl+Alt+Q]  録画停止 & YAML 保存");
    println!();
    println!("================================================================");

    // 1. アプリ起動
    let mut child = launch_app(&opts.executable, &opts.args)?;
    println!("アプリを起動しました (PID: {})", child.id());
    println!("起動待機中... ({}秒)", opts.launch_wait_secs);
    thread::sleep(Duration::from_secs(opts.launch_wait_secs));

    println!();
    println!("[録画開始] 操作を行ってください。Ctrl+Alt+Q で停止します。");
    println!();

    // 2. rdev リスナーを別スレッドで起動
    let (tx, rx) = mpsc::channel();
    let listener_handle = thread::spawn(move || {
        if let Err(e) = rdev::listen(move |event| {
            // エラー時は単に無視（チャネルが閉じられた場合など）
            let _ = tx.send(event);
        }) {
            tracing::error!("rdev::listen エラー: {:?}", e);
        }
    });

    // 3. メインループ: イベントを翻訳
    let mut translator = Translator::new();
    loop {
        // タイムアウト付きで受信（停止検出のため定期的にループを回す）
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(event) => {
                translator.process(event);
                if translator.stopped {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    translator.finalize();

    println!();
    println!(
        "[録画停止] {} アクションを記録しました",
        translator.actions.len()
    );
    println!("録画時間: {:.1}秒", translator.elapsed().as_secs_f64());

    // 4. アプリ終了
    let _ = child.kill();
    let _ = child.wait();

    // 5. リスナースレッドはバックグラウンドのままにする (rdev::listen は本来終了不可)
    drop(listener_handle);

    // 6. YAML 出力
    write_test_definition(&opts, &translator.actions)?;

    println!("YAML を保存しました: {}", opts.output.display());
    Ok(())
}

fn launch_app(executable: &Path, args: &[String]) -> Result<Child> {
    let resolved = if executable.is_relative() {
        let abs = std::env::current_dir().unwrap_or_default().join(executable);
        if abs.exists() {
            abs
        } else {
            executable.to_path_buf()
        }
    } else {
        executable.to_path_buf()
    };

    if !resolved.exists() {
        anyhow::bail!(
            "実行ファイルが見つかりません: {} (resolved: {})",
            executable.display(),
            resolved.display()
        );
    }

    Command::new(&resolved)
        .args(args)
        .spawn()
        .with_context(|| format!("アプリの起動に失敗: {}", resolved.display()))
}

fn write_test_definition(
    opts: &RecorderOptions,
    actions: &[anneal_core::config::NativeAction],
) -> Result<()> {
    let settings = GlobalSettings {
        report_formats: vec!["json".to_string(), "html".to_string()],
        ..Default::default()
    };

    let test_def = TestDefinition {
        name: opts.test_name.clone(),
        description: Some(format!(
            "Auto-recorded by anneal recorder at {}",
            jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S")
        )),
        settings,
        profiles: HashMap::<String, ProfileOverrides>::new(),
        hooks: TestHooks::default(),
        web_tests: vec![],
        native_tests: vec![NativeTestDef {
            name: format!("{} - recorded", opts.test_name),
            description: Some("録画された操作シーケンス".to_string()),
            executable: opts.executable.clone(),
            args: opts.args.clone(),
            launch_wait_secs: opts.launch_wait_secs,
            tags: vec!["recorded".to_string()],
            retry: None,
            actions: actions.to_vec(),
            data_provider: None,
        }],
        api_tests: vec![],
        static_analysis: None,
    };

    // 拡張子で形式を判別
    let yaml_str = match opts.output.extension().and_then(|e| e.to_str()) {
        Some("toml") => toml::to_string_pretty(&test_def).context("TOML シリアライズに失敗")?,
        Some("json") => {
            serde_json::to_string_pretty(&test_def).context("JSON シリアライズに失敗")?
        }
        _ => serde_norway::to_string(&test_def).context("YAML シリアライズに失敗")?,
    };

    if let Some(parent) = opts.output.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    std::fs::write(&opts.output, yaml_str)
        .with_context(|| format!("ファイル書き込みに失敗: {}", opts.output.display()))?;

    Ok(())
}
