mod cli;
mod data_provider;
mod dry_run;
mod output;
mod runner;
mod watch;

use crate::cli::{Cli, Commands, DEFAULT_OUTPUT_DIR};
use crate::dry_run::print_dry_run;
use crate::output::{print_result, print_suite_summary};
use crate::runner::{
    build_template_ctx, generate_reports, register_static_rules, run_api_tests_chained,
    run_from_definition,
};
use crate::watch::run_watch_mode;
use anneal_core::config::TestDefinition;
use anneal_core::types::{TestContext, TestOutcome, TestResult};
use anyhow::Result;
use clap::Parser;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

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
