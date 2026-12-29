//! テスト定義ファイルからの実行（Web / ネイティブ / API / 静的解析）とレポート生成

use crate::data_provider::{
    expand_data_providers, expand_native_data_providers, expand_web_data_providers,
};
use crate::output::print_result;
use anneal_core::config::{
    ApiTestDef, NativeTestDef, RetryConfig, StaticAnalysisDef, TestDefinition, WebTestDef,
};
use anneal_core::screenshot::BaselineManager;
use anneal_core::template::TemplateContext;
use anneal_core::types::{TestCase, TestContext, TestOutcome, TestResult};
use anyhow::Result;
use std::collections::HashMap;
use std::path::PathBuf;

pub(crate) fn build_template_ctx(def: &TestDefinition) -> TemplateContext {
    let mut tctx = TemplateContext::new();
    for (k, v) in &def.settings.variables {
        tctx.set_var(k, v);
    }
    tctx.env_vars = def.settings.env_vars.clone();
    tctx
}

pub(crate) fn resolve_retry(test_retry: &Option<RetryConfig>, global: &RetryConfig) -> RetryConfig {
    test_retry.clone().unwrap_or_else(|| global.clone())
}

pub(crate) fn build_baseline_manager(def: &TestDefinition) -> Option<BaselineManager> {
    def.settings
        .baseline
        .as_ref()
        .map(BaselineManager::from_config)
}

pub(crate) async fn run_from_definition(def: &TestDefinition) -> Result<Vec<TestResult>> {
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

pub(crate) async fn run_web_tests_inner(
    tests: &[WebTestDef],
    ctx: &TestContext,
    global_retry: &RetryConfig,
    hooks: &anneal_core::config::TestHooks,
    baseline: Option<&BaselineManager>,
    tctx: &TemplateContext,
    browser_args: &[String],
) -> Result<Vec<TestResult>> {
    let headless = tests.first().map(|t| t.headless).unwrap_or(true);
    // ブラウザを起動できなければ Web テストをすべて ERROR とし、ほかのテストは続ける
    let client =
        match anneal_e2e::web::WebTestClient::with_browser_args(headless, browser_args).await {
            Ok(client) => client,
            Err(e) => return Ok(web_launch_failure_results(tests, &e.to_string())),
        };
    // 途中でエラーになってもブラウザを終了させるため、実行と終了を分ける
    let results =
        run_web_tests_with_client(&client, tests, ctx, global_retry, hooks, baseline, tctx).await;
    client.close().await;
    results
}

/// ブラウザを起動できなかったとき、各 Web テストを ERROR の結果にする
fn web_launch_failure_results(tests: &[WebTestDef], error: &str) -> Vec<TestResult> {
    tests
        .iter()
        .map(|test_def| {
            let result = TestResult {
                test_case: TestCase {
                    name: test_def.name.clone(),
                    description: test_def.description.clone(),
                    category: "e2e-web".to_string(),
                    tags: test_def.tags.clone(),
                },
                outcome: TestOutcome::Error,
                message: Some(format!("Failed to launch browser: {}", error)),
                duration: std::time::Duration::ZERO,
                screenshots: vec![],
                metadata: HashMap::new(),
                started_at: jiff::Timestamp::now(),
            };
            print_result(&result);
            result
        })
        .collect()
}

pub(crate) async fn run_web_tests_with_client(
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

pub(crate) async fn run_native_tests_inner(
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

pub(crate) async fn run_api_tests_chained(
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

pub(crate) fn run_static_analysis(
    sa_def: &StaticAnalysisDef,
    ctx: &TestContext,
) -> Result<TestResult> {
    let mut analyzer = anneal_static::StaticAnalyzer::new();
    for pattern in &sa_def.patterns {
        analyzer.add_target(pattern)?;
    }
    let rules_str = sa_def.rules.join(",");
    register_static_rules(&mut analyzer, Some(&rules_str));
    Ok(analyzer.run_as_test(ctx)?)
}

pub(crate) fn register_static_rules(
    analyzer: &mut anneal_static::StaticAnalyzer,
    rules: Option<&str>,
) {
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

pub(crate) fn generate_reports(def: &TestDefinition, results: &[TestResult]) -> Result<()> {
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
