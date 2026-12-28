//! コマンドライン引数の定義

use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// 出力ディレクトリの既定値
pub(crate) const DEFAULT_OUTPUT_DIR: &str = "./test-output";

#[derive(Parser)]
#[command(name = "anneal", version, about = "Application Testing Framework")]
pub(crate) struct Cli {
    #[arg(short, long, default_value = DEFAULT_OUTPUT_DIR)]
    pub(crate) output: PathBuf,

    #[arg(short, long, default_value = "info")]
    pub(crate) log_level: String,

    #[command(subcommand)]
    pub(crate) command: Commands,
}

#[derive(Subcommand)]
pub(crate) enum Commands {
    /// Web E2Eテストを実行
    Web {
        #[arg(short, long)]
        url: String,
        #[arg(long)]
        no_headless: bool,
        #[arg(long)]
        no_screenshot: bool,
    },
    /// ネイティブアプリ E2Eテストを実行
    Native {
        #[arg(short, long)]
        executable: PathBuf,
        #[arg(long)]
        args: Vec<String>,
        #[arg(long)]
        no_screenshot: bool,
    },
    /// WebAPIテストを実行
    Api {
        #[arg(short, long)]
        base_url: String,
        #[arg(short, long)]
        test_file: Option<PathBuf>,
    },
    /// 静的解析を実行
    Static {
        #[arg(short, long, default_value = "src/**/*.rs")]
        pattern: String,
        #[arg(short, long)]
        rules: Option<String>,
    },
    /// テスト定義ファイルから実行
    Run {
        #[arg(short, long)]
        file: PathBuf,
        #[arg(short, long)]
        tags: Option<String>,
        #[arg(short, long)]
        profile: Option<String>,
    },
    /// テスト定義ファイルの検証のみ（dry-run）
    DryRun {
        #[arg(short, long)]
        file: PathBuf,
        #[arg(short, long)]
        profile: Option<String>,
    },
    /// ファイル変更を監視して自動再実行
    Watch {
        #[arg(short, long)]
        file: PathBuf,
        #[arg(short, long)]
        dir: Option<PathBuf>,
        #[arg(short, long)]
        tags: Option<String>,
        #[arg(short, long)]
        profile: Option<String>,
    },
    /// 全テストを実行（定義ファイル自動検出）
    RunAll {
        #[arg(short, long)]
        config: Option<PathBuf>,
    },
    /// アプリ操作を録画してテスト定義ファイルを自動生成
    Record {
        /// テスト対象実行ファイル
        #[arg(short, long)]
        executable: PathBuf,
        /// アプリへの起動引数
        #[arg(long)]
        args: Vec<String>,
        /// 出力ファイル (.yaml / .toml / .json)
        #[arg(short = 'o', long, default_value = "recorded.yaml")]
        output_file: PathBuf,
        /// テスト名 (YAML 内 name フィールド)
        #[arg(short = 'n', long, default_value = "Recorded Test")]
        name: String,
        /// アプリ起動後の待機秒数 (録画開始まで)
        #[arg(long, default_value = "5")]
        launch_wait: u64,
    },
    /// ソースコード/設計書からテスト定義ファイルを自動生成
    Generate {
        /// Rustソースディレクトリ
        #[arg(long)]
        source: Option<PathBuf>,
        /// Webフレームワーク (axum, actix-web, rocket)
        #[arg(long)]
        framework: Option<String>,
        /// OpenAPI/Swagger仕様ファイル
        #[arg(long)]
        openapi: Option<PathBuf>,
        /// Tauriプロジェクトディレクトリ
        #[arg(long)]
        tauri: Option<PathBuf>,
        /// HTMLディレクトリ
        #[arg(long)]
        html: Option<PathBuf>,
        /// 設計書 (Markdown)
        #[arg(long)]
        doc: Option<PathBuf>,
        /// 自動検出モード（プロジェクトを走査して最適な方法を選択）
        #[arg(long)]
        auto: bool,
        /// APIテストのベースURL
        #[arg(long, default_value = "http://localhost:3000")]
        base_url: String,
        /// 出力ファイルパス
        #[arg(long, default_value = "generated-tests.yaml")]
        output_file: PathBuf,
        /// 出力フォーマット (yaml, toml, json) 未指定時は拡張子から判別
        #[arg(long)]
        format: Option<String>,
    },
}
