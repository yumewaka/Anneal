use anneal_core::config::{WebAction, WebAssertion, WebTestDef};
use anneal_core::types::{TestCase, TestContext, TestOutcome, TestResult};
use anneal_core::Screenshot;
use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::detection::DetectionOptions;
use chromiumoxide::error::CdpError;
use chromiumoxide::page::Page;
use futures::StreamExt;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// プロファイル削除の再試行回数と間隔
const PROFILE_REMOVE_ATTEMPTS: u32 = 10;
const PROFILE_REMOVE_INTERVAL: Duration = Duration::from_millis(300);

/// Webブラウザ E2E テストクライアント
///
/// 使い終わったら [`WebTestClient::close`] を呼ぶこと。呼ばずに破棄すると、ブラウザは
/// 強制終了されるが、専用プロファイルの一時ディレクトリが削除できずに残ることがある。
pub struct WebTestClient {
    browser: Browser,
    _handle: tokio::task::JoinHandle<()>,
    // 起動ごとの専用プロファイル。共通のプロファイルを使うと、同時に実行した anneal の
    // ブラウザ同士がぶつかり、後から起動した側がすぐ終了してしまう
    profile_dir: TempDir,
}

impl WebTestClient {
    pub async fn new() -> anneal_core::Result<Self> {
        Self::with_config(true).await
    }

    pub async fn with_config(headless: bool) -> anneal_core::Result<Self> {
        Self::with_browser_args(headless, &[]).await
    }

    /// ブラウザに追加の起動引数を渡して起動する
    ///
    /// 引数はコマンドラインと同じ形で書く（例: `--no-sandbox`、`--window-size=1280,720`）。
    ///
    /// # Errors
    /// 一時プロファイルの作成やブラウザの起動に失敗した場合
    pub async fn with_browser_args(
        headless: bool,
        browser_args: &[String],
    ) -> anneal_core::Result<Self> {
        let profile_dir = tempfile::Builder::new()
            .prefix("anneal-browser-")
            .tempdir()
            .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?;

        // Edge は自動検出しない。起動用プロセスが別の Edge に処理を渡してすぐ終了する環境では
        // 起動失敗になるうえ、裏で Edge が残るため。Edge を使うときは環境変数 CHROME で指定する
        let detection = DetectionOptions {
            msedge: false,
            ..DetectionOptions::default()
        };
        // chromiumoxide は既定でヘッドレスなので、画面を出すときは明示的に指定する
        let mut builder = BrowserConfig::builder()
            .chrome_detection(detection)
            .user_data_dir(profile_dir.path());
        builder = if headless {
            builder.new_headless_mode()
        } else {
            builder.with_head()
        };
        // chromiumoxide は引数名の先頭に "--" を付けるため、外してから渡す
        for arg in browser_args {
            let arg = arg.trim_start_matches("--");
            builder = match arg.split_once('=') {
                Some((key, value)) => builder.arg((key, value)),
                None => builder.arg(arg),
            };
        }
        let config = builder
            .build()
            .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?;

        let (browser, mut handler) = Browser::launch(config)
            .await
            .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?;

        // ブラウザからの通知を受け取り続ける。読めない通知（chromiumoxide の定義に無い、
        // 新しい Chrome の通知など）で抜けると、以後のページ操作がすべて失敗するので、飛ばして続ける。
        // 通信路の異常（ブラウザの終了・切断）は回復しないので抜ける。抜けずにいると、
        // 以後のページ操作が応答を待ったまま止まり、テストが終わらなくなる。
        let handle = tokio::spawn(async move {
            while let Some(event) = handler.next().await {
                match event {
                    Ok(()) => {}
                    Err(e @ (CdpError::Ws(_) | CdpError::Io(_))) => {
                        tracing::debug!("browser connection closed: {e}");
                        break;
                    }
                    Err(e) => tracing::debug!("browser event skipped: {e}"),
                }
            }
        });

        Ok(Self {
            browser,
            _handle: handle,
            profile_dir,
        })
    }

    /// ブラウザを終了し、専用プロファイルの一時ディレクトリを削除する
    ///
    /// 終了や削除に失敗しても、テスト結果には影響しないので警告ログに留める。
    pub async fn close(self) {
        let Self {
            mut browser,
            profile_dir,
            ..
        } = self;
        let start = Instant::now();

        // 終了要求が通らない（ブラウザが既に落ちている等）場合はプロセスを強制終了する
        if let Err(e) = browser.close().await {
            tracing::debug!("browser close request failed: {}", e);
            if let Some(Err(e)) = browser.kill().await {
                tracing::warn!("Failed to kill browser: {}", e);
            }
        }
        tracing::debug!("browser close requested in {:?}", start.elapsed());
        if let Err(e) = browser.wait().await {
            tracing::warn!("Failed to wait for browser exit: {}", e);
        }
        tracing::debug!("browser exited in {:?}", start.elapsed());

        remove_profile_dir(&profile_dir.keep()).await;
        tracing::debug!("browser closed in {:?}", start.elapsed());
    }

    /// 新しいタブで URL を開く
    ///
    /// # Errors
    /// タブを作れない場合や、接続できないなどでページを読み込めない場合
    pub async fn new_page(&self, url: &str) -> anneal_core::Result<Page> {
        // Browser::new_page(url) は読み込みの失敗（接続拒否など）をエラーにしないため、
        // 空のタブを作ってから goto で開き、失敗を検出する
        let page = self
            .browser
            .new_page("about:blank")
            .await
            .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?;
        if let Err(e) = page.goto(url).await {
            // 開けなかったタブは閉じる。閉じられなくてもブラウザ終了時に消えるので、結果は捨ててよい
            let _ = page.close().await;
            return Err(anneal_core::AppTestError::Browser(e.to_string()));
        }
        Ok(page)
    }

    pub async fn take_screenshot(
        &self,
        page: &Page,
        label: &str,
    ) -> anneal_core::Result<Screenshot> {
        let png_data = page
            .screenshot(
                chromiumoxide::page::ScreenshotParams::builder()
                    .full_page(true)
                    .build(),
            )
            .await
            .map_err(|e| anneal_core::AppTestError::Screenshot(e.to_string()))?;

        let image = image::load_from_memory(&png_data)
            .map_err(|e| anneal_core::AppTestError::Screenshot(e.to_string()))?;

        Ok(Screenshot::new(image, label))
    }

    /// テスト定義からWeb E2Eテストを実行
    pub async fn run_test_def(
        &self,
        test_def: &WebTestDef,
        ctx: &TestContext,
    ) -> anneal_core::Result<TestResult> {
        self.run_test_def_with_baseline(test_def, ctx, None).await
    }

    /// テスト定義からWeb E2Eテストを実行（ベースライン比較付き）
    pub async fn run_test_def_with_baseline(
        &self,
        test_def: &WebTestDef,
        ctx: &TestContext,
        baseline: Option<&anneal_core::BaselineManager>,
    ) -> anneal_core::Result<TestResult> {
        let start = Instant::now();
        let started_at = jiff::Timestamp::now();
        let mut screenshots: Vec<PathBuf> = Vec::new();
        let ss_dir = ctx.output_dir.join("screenshots");

        // ページを開く。開けなければこのテストを ERROR とし、実行全体は止めない
        let page = match self.new_page(&test_def.url).await {
            Ok(page) => page,
            Err(e) => {
                let msg = format!("Failed to open page: {}", e);
                return Ok(make_result(
                    test_def,
                    TestOutcome::Error,
                    Some(msg),
                    start.elapsed(),
                    screenshots,
                    started_at,
                ));
            }
        };
        tokio::time::sleep(Duration::from_secs(test_def.wait_secs)).await;

        // 初期スクリーンショット + ベースライン比較
        if ctx.capture_screenshots {
            let label = format!("{}_initial", test_def.name);
            match self.take_screenshot(&page, &label).await {
                Ok(ss) => {
                    if let Some(bm) = baseline {
                        if let Err(e) = anneal_core::screenshot::check_baseline(bm, &ss, &label) {
                            let msg: String = e.to_string();
                            return Ok(make_result(
                                test_def,
                                TestOutcome::Failed,
                                Some(msg),
                                start.elapsed(),
                                screenshots,
                                started_at,
                            ));
                        }
                    }
                    anneal_core::screenshot::save_screenshot(&ss, &ss_dir, &mut screenshots);
                }
                // ベースライン比較の指定があるのに撮れなければ比較できないので、失敗とする
                Err(e) if baseline.is_some() => {
                    let msg = format!("Initial screenshot failed: {}", e);
                    return Ok(make_result(
                        test_def,
                        TestOutcome::Failed,
                        Some(msg),
                        start.elapsed(),
                        screenshots,
                        started_at,
                    ));
                }
                Err(e) => tracing::warn!("Failed to take screenshot '{}': {}", label, e),
            }
        }

        // アクションを実行
        if let Err(e) = self
            .execute_actions(
                &page,
                &test_def.actions,
                &test_def.name,
                ctx,
                &mut screenshots,
                baseline,
            )
            .await
        {
            return Ok(make_result(
                test_def,
                TestOutcome::Failed,
                Some(format!("Action failed: {}", e)),
                start.elapsed(),
                screenshots,
                started_at,
            ));
        }

        // アサーションを検証
        if let Err(e) = self.verify_assertions(&page, &test_def.assertions).await {
            return Ok(make_result(
                test_def,
                TestOutcome::Failed,
                Some(format!("Assertion failed: {}", e)),
                start.elapsed(),
                screenshots,
                started_at,
            ));
        }

        Ok(make_result(
            test_def,
            TestOutcome::Passed,
            None,
            start.elapsed(),
            screenshots,
            started_at,
        ))
    }

    /// アクション一覧を実行
    async fn execute_actions(
        &self,
        page: &Page,
        actions: &[WebAction],
        test_name: &str,
        ctx: &TestContext,
        screenshots: &mut Vec<PathBuf>,
        baseline: Option<&anneal_core::BaselineManager>,
    ) -> anneal_core::Result<()> {
        let ss_dir = ctx.output_dir.join("screenshots");

        for (i, action) in actions.iter().enumerate() {
            tracing::debug!("  Action [{}/{}]: {:?}", i + 1, actions.len(), action);

            match action {
                WebAction::Navigate { url } => {
                    page.goto(url)
                        .await
                        .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?;
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                WebAction::Click { selector } => {
                    page.find_element(selector)
                        .await
                        .map_err(|e| {
                            anneal_core::AppTestError::Browser(format!(
                                "Element not found '{}': {}",
                                selector, e
                            ))
                        })?
                        .click()
                        .await
                        .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                WebAction::Type { selector, text } => {
                    page.find_element(selector)
                        .await
                        .map_err(|e| {
                            anneal_core::AppTestError::Browser(format!(
                                "Element not found '{}': {}",
                                selector, e
                            ))
                        })?
                        // type_str はフォーカスのある要素に入力するため、先に対象へフォーカスを当てる
                        .focus()
                        .await
                        .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?
                        .type_str(text)
                        .await
                        .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?;
                }
                WebAction::Wait { secs } => {
                    tokio::time::sleep(Duration::from_secs(*secs)).await;
                }
                WebAction::Screenshot { label } => {
                    if ctx.capture_screenshots {
                        let full_label = format!("{}_{}", test_name, label);
                        let ss = self.take_screenshot(page, &full_label).await?;
                        if let Some(bm) = baseline {
                            anneal_core::screenshot::check_baseline(bm, &ss, &full_label)?;
                        }
                        anneal_core::screenshot::save_screenshot(&ss, &ss_dir, screenshots);
                    }
                }
                WebAction::Execute { script } => {
                    page.evaluate_expression(script)
                        .await
                        .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?;
                }
            }
        }
        Ok(())
    }

    /// アサーション一覧を検証
    async fn verify_assertions(
        &self,
        page: &Page,
        assertions: &[WebAssertion],
    ) -> anneal_core::Result<()> {
        for assertion in assertions {
            match assertion {
                WebAssertion::TitleEquals { expected } => {
                    let title = get_title(page).await?;
                    if title != *expected {
                        return Err(anneal_core::AppTestError::AssertionFailure {
                            expected: expected.clone(),
                            actual: title,
                        });
                    }
                }
                WebAssertion::TitleContains { expected } => {
                    let title = get_title(page).await?;
                    if !title.contains(expected.as_str()) {
                        return Err(anneal_core::AppTestError::AssertionFailure {
                            expected: format!("title contains '{}'", expected),
                            actual: title,
                        });
                    }
                }
                WebAssertion::ElementExists { selector } => {
                    page.find_element(selector).await.map_err(|_| {
                        anneal_core::AppTestError::AssertionFailure {
                            expected: format!("element '{}' exists", selector),
                            actual: "element not found".to_string(),
                        }
                    })?;
                }
                WebAssertion::ElementText { selector, expected } => {
                    let element = page.find_element(selector).await.map_err(|_| {
                        anneal_core::AppTestError::AssertionFailure {
                            expected: format!("element '{}' exists", selector),
                            actual: "element not found".to_string(),
                        }
                    })?;
                    let text: String = element
                        .inner_text()
                        .await
                        .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?
                        .unwrap_or_default();
                    if text != *expected {
                        return Err(anneal_core::AppTestError::AssertionFailure {
                            expected: expected.clone(),
                            actual: text,
                        });
                    }
                }
                WebAssertion::UrlEquals { expected } => {
                    let url = get_url(page).await?;
                    if url != *expected {
                        return Err(anneal_core::AppTestError::AssertionFailure {
                            expected: expected.clone(),
                            actual: url,
                        });
                    }
                }
                WebAssertion::UrlContains { expected } => {
                    let url = get_url(page).await?;
                    if !url.contains(expected.as_str()) {
                        return Err(anneal_core::AppTestError::AssertionFailure {
                            expected: format!("url contains '{}'", expected),
                            actual: url,
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// 旧API互換: カスタムクロージャ付きテスト
    pub async fn run_page_test<F, Fut>(
        &self,
        name: &str,
        url: &str,
        ctx: &TestContext,
        test_fn: F,
    ) -> anneal_core::Result<TestResult>
    where
        F: FnOnce(Page) -> Fut,
        Fut: std::future::Future<Output = anneal_core::Result<()>>,
    {
        let start = Instant::now();
        let started_at = jiff::Timestamp::now();
        let page = self.new_page(url).await?;
        tokio::time::sleep(Duration::from_secs(2)).await;

        let mut screenshots = Vec::new();
        if ctx.capture_screenshots {
            let label = format!("{}_before", name);
            match self.take_screenshot(&page, &label).await {
                Ok(ss) => anneal_core::screenshot::save_screenshot(
                    &ss,
                    &ctx.output_dir.join("screenshots"),
                    &mut screenshots,
                ),
                Err(e) => tracing::warn!("Failed to take screenshot '{}': {}", label, e),
            }
        }

        let outcome = match test_fn(page).await {
            Ok(()) => TestOutcome::Passed,
            Err(e) => {
                return Ok(TestResult {
                    test_case: TestCase {
                        name: name.to_string(),
                        description: None,
                        category: "e2e-web".to_string(),
                        tags: vec!["web".to_string()],
                    },
                    outcome: TestOutcome::Failed,
                    message: Some(e.to_string()),
                    duration: start.elapsed(),
                    screenshots,
                    metadata: HashMap::new(),
                    started_at,
                });
            }
        };

        Ok(TestResult {
            test_case: TestCase {
                name: name.to_string(),
                description: None,
                category: "e2e-web".to_string(),
                tags: vec!["web".to_string()],
            },
            outcome,
            message: None,
            duration: start.elapsed(),
            screenshots,
            metadata: HashMap::new(),
            started_at,
        })
    }
}

async fn get_title(page: &Page) -> anneal_core::Result<String> {
    let result: String = page
        .evaluate_expression("document.title")
        .await
        .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?
        .into_value()
        .map_err(|e| anneal_core::AppTestError::Browser(format!("Failed to get title: {:?}", e)))?;
    Ok(result)
}

async fn get_url(page: &Page) -> anneal_core::Result<String> {
    let result: String = page
        .evaluate_expression("window.location.href")
        .await
        .map_err(|e| anneal_core::AppTestError::Browser(e.to_string()))?
        .into_value()
        .map_err(|e| anneal_core::AppTestError::Browser(format!("Failed to get URL: {:?}", e)))?;
    Ok(result)
}

/// ブラウザ専用プロファイルのディレクトリを削除する
///
/// ブラウザ本体の終了後も子プロセスが少しの間ファイルを使っていて消せないことがあるため、
/// 間をおいて再試行する。それでも消せなければ警告ログを出して残す。
async fn remove_profile_dir(path: &Path) {
    for attempt in 1..=PROFILE_REMOVE_ATTEMPTS {
        match tokio::fs::remove_dir_all(path).await {
            Ok(()) => {
                tracing::debug!("browser profile removed (attempt {})", attempt);
                return;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) if attempt == PROFILE_REMOVE_ATTEMPTS => {
                tracing::warn!(
                    "Failed to remove browser profile '{}': {}",
                    path.display(),
                    e
                );
            }
            Err(_) => tokio::time::sleep(PROFILE_REMOVE_INTERVAL).await,
        }
    }
}

fn make_result(
    test_def: &WebTestDef,
    outcome: TestOutcome,
    message: Option<String>,
    duration: Duration,
    screenshots: Vec<PathBuf>,
    started_at: jiff::Timestamp,
) -> TestResult {
    TestResult {
        test_case: TestCase {
            name: test_def.name.clone(),
            description: test_def.description.clone(),
            category: "e2e-web".to_string(),
            tags: test_def.tags.clone(),
        },
        outcome,
        message,
        duration,
        screenshots,
        metadata: HashMap::new(),
        started_at,
    }
}
