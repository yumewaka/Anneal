use anneal_core::config::{
    ApiTestDef, NativeTestDef, RetryConfig, StaticAnalysisDef, TestDefinition, WebTestDef,
};
use anneal_core::screenshot::BaselineManager;
use anneal_core::template::TemplateContext;
use anneal_core::types::{TestCase, TestContext, TestOutcome, TestResult};
use anyhow::Result;
use clap::{Parser, Subcommand};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// 出力ディレクトリの既定値
const DEFAULT_OUTPUT_DIR: &str = "./test-output";

#[derive(Parser)]
#[command(name = "anneal", version, about = "Application Testing Framework")]
struct Cli {
    #[arg(short, long, default_value = DEFAULT_OUTPUT_DIR)]
    output: PathBuf,

    #[arg(short, long, default_value = "info")]
    log_level: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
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

#[tokio::main]
async fn main() -> Result<ExitCode> {
    let cli = Cli::parse();

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(&cli.log_level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    let ctx = TestContext {
        output_dir: cli.output.clone(),
        capture_screenshots: true,
        tag_filter: None,
        env_vars: HashMap::new(),
    };
    // テストを実行するコマンドでは、FAIL / ERROR があれば失敗の終了コードにする
    let mut exit_code = ExitCode::SUCCESS;

    match cli.command {
        Commands::Web {
            url,
            no_headless,
            no_screenshot,
        } => {
            tracing::info!("Starting Web E2E test: {}", url);
            let client = anneal_e2e::web::WebTestClient::with_config(!no_headless).await?;
            let ctx = TestContext {
                capture_screenshots: !no_screenshot,
                ..ctx
            };
            let result = client
                .run_page_test("web-e2e", &url, &ctx, |_page| async { Ok(()) })
                .await;
            client.close().await;
            let result = result?;
            print_result(&result);
            exit_code = exit_code_for(std::slice::from_ref(&result));
        }

        Commands::Native {
            executable,
            args,
            no_screenshot,
        } => {
            tracing::info!("Starting Native E2E test: {}", executable.display());
            let args_ref: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            let mut client = anneal_e2e::native::NativeTestClient::launch(&executable, &args_ref)?;
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            let ctx = TestContext {
                capture_screenshots: !no_screenshot,
                ..ctx
            };
            let result = client.run_test("native-e2e", &ctx, |_client| Ok(()))?;
            print_result(&result);
            exit_code = exit_code_for(std::slice::from_ref(&result));
            client.kill()?;
        }

        Commands::Api {
            base_url,
            test_file,
        } => {
            if let Some(file) = test_file {
                tracing::info!("Loading API tests from: {}", file.display());
                let def = TestDefinition::load(&file)?;
                let tctx = build_template_ctx(&def);
                let results = run_api_tests_chained(
                    &def.api_tests,
                    Some(&base_url),
                    &tctx,
                    &def.settings.retry,
                    def.settings.stop_chain_on_failure,
                )
                .await?;
                print_suite_summary(&results);
                exit_code = exit_code_for(&results);
            } else {
                tracing::info!("Starting API test: {}", base_url);
                let client = anneal_api::ApiTestClient::new()?.with_base_url(&base_url);
                let request = anneal_api::client::ApiRequest::get("/");
                let result = client
                    .run_test("api-health-check", &request, |response| async move {
                        anneal_api::ResponseAssertion::status_success(&response)?;
                        Ok(())
                    })
                    .await?;
                print_result(&result);
                exit_code = exit_code_for(std::slice::from_ref(&result));
            }
        }

        Commands::Static { pattern, rules } => {
            tracing::info!("Starting static analysis: {}", pattern);
            let mut analyzer = anneal_static::StaticAnalyzer::new();
            analyzer.add_target(&pattern)?;
            register_static_rules(&mut analyzer, rules.as_deref());
            let result = analyzer.run_as_test(&ctx)?;
            print_result(&result);
            exit_code = exit_code_for(std::slice::from_ref(&result));
        }

        Commands::Run {
            file,
            tags,
            profile,
        } => {
            tracing::info!("Loading test definition: {}", file.display());
            let mut def = TestDefinition::load(&file)?;
            if let Some(ref p) = profile {
                tracing::info!("Applying profile: {}", p);
                def.apply_profile(p)?;
            }
            if let Some(tags_str) = tags {
                def.settings.tag_filter = Some(tags_str);
            }
            if cli.output != Path::new(DEFAULT_OUTPUT_DIR) {
                def.settings.output_dir = cli.output.clone();
            }

            let results = run_from_definition(&def).await?;
            print_suite_summary(&results);
            generate_reports(&def, &results)?;
            exit_code = exit_code_for(&results);
        }

        Commands::DryRun { file, profile } => {
            tracing::info!("Dry-run: validating {}", file.display());
            let mut def = TestDefinition::load(&file)?;
            if let Some(ref p) = profile {
                def.apply_profile(p)?;
            }
            print_dry_run(&def);
        }

        Commands::Watch {
            file,
            dir,
            tags,
            profile,
        } => {
            tracing::info!("Watch mode: monitoring for changes...");
            let watch_dir = dir.unwrap_or_else(|| PathBuf::from("."));
            run_watch_mode(&file, &watch_dir, tags, profile, &cli.output).await?;
        }

        Commands::Generate {
            source,
            framework,
            openapi,
            tauri,
            html,
            doc,
            auto,
            base_url,
            output_file,
            format,
        } => {
            use anneal_generate::{GenerateOptions, TestGenerator};

            // 出力フォーマット決定
            let output_format = if let Some(ref fmt) = format {
                match fmt.as_str() {
                    "yaml" | "yml" => anneal_core::ConfigFormat::Yaml,
                    "toml" => anneal_core::ConfigFormat::Toml,
                    "json" => anneal_core::ConfigFormat::Json,
                    _ => anneal_core::ConfigFormat::from_extension(&output_file)?,
                }
            } else {
                anneal_core::ConfigFormat::from_extension(&output_file)
                    .unwrap_or(anneal_core::ConfigFormat::Yaml)
            };

            let has_any_source = source.is_some()
                || openapi.is_some()
                || tauri.is_some()
                || html.is_some()
                || doc.is_some();

            let options = GenerateOptions {
                source_dir: source,
                framework,
                openapi_path: openapi,
                tauri_dir: tauri,
                html_dir: html,
                doc_path: doc,
                auto_detect: auto || !has_any_source,
                base_url: Some(base_url),
                output_format,
            };

            tracing::info!("Generating test definitions...");
            let generator = TestGenerator::new(options);
            let def = generator.generate()?;

            let content = TestGenerator::render(&def, output_format)?;
            std::fs::write(&output_file, &content)?;

            // サマリー表示
            println!("Generated test definition: {}", output_file.display());
            println!("  Web E2E tests:     {}", def.web_tests.len());
            println!("  Native E2E tests:  {}", def.native_tests.len());
            println!("  API tests:         {}", def.api_tests.len());
            println!(
                "  Static analysis:   {}",
                if def.static_analysis.is_some() {
                    "yes"
                } else {
                    "no"
                }
            );
        }

        Commands::Record {
            executable,
            args,
            output_file,
            name,
            launch_wait,
        } => {
            let opts = anneal_recorder::RecorderOptions {
                executable,
                args,
                output: output_file,
                test_name: name,
                launch_wait_secs: launch_wait,
            };
            // rdev::listen は同期 API なので spawn_blocking で実行
            tokio::task::spawn_blocking(move || anneal_recorder::record(opts)).await??;
        }

        Commands::RunAll { config } => {
            let config_path = config.or_else(find_default_config);
            if let Some(path) = config_path {
                tracing::info!("Loading config: {}", path.display());
                let mut def = TestDefinition::load(&path)?;
                if cli.output != Path::new(DEFAULT_OUTPUT_DIR) {
                    def.settings.output_dir = cli.output.clone();
                }
                let results = run_from_definition(&def).await?;
                print_suite_summary(&results);
                generate_reports(&def, &results)?;
                exit_code = exit_code_for(&results);
            } else {
                tracing::warn!(
                    "No config file specified and no default found. \
                     Use --config or create anneal.yaml/anneal.toml/anneal.json"
                );
            }
        }
    }

    Ok(exit_code)
}

/// FAIL / ERROR が1件でもあれば失敗の終了コードを返す
fn exit_code_for(results: &[TestResult]) -> ExitCode {
    let failed = results
        .iter()
        .any(|r| matches!(r.outcome, TestOutcome::Failed | TestOutcome::Error));
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// デフォルト設定ファイルを検索
fn find_default_config() -> Option<PathBuf> {
    let candidates = ["anneal.yaml", "anneal.yml", "anneal.toml", "anneal.json"];
    for name in &candidates {
        let path = PathBuf::from(name);
        if path.exists() {
            return Some(path);
        }
    }
    None
}

// ===== テスト定義ファイルからの実行 =====

fn build_template_ctx(def: &TestDefinition) -> TemplateContext {
    let mut tctx = TemplateContext::new();
    for (k, v) in &def.settings.variables {
        tctx.set_var(k, v);
    }
    tctx.env_vars = def.settings.env_vars.clone();
    tctx
}

fn resolve_retry(test_retry: &Option<RetryConfig>, global: &RetryConfig) -> RetryConfig {
    test_retry.clone().unwrap_or_else(|| global.clone())
}

fn build_baseline_manager(def: &TestDefinition) -> Option<BaselineManager> {
    def.settings
        .baseline
        .as_ref()
        .map(BaselineManager::from_config)
}

async fn run_from_definition(def: &TestDefinition) -> Result<Vec<TestResult>> {
    let ctx = def.to_context();
    let tag_filter = &def.settings.tag_filter;
    let tctx = build_template_ctx(def);
    let baseline = build_baseline_manager(def);
    let mut results = Vec::new();

    // before_all フック
    if !def.hooks.before_all.is_empty() {
        tracing::info!("Executing before_all hooks...");
        anneal_core::hooks::execute_hooks(&def.hooks.before_all).await?;
    }

    // Web E2Eテスト (DataProvider展開)
    let web_tests_filtered: Vec<WebTestDef> = def
        .web_tests
        .iter()
        .filter(|t| anneal_core::matches_filter(tag_filter, &t.tags))
        .cloned()
        .collect();
    let web_tests = expand_web_data_providers(&web_tests_filtered)?;

    // ネイティブアプリ E2Eテスト (DataProvider展開)
    let native_tests_filtered: Vec<NativeTestDef> = def
        .native_tests
        .iter()
        .filter(|t| anneal_core::matches_filter(tag_filter, &t.tags))
        .cloned()
        .collect();
    let native_tests = expand_native_data_providers(&native_tests_filtered)?;

    // WebAPIテスト
    let api_tests: Vec<ApiTestDef> = def
        .api_tests
        .iter()
        .filter(|t| anneal_core::matches_filter(tag_filter, &t.tags))
        .cloned()
        .collect();

    // 並列実行判定
    if def.settings.parallel {
        let max_conc = if def.settings.max_concurrency > 0 {
            def.settings.max_concurrency
        } else {
            3 // Web + Native + API の3グループがデフォルト上限
        };
        let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(max_conc));
        tracing::info!(
            "Running tests in parallel (max_concurrency={})...",
            max_conc
        );
        let mut handles = Vec::new();

        // Web テスト（並列）
        if !web_tests.is_empty() {
            let web_defs = web_tests.clone();
            let ctx_c = ctx.clone();
            let retry = def.settings.retry.clone();
            let hooks = def.hooks.clone();
            let baseline_c = baseline.clone();
            let tctx_c = tctx.clone();
            let browser_args = def.settings.browser_args.clone();
            let sem = semaphore.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sem
                    .acquire()
                    .await
                    .map_err(|e| anyhow::anyhow!("Semaphore error: {}", e))?;
                run_web_tests_inner(
                    &web_defs,
                    &ctx_c,
                    &retry,
                    &hooks,
                    baseline_c.as_ref(),
                    &tctx_c,
                    &browser_args,
                )
                .await
            }));
        }

        // Native テスト（並列）
        if !native_tests.is_empty() {
            let nat_defs = native_tests.clone();
            let ctx_c = ctx.clone();
            let retry = def.settings.retry.clone();
            let hooks = def.hooks.clone();
            let baseline_c = baseline.clone();
            let tctx_c = tctx.clone();
            let sem = semaphore.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sem
                    .acquire()
                    .await
                    .map_err(|e| anyhow::anyhow!("Semaphore error: {}", e))?;
                run_native_tests_inner(
                    &nat_defs,
                    &ctx_c,
                    &retry,
                    &hooks,
                    baseline_c.as_ref(),
                    &tctx_c,
                )
                .await
            }));
        }

        // API テスト（チェーンのため逐次、ただし他と並列）
        if !api_tests.is_empty() {
            let api_defs = api_tests.clone();
            let tctx_c = tctx.clone();
            let retry = def.settings.retry.clone();
            let stop = def.settings.stop_chain_on_failure;
            let sem = semaphore.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sem
                    .acquire()
                    .await
                    .map_err(|e| anyhow::anyhow!("Semaphore error: {}", e))?;
                run_api_tests_chained(&api_defs, None, &tctx_c, &retry, stop).await
            }));
        }

        for handle in handles {
            match handle.await {
                Ok(Ok(mut r)) => {
                    for res in &r {
                        print_result(res);
                    }
                    results.append(&mut r);
                }
                Ok(Err(e)) => tracing::error!("Test group error: {}", e),
                Err(e) => tracing::error!("Task join error: {}", e),
            }
        }
    } else {
        // 逐次実行
        if !web_tests.is_empty() {
            tracing::info!("Running {} Web E2E tests...", web_tests.len());
            let mut r = run_web_tests_inner(
                &web_tests,
                &ctx,
                &def.settings.retry,
                &def.hooks,
                baseline.as_ref(),
                &tctx,
                &def.settings.browser_args,
            )
            .await?;
            results.append(&mut r);
        }

        if !native_tests.is_empty() {
            tracing::info!("Running {} Native E2E tests...", native_tests.len());
            let mut r = run_native_tests_inner(
                &native_tests,
                &ctx,
                &def.settings.retry,
                &def.hooks,
                baseline.as_ref(),
                &tctx,
            )
            .await?;
            results.append(&mut r);
        }

        if !api_tests.is_empty() {
            tracing::info!("Running {} API tests...", api_tests.len());
            let mut r = run_api_tests_chained(
                &api_tests,
                None,
                &tctx,
                &def.settings.retry,
                def.settings.stop_chain_on_failure,
            )
            .await?;
            results.append(&mut r);
        }
    }

    // 静的解析（常に逐次）
    if let Some(ref sa) = def.static_analysis {
        if anneal_core::matches_filter(tag_filter, &sa.tags) {
            tracing::info!("Running static analysis...");
            let result = run_static_analysis(sa, &ctx)?;
            print_result(&result);
            results.push(result);
        }
    }

    // after_all フック
    if !def.hooks.after_all.is_empty() {
        tracing::info!("Executing after_all hooks...");
        anneal_core::hooks::execute_hooks(&def.hooks.after_all).await?;
    }

    Ok(results)
}

async fn run_web_tests_inner(
    tests: &[WebTestDef],
    ctx: &TestContext,
    global_retry: &RetryConfig,
    hooks: &anneal_core::config::TestHooks,
    baseline: Option<&BaselineManager>,
    tctx: &TemplateContext,
    browser_args: &[String],
) -> Result<Vec<TestResult>> {
    let headless = tests.first().map(|t| t.headless).unwrap_or(true);
    let client = anneal_e2e::web::WebTestClient::with_browser_args(headless, browser_args).await?;
    // 途中でエラーになってもブラウザを終了させるため、実行と終了を分ける
    let results =
        run_web_tests_with_client(&client, tests, ctx, global_retry, hooks, baseline, tctx).await;
    client.close().await;
    results
}

async fn run_web_tests_with_client(
    client: &anneal_e2e::web::WebTestClient,
    tests: &[WebTestDef],
    ctx: &TestContext,
    global_retry: &RetryConfig,
    hooks: &anneal_core::config::TestHooks,
    baseline: Option<&BaselineManager>,
    tctx: &TemplateContext,
) -> Result<Vec<TestResult>> {
    let mut results = Vec::new();
    for test_def in tests {
        // url に変数展開を適用
        let mut resolved_def = test_def.clone();
        resolved_def.url = tctx.resolve(&resolved_def.url);
        let test_def = &resolved_def;
        if !hooks.before_each.is_empty() {
            anneal_core::hooks::execute_hooks(&hooks.before_each).await?;
        }

        let retry_config = resolve_retry(&test_def.retry, global_retry);
        let result = anneal_core::retry::with_retry(&retry_config, || async {
            client
                .run_test_def_with_baseline(test_def, ctx, baseline)
                .await
        })
        .await?;

        print_result(&result);
        results.push(result);

        if !hooks.after_each.is_empty() {
            anneal_core::hooks::execute_hooks(&hooks.after_each).await?;
        }
    }

    Ok(results)
}

async fn run_native_tests_inner(
    tests: &[NativeTestDef],
    ctx: &TestContext,
    global_retry: &RetryConfig,
    hooks: &anneal_core::config::TestHooks,
    baseline: Option<&BaselineManager>,
    tctx: &TemplateContext,
) -> Result<Vec<TestResult>> {
    let mut results = Vec::new();

    for test_def in tests {
        if !hooks.before_each.is_empty() {
            anneal_core::hooks::execute_hooks(&hooks.before_each).await?;
        }

        // executable パスと引数に変数展開を適用
        let resolved_exe = PathBuf::from(tctx.resolve(&test_def.executable.to_string_lossy()));
        let resolved_args: Vec<String> = test_def.args.iter().map(|a| tctx.resolve(a)).collect();
        let args_ref: Vec<&str> = resolved_args.iter().map(|s| s.as_str()).collect();
        let launch_result = anneal_e2e::native::NativeTestClient::launch(&resolved_exe, &args_ref);

        let result = match launch_result {
            Ok(mut client) => {
                tokio::time::sleep(std::time::Duration::from_secs(test_def.launch_wait_secs)).await;

                let retry_config = resolve_retry(&test_def.retry, global_retry);
                let r = anneal_core::retry::with_retry(&retry_config, || async {
                    client
                        .run_test_def_with_baseline(test_def, ctx, baseline)
                        .await
                })
                .await?;
                client.kill()?;
                r
            }
            Err(e) => TestResult {
                test_case: TestCase {
                    name: test_def.name.clone(),
                    description: test_def.description.clone(),
                    category: "e2e-native".to_string(),
                    tags: test_def.tags.clone(),
                },
                outcome: TestOutcome::Error,
                message: Some(format!("Failed to launch: {}", e)),
                duration: std::time::Duration::ZERO,
                screenshots: vec![],
                metadata: HashMap::new(),
                started_at: jiff::Timestamp::now(),
            },
        };

        print_result(&result);
        results.push(result);

        if !hooks.after_each.is_empty() {
            anneal_core::hooks::execute_hooks(&hooks.after_each).await?;
        }
    }

    Ok(results)
}

async fn run_api_tests_chained(
    tests: &[ApiTestDef],
    cli_base_url: Option<&str>,
    tctx: &TemplateContext,
    global_retry: &RetryConfig,
    stop_on_failure: bool,
) -> Result<Vec<TestResult>> {
    let mut tctx = tctx.clone();
    if let Some(url) = cli_base_url {
        tctx.set_var("cli_base_url", url);
    }

    // base_urlをCLI引数で上書き
    let tests: Vec<ApiTestDef> = tests
        .iter()
        .map(|t| {
            let mut t = t.clone();
            if let Some(url) = cli_base_url {
                if t.base_url.is_none() {
                    t.base_url = Some(url.to_string());
                }
            }
            t
        })
        .collect();

    // DataProviderによるテスト展開
    let expanded = expand_data_providers(&tests)?;

    let mut chain = anneal_api::ApiTestChain::new(tctx)
        .with_retry(global_retry.clone())
        .with_stop_on_failure(stop_on_failure);
    let results = chain.run_chain(&expanded).await?;

    for r in &results {
        print_result(r);
    }

    Ok(results)
}

/// DataProviderを持つAPIテストをデータ行数分に展開
fn expand_web_data_providers(tests: &[WebTestDef]) -> Result<Vec<WebTestDef>> {
    let mut expanded = Vec::new();
    for test in tests {
        if let Some(ref dp) = test.data_provider {
            let rows = dp.load()?;
            tracing::info!(
                "DataProvider for '{}': {} rows from {}",
                test.name,
                rows.len(),
                dp.path.display()
            );
            for (i, row) in rows.iter().enumerate() {
                let mut t = test.clone();
                t.name = format!("{} [row {}]", test.name, i + 1);
                let row_ctx = anneal_core::template::TemplateContext {
                    variables: row
                        .iter()
                        .map(|(k, v)| (format!("data.{}", k), v.clone()))
                        .collect(),
                    ..Default::default()
                };
                t.url = row_ctx.resolve(&t.url);
                t.data_provider = None;
                expanded.push(t);
            }
        } else {
            expanded.push(test.clone());
        }
    }
    Ok(expanded)
}

fn expand_native_data_providers(tests: &[NativeTestDef]) -> Result<Vec<NativeTestDef>> {
    let mut expanded = Vec::new();
    for test in tests {
        if let Some(ref dp) = test.data_provider {
            let rows = dp.load()?;
            tracing::info!(
                "DataProvider for '{}': {} rows from {}",
                test.name,
                rows.len(),
                dp.path.display()
            );
            for (i, row) in rows.iter().enumerate() {
                let mut t = test.clone();
                t.name = format!("{} [row {}]", test.name, i + 1);
                let row_ctx = anneal_core::template::TemplateContext {
                    variables: row
                        .iter()
                        .map(|(k, v)| (format!("data.{}", k), v.clone()))
                        .collect(),
                    ..Default::default()
                };
                t.args = t.args.iter().map(|a| row_ctx.resolve(a)).collect();
                // executable パスにも変数展開を適用
                let resolved_exe = row_ctx.resolve(&t.executable.to_string_lossy());
                t.executable = PathBuf::from(resolved_exe);
                t.data_provider = None;
                expanded.push(t);
            }
        } else {
            expanded.push(test.clone());
        }
    }
    Ok(expanded)
}

fn expand_data_providers(tests: &[ApiTestDef]) -> Result<Vec<ApiTestDef>> {
    let mut expanded = Vec::new();

    for test in tests {
        if let Some(ref dp) = test.data_provider {
            let rows = dp.load()?;
            tracing::info!(
                "DataProvider for '{}': {} rows from {}",
                test.name,
                rows.len(),
                dp.path.display()
            );
            for (i, row) in rows.iter().enumerate() {
                let mut t = test.clone();
                t.name = format!("{} [row {}]", test.name, i + 1);
                // 行データを変数として展開可能にするため、ヘッダーやボディ内の
                // ${data.column_name} を直接置換
                let row_ctx = anneal_core::template::TemplateContext {
                    variables: row
                        .iter()
                        .map(|(k, v)| (format!("data.{}", k), v.clone()))
                        .collect(),
                    ..Default::default()
                };
                t.request.path = row_ctx.resolve(&t.request.path);
                t.request.headers = t
                    .request
                    .headers
                    .iter()
                    .map(|(k, v)| (k.clone(), row_ctx.resolve(v)))
                    .collect();
                if let Some(ref body) = t.request.body {
                    t.request.body = Some(row_ctx.resolve_json(body));
                }
                t.data_provider = None; // 展開済み
                expanded.push(t);
            }
        } else {
            expanded.push(test.clone());
        }
    }

    Ok(expanded)
}

fn run_static_analysis(sa_def: &StaticAnalysisDef, ctx: &TestContext) -> Result<TestResult> {
    let mut analyzer = anneal_static::StaticAnalyzer::new();
    for pattern in &sa_def.patterns {
        analyzer.add_target(pattern)?;
    }
    let rules_str = sa_def.rules.join(",");
    register_static_rules(&mut analyzer, Some(&rules_str));
    Ok(analyzer.run_as_test(ctx)?)
}

fn register_static_rules(analyzer: &mut anneal_static::StaticAnalyzer, rules: Option<&str>) {
    let rule_names: Vec<&str> = rules
        .map(|r| r.split(',').map(|s| s.trim()).collect())
        .unwrap_or_else(|| vec!["no-unwrap", "todo-comments", "unsafe-usage"]);

    for rule_name in &rule_names {
        match *rule_name {
            "no-unwrap" => analyzer.add_rule(Box::new(anneal_static::rules::NoUnwrapRule)),
            "todo-comments" => analyzer.add_rule(Box::new(anneal_static::rules::TodoCommentRule)),
            "unsafe-usage" => analyzer.add_rule(Box::new(anneal_static::rules::UnsafeUsageRule)),
            other => tracing::warn!("Unknown rule: {}", other),
        }
    }
}

fn generate_reports(def: &TestDefinition, results: &[TestResult]) -> Result<()> {
    let mut suite = anneal_core::TestSuite::new(&def.name);
    for result in results {
        suite.add_result(result.clone());
    }

    let output_dir = &def.settings.output_dir;

    // 標準レポーター
    for format in &def.settings.report_formats {
        match format.as_str() {
            "json" => {
                let reporter = anneal_core::report::JsonReporter;
                anneal_core::report::TestReporter::generate(&reporter, &suite, output_dir)?;
            }
            "html" => {
                let reporter = anneal_core::report::HtmlReporter;
                anneal_core::report::TestReporter::generate(&reporter, &suite, output_dir)?;
            }
            "junit-xml" | "junit" | "xml" => {
                let reporter = anneal_core::report::JunitXmlReporter;
                anneal_core::report::TestReporter::generate(&reporter, &suite, output_dir)?;
            }
            other => tracing::warn!("Unknown report format: {}", other),
        }
    }

    // プラグインレポーター
    for (name, command) in &def.settings.plugin_reporters {
        tracing::info!("Running plugin reporter: {}", name);
        let reporter = anneal_core::report::PluginReporter {
            plugin_name: name.clone(),
            command: command.clone(),
        };
        if let Err(e) = anneal_core::report::TestReporter::generate(&reporter, &suite, output_dir) {
            tracing::error!("Plugin reporter '{}' failed: {}", name, e);
        }
    }

    Ok(())
}

// ===== Dry-run =====

fn print_dry_run(def: &TestDefinition) {
    println!("=== Dry Run: {} ===", def.name);
    if let Some(ref desc) = def.description {
        println!("Description: {}", desc);
    }
    println!();

    println!("Tests to run:");
    println!("  Web E2E:         {}", def.web_tests.len());
    println!("  Native E2E:      {}", def.native_tests.len());
    println!("  API:             {}", def.api_tests.len());
    println!(
        "  Static analysis: {}",
        if def.static_analysis.is_some() {
            "yes"
        } else {
            "no"
        }
    );
    println!();

    println!("Settings:");
    println!("  Output dir:      {}", def.settings.output_dir.display());
    println!("  Screenshots:     {}", def.settings.capture_screenshots);
    println!("  Parallel:        {}", def.settings.parallel);
    println!(
        "  Retry:           {} attempts",
        def.settings.retry.max_attempts
    );
    println!("  Timeout:         {}s", def.settings.default_timeout_secs);
    if let Some(ref bl) = def.settings.baseline {
        println!(
            "  Baseline:        {} (threshold: {:.1}%)",
            bl.baseline_dir.display(),
            bl.threshold * 100.0
        );
    }
    if !def.settings.plugin_reporters.is_empty() {
        println!(
            "  Plugin reporters: {}",
            def.settings
                .plugin_reporters
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if !def.profiles.is_empty() {
        println!(
            "  Profiles:        {}",
            def.profiles.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    println!();

    let warnings = def.validate();
    if warnings.is_empty() {
        println!("Validation: OK (no warnings)");
    } else {
        println!("Validation warnings:");
        for w in &warnings {
            println!("  - {}", w);
        }
    }

    println!();
    println!("Test list:");
    for t in &def.web_tests {
        println!("  [web]    {} -> {}", t.name, t.url);
    }
    for t in &def.native_tests {
        println!("  [native] {} -> {}", t.name, t.executable.display());
    }
    for t in &def.api_tests {
        let dp_info = if t.data_provider.is_some() {
            " (parameterized)"
        } else {
            ""
        };
        println!(
            "  [api]    {} {} {}{}",
            t.name, t.request.method, t.request.path, dp_info
        );
    }
    if let Some(ref sa) = def.static_analysis {
        println!(
            "  [static] patterns: {:?}, rules: {:?}",
            sa.patterns, sa.rules
        );
    }
}

// ===== Watch モード =====

async fn run_watch_mode(
    file: &Path,
    watch_dir: &Path,
    tags: Option<String>,
    profile: Option<String>,
    output: &Path,
) -> Result<()> {
    use notify::RecursiveMode;
    use notify_debouncer_mini::new_debouncer;

    println!(
        "Watching {} for changes... (Ctrl+C to stop)",
        watch_dir.display()
    );
    println!("Test definition: {}", file.display());
    println!();

    if let Err(e) = run_once(file, &tags, &profile, output).await {
        tracing::error!("Test run failed: {}", e);
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let mut debouncer = new_debouncer(std::time::Duration::from_secs(2), tx)?;
    debouncer
        .watcher()
        .watch(watch_dir, RecursiveMode::Recursive)?;

    loop {
        match rx.recv() {
            Ok(Ok(events)) => {
                let relevant = events.iter().any(|e| {
                    let p = e.path.display().to_string();
                    p.ends_with(".rs")
                        || p.ends_with(".yaml")
                        || p.ends_with(".yml")
                        || p.ends_with(".toml")
                        || p.ends_with(".json")
                });
                if relevant {
                    println!("\n--- File change detected, re-running tests ---\n");
                    if let Err(e) = run_once(file, &tags, &profile, output).await {
                        tracing::error!("Test run failed: {}", e);
                    }
                }
            }
            Ok(Err(e)) => tracing::error!("Watch error: {:?}", e),
            Err(e) => {
                tracing::error!("Channel error: {}", e);
                break;
            }
        }
    }

    Ok(())
}

async fn run_once(
    file: &Path,
    tags: &Option<String>,
    profile: &Option<String>,
    output: &Path,
) -> Result<()> {
    let mut def = TestDefinition::load(file)?;
    if let Some(ref p) = profile {
        def.apply_profile(p)?;
    }
    if let Some(ref t) = tags {
        def.settings.tag_filter = Some(t.clone());
    }
    if output != Path::new(DEFAULT_OUTPUT_DIR) {
        def.settings.output_dir = output.to_path_buf();
    }

    let results = run_from_definition(&def).await?;
    print_suite_summary(&results);
    generate_reports(&def, &results)?;
    Ok(())
}

// ===== 表示ヘルパー =====

fn print_result(result: &TestResult) {
    let icon = match result.outcome {
        TestOutcome::Passed => "[PASS]",
        TestOutcome::Failed => "[FAIL]",
        TestOutcome::Skipped => "[SKIP]",
        TestOutcome::Error => "[ERR ]",
    };
    println!("{} {} ({:?})", icon, result.test_case.name, result.duration);
    if let Some(ref msg) = result.message {
        println!("  -> {}", msg);
    }
    for ss in &result.screenshots {
        println!("  screenshot: {}", ss.display());
    }
}

fn print_suite_summary(results: &[TestResult]) {
    let passed = results
        .iter()
        .filter(|r| r.outcome == TestOutcome::Passed)
        .count();
    let failed = results
        .iter()
        .filter(|r| r.outcome == TestOutcome::Failed)
        .count();
    let errors = results
        .iter()
        .filter(|r| r.outcome == TestOutcome::Error)
        .count();
    let skipped = results
        .iter()
        .filter(|r| r.outcome == TestOutcome::Skipped)
        .count();

    println!();
    println!("========================================");
    println!(
        "Results: {} passed, {} failed, {} errors, {} skipped (total: {})",
        passed,
        failed,
        errors,
        skipped,
        results.len()
    );
    println!("========================================");
}
