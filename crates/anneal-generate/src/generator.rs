use anneal_core::config::*;
use anyhow::Result;
use regex::Regex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::LazyLock;

/// パスパラメーター置換用の正規表現（:id, <id>, {id} を検出）
static PATH_PARAM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r":(\w+)|<(\w+)>|\{(\w+)\}").expect("固定パターンなので必ずコンパイルできる")
});

/// OpenAPI パスパラメーター用
static OPENAPI_PARAM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{(\w+)\}").expect("固定パターンなので必ずコンパイルできる"));

use crate::html_scanner;
use crate::markdown;
use crate::openapi;
use crate::rust_analyzer;
use crate::tauri;

/// テスト生成オプション
#[derive(Debug, Clone)]
pub struct GenerateOptions {
    /// Rustソースディレクトリ
    pub source_dir: Option<PathBuf>,
    /// フレームワーク指定 (未指定時は自動検出)
    pub framework: Option<String>,
    /// OpenAPI仕様ファイルパス
    pub openapi_path: Option<PathBuf>,
    /// Tauriプロジェクトディレクトリ
    pub tauri_dir: Option<PathBuf>,
    /// HTMLディレクトリ
    pub html_dir: Option<PathBuf>,
    /// 設計書パス (Markdown)
    pub doc_path: Option<PathBuf>,
    /// 自動検出モード
    pub auto_detect: bool,
    /// ベースURL (APIテスト用)
    pub base_url: Option<String>,
    /// 出力フォーマット
    pub output_format: ConfigFormat,
}

/// テスト定義自動生成エンジン
pub struct TestGenerator {
    options: GenerateOptions,
}

impl TestGenerator {
    pub fn new(options: GenerateOptions) -> Self {
        Self { options }
    }

    /// テスト定義を生成
    pub fn generate(&self) -> Result<TestDefinition> {
        let mut def = TestDefinition {
            name: "Auto-generated Test Suite".to_string(),
            description: Some("Automatically generated from source analysis".to_string()),
            settings: GlobalSettings {
                report_formats: vec![
                    "json".to_string(),
                    "html".to_string(),
                    "junit-xml".to_string(),
                ],
                ..Default::default()
            },
            profiles: HashMap::new(),
            hooks: TestHooks::default(),
            web_tests: Vec::new(),
            native_tests: Vec::new(),
            api_tests: Vec::new(),
            static_analysis: None,
        };

        if self.options.auto_detect {
            self.auto_detect_and_generate(&mut def)?;
        } else {
            self.generate_from_options(&mut def)?;
        }

        Ok(def)
    }

    /// 自動検出モード: プロジェクトを走査して全ソースを分析
    fn auto_detect_and_generate(&self, def: &mut TestDefinition) -> Result<()> {
        let base = self
            .options
            .source_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));

        // 1. Rustフレームワーク検出
        let framework = rust_analyzer::detect_framework(&base);
        if framework != rust_analyzer::Framework::Unknown {
            tracing::info!("Detected framework: {}", framework);
            let routes = rust_analyzer::extract_routes(&base.join("src"), &framework)?;
            self.routes_to_api_tests(&routes, def);

            // Rustプロジェクトなら静的解析も追加
            def.static_analysis = Some(StaticAnalysisDef {
                patterns: vec!["src/**/*.rs".to_string()],
                rules: vec![
                    "no-unwrap".to_string(),
                    "todo-comments".to_string(),
                    "unsafe-usage".to_string(),
                ],
                tags: vec!["static".to_string()],
            });
        }

        // 2. OpenAPI仕様を検索
        let openapi_candidates = [
            base.join("openapi.json"),
            base.join("openapi.yaml"),
            base.join("openapi.yml"),
            base.join("swagger.json"),
            base.join("swagger.yaml"),
            base.join("docs/openapi.json"),
            base.join("docs/openapi.yaml"),
        ];
        for path in &openapi_candidates {
            if path.exists() {
                tracing::info!("Found OpenAPI spec: {}", path.display());
                let endpoints = openapi::parse_openapi(path)?;
                self.openapi_to_api_tests(&endpoints, def);
                break;
            }
        }

        // 3. Tauri設定を検索
        let tauri_candidates = [
            base.join("tauri.conf.json"),
            base.join("src-tauri/tauri.conf.json"),
        ];
        if tauri_candidates.iter().any(|p| p.exists()) {
            tracing::info!("Detected Tauri project");
            if let Ok(info) = tauri::parse_tauri_config(&base) {
                self.tauri_to_tests(&info, def);
            }
        }

        // 4. HTMLファイルを検索
        let html_dirs = [
            base.join("public"),
            base.join("static"),
            base.join("www"),
            base.join("dist"),
            base.join("templates"),
        ];
        for dir in &html_dirs {
            if dir.exists() {
                tracing::info!("Scanning HTML: {}", dir.display());
                if let Ok(result) = html_scanner::scan_html_dir(dir) {
                    self.html_to_web_tests(&result, def);
                }
                break;
            }
        }

        // 5. 設計書を検索
        let doc_candidates = [
            base.join("docs/design.md"),
            base.join("docs/spec.md"),
            base.join("docs/test-plan.md"),
            base.join("DESIGN.md"),
            base.join("SPEC.md"),
        ];
        for path in &doc_candidates {
            if path.exists() {
                tracing::info!("Found design doc: {}", path.display());
                let scenarios = markdown::parse_design_doc(path)?;
                self.scenarios_to_tests(&scenarios, def);
                break;
            }
        }

        // テスト名に自動検出元を反映
        def.name = format!("Auto-generated ({})", framework);

        Ok(())
    }

    /// 個別オプション指定モード
    fn generate_from_options(&self, def: &mut TestDefinition) -> Result<()> {
        // Rustソース解析
        if let Some(ref source_dir) = self.options.source_dir {
            let framework = if let Some(ref fw) = self.options.framework {
                match fw.as_str() {
                    "axum" => rust_analyzer::Framework::Axum,
                    "actix" | "actix-web" => rust_analyzer::Framework::ActixWeb,
                    "rocket" => rust_analyzer::Framework::Rocket,
                    _ => rust_analyzer::detect_framework(source_dir),
                }
            } else {
                rust_analyzer::detect_framework(source_dir)
            };

            let routes = rust_analyzer::extract_routes(source_dir, &framework)?;
            self.routes_to_api_tests(&routes, def);

            def.static_analysis = Some(StaticAnalysisDef {
                patterns: vec![format!("{}/**/*.rs", source_dir.display())],
                rules: vec![
                    "no-unwrap".to_string(),
                    "todo-comments".to_string(),
                    "unsafe-usage".to_string(),
                ],
                tags: vec!["static".to_string()],
            });
        }

        // OpenAPI
        if let Some(ref path) = self.options.openapi_path {
            let endpoints = openapi::parse_openapi(path)?;
            self.openapi_to_api_tests(&endpoints, def);
        }

        // Tauri
        if let Some(ref dir) = self.options.tauri_dir {
            if let Ok(info) = tauri::parse_tauri_config(dir) {
                self.tauri_to_tests(&info, def);
            }
        }

        // HTML
        if let Some(ref dir) = self.options.html_dir {
            let result = html_scanner::scan_html_dir(dir)?;
            self.html_to_web_tests(&result, def);
        }

        // Markdown設計書
        if let Some(ref path) = self.options.doc_path {
            let scenarios = markdown::parse_design_doc(path)?;
            self.scenarios_to_tests(&scenarios, def);
        }

        Ok(())
    }

    // ===== 変換ヘルパー =====

    fn routes_to_api_tests(
        &self,
        routes: &[rust_analyzer::DetectedRoute],
        def: &mut TestDefinition,
    ) {
        let base_url = self
            .options
            .base_url
            .clone()
            .unwrap_or_else(|| "http://localhost:3000".to_string());

        for route in routes {
            // パスパラメーターを仮値に置換
            let path = PATH_PARAM_RE.replace_all(&route.path, "1").to_string();
            // クエリパラメーターを除去
            let path = path.split('?').next().unwrap_or(&path).to_string();

            def.api_tests.push(ApiTestDef {
                name: format!("{} {} ({})", route.method, route.path, route.handler_name),
                description: Some(format!(
                    "Auto-generated from {} at {}:{}",
                    route.handler_name, route.file, route.line
                )),
                base_url: Some(base_url.clone()),
                tags: vec!["api".to_string(), "auto-generated".to_string()],
                retry: None,
                request: ApiRequestDef {
                    method: route.method.clone(),
                    path,
                    headers: HashMap::new(),
                    body: None,
                    timeout_secs: None,
                },
                expected: ApiExpectedDef {
                    status: Some(200),
                    ..Default::default()
                },
                extract: HashMap::new(),
                data_provider: None,
            });
        }
    }

    fn openapi_to_api_tests(
        &self,
        endpoints: &[openapi::OpenApiEndpoint],
        def: &mut TestDefinition,
    ) {
        let base_url = self
            .options
            .base_url
            .clone()
            .unwrap_or_else(|| "http://localhost:3000".to_string());

        for ep in endpoints {
            // パスパラメーターを仮値に置換
            let path = OPENAPI_PARAM_RE.replace_all(&ep.path, "1").to_string();

            let mut headers = HashMap::new();
            if let Some(ref ct) = ep.request_content_type {
                headers.insert("Content-Type".to_string(), ct.clone());
            }
            // ヘッダーパラメーター
            for param in &ep.parameters {
                if param.location == "header" {
                    headers.insert(
                        param.name.clone(),
                        param.example.clone().unwrap_or_default(),
                    );
                }
            }

            // クエリパラメーターをパスに付与
            let query_params: Vec<String> = ep
                .parameters
                .iter()
                .filter(|p| p.location == "query")
                .map(|p| format!("{}={}", p.name, p.example.as_deref().unwrap_or("test")))
                .collect();
            let full_path = if query_params.is_empty() {
                path
            } else {
                format!("{}?{}", path, query_params.join("&"))
            };

            let name = ep
                .summary
                .clone()
                .or_else(|| ep.operation_id.clone())
                .unwrap_or_else(|| format!("{} {}", ep.method, ep.path));

            let mut tags: Vec<String> = ep.tags.clone();
            tags.push("api".to_string());
            tags.push("auto-generated".to_string());
            tags.dedup();

            def.api_tests.push(ApiTestDef {
                name,
                description: ep.summary.clone(),
                base_url: Some(base_url.clone()),
                tags,
                retry: None,
                request: ApiRequestDef {
                    method: ep.method.clone(),
                    path: full_path,
                    headers,
                    body: ep.request_body_example.clone(),
                    timeout_secs: None,
                },
                expected: ApiExpectedDef {
                    status: Some(ep.response_status),
                    content_type: ep.response_content_type.clone(),
                    ..Default::default()
                },
                extract: HashMap::new(),
                data_provider: None,
            });
        }
    }

    fn tauri_to_tests(&self, info: &tauri::TauriAppInfo, def: &mut TestDefinition) {
        // ネイティブアプリテスト
        if let Some(ref exe) = info.executable_path {
            def.native_tests.push(NativeTestDef {
                name: format!("{} 起動確認", info.app_name),
                description: Some("アプリケーションが正常に起動することを確認".to_string()),
                executable: exe.clone(),
                args: vec![],
                launch_wait_secs: 5,
                tags: vec![
                    "native".to_string(),
                    "smoke".to_string(),
                    "auto-generated".to_string(),
                ],
                retry: None,
                actions: vec![
                    NativeAction::Wait { secs: 3 },
                    NativeAction::ScreenshotWindow {
                        label: "initial".to_string(),
                    },
                ],
                data_provider: None,
            });
        }

        // dev URLがあればWeb E2Eテストも生成
        if let Some(ref url) = info.dev_url {
            def.web_tests.push(WebTestDef {
                name: format!("{} フロントエンド確認", info.app_name),
                description: Some("Tauriアプリのフロントエンドが表示されることを確認".to_string()),
                url: url.clone(),
                headless: true,
                wait_secs: 3,
                tags: vec![
                    "web".to_string(),
                    "tauri".to_string(),
                    "auto-generated".to_string(),
                ],
                retry: None,
                actions: vec![WebAction::Screenshot {
                    label: "frontend".to_string(),
                }],
                assertions: vec![],
                data_provider: None,
            });
        }
    }

    fn html_to_web_tests(&self, result: &html_scanner::HtmlScanResult, def: &mut TestDefinition) {
        let base_url = self
            .options
            .base_url
            .clone()
            .unwrap_or_else(|| "http://localhost:3000".to_string());

        // フォームからテストを生成
        for form in &result.forms {
            let url = if form.action.starts_with("http") {
                form.action.clone()
            } else {
                format!("{}{}", base_url, form.action)
            };

            let mut actions: Vec<WebAction> = Vec::new();

            // フィールドに仮値を入力
            for field in &form.fields {
                let test_value = match field.field_type.as_str() {
                    "email" => "test@example.com".to_string(),
                    "password" => "testpassword".to_string(),
                    "number" => "42".to_string(),
                    "tel" => "090-1234-5678".to_string(),
                    _ => field
                        .placeholder
                        .clone()
                        .unwrap_or_else(|| format!("test_{}", field.name)),
                };

                actions.push(WebAction::Type {
                    selector: field.selector.clone(),
                    text: test_value,
                });
            }

            // スクリーンショット (入力後)
            actions.push(WebAction::Screenshot {
                label: "form_filled".to_string(),
            });

            // 送信ボタンクリック
            if let Some(ref selector) = form.submit_selector {
                actions.push(WebAction::Click {
                    selector: selector.clone(),
                });
                actions.push(WebAction::Wait { secs: 2 });
                actions.push(WebAction::Screenshot {
                    label: "after_submit".to_string(),
                });
            }

            def.web_tests.push(WebTestDef {
                name: format!("Form: {} {}", form.method, form.action),
                description: Some(format!("Auto-generated from {}", form.file)),
                url,
                headless: true,
                wait_secs: 2,
                tags: vec![
                    "web".to_string(),
                    "form".to_string(),
                    "auto-generated".to_string(),
                ],
                retry: None,
                actions,
                assertions: vec![],
                data_provider: None,
            });
        }

        // ページ遷移テスト (ユニークなリンク先)
        let mut seen_hrefs = std::collections::HashSet::new();
        for link in &result.links {
            if seen_hrefs.contains(&link.href) {
                continue;
            }
            seen_hrefs.insert(link.href.clone());

            let url = if link.href.starts_with("http") {
                link.href.clone()
            } else {
                format!("{}{}", base_url, link.href)
            };

            def.web_tests.push(WebTestDef {
                name: format!("Link: {}", link.text),
                description: Some(format!("Navigate to {}", link.href)),
                url,
                headless: true,
                wait_secs: 2,
                tags: vec![
                    "web".to_string(),
                    "navigation".to_string(),
                    "auto-generated".to_string(),
                ],
                retry: None,
                actions: vec![WebAction::Screenshot {
                    label: "page".to_string(),
                }],
                assertions: vec![],
                data_provider: None,
            });
        }
    }

    fn scenarios_to_tests(&self, scenarios: &[markdown::TestScenario], def: &mut TestDefinition) {
        let base_url = self
            .options
            .base_url
            .clone()
            .unwrap_or_else(|| "http://localhost:3000".to_string());

        for scenario in scenarios {
            match &scenario.category {
                markdown::ScenarioCategory::Api { method, path } => {
                    def.api_tests.push(ApiTestDef {
                        name: scenario.name.clone(),
                        description: scenario.description.clone(),
                        base_url: Some(base_url.clone()),
                        tags: vec!["api".to_string(), "from-doc".to_string()],
                        retry: None,
                        request: ApiRequestDef {
                            method: method.clone(),
                            path: path.clone(),
                            headers: HashMap::new(),
                            body: None,
                            timeout_secs: None,
                        },
                        expected: ApiExpectedDef {
                            status: Some(200),
                            ..Default::default()
                        },
                        extract: HashMap::new(),
                        data_provider: None,
                    });
                }
                markdown::ScenarioCategory::WebUi { url } => {
                    let test_url = if url.is_empty() {
                        base_url.clone()
                    } else {
                        url.clone()
                    };

                    def.web_tests.push(WebTestDef {
                        name: scenario.name.clone(),
                        description: scenario.description.clone(),
                        url: test_url,
                        headless: true,
                        wait_secs: 2,
                        tags: vec!["web".to_string(), "from-doc".to_string()],
                        retry: None,
                        actions: vec![WebAction::Screenshot {
                            label: "scenario".to_string(),
                        }],
                        assertions: vec![],
                        data_provider: None,
                    });
                }
                markdown::ScenarioCategory::General => {
                    // 一般シナリオ → Web テストとして生成
                    def.web_tests.push(WebTestDef {
                        name: scenario.name.clone(),
                        description: scenario.description.clone(),
                        url: base_url.clone(),
                        headless: true,
                        wait_secs: 2,
                        tags: vec!["web".to_string(), "from-doc".to_string()],
                        retry: None,
                        actions: vec![WebAction::Screenshot {
                            label: "scenario".to_string(),
                        }],
                        assertions: vec![],
                        data_provider: None,
                    });
                }
            }
        }
    }

    /// 生成したTestDefinitionを文字列に出力
    pub fn render(def: &TestDefinition, format: ConfigFormat) -> Result<String> {
        match format {
            ConfigFormat::Yaml => {
                serde_norway::to_string(def).map_err(|e| anyhow::anyhow!("{}", e))
            }
            ConfigFormat::Toml => toml::to_string_pretty(def).map_err(|e| anyhow::anyhow!("{}", e)),
            ConfigFormat::Json => {
                serde_json::to_string_pretty(def).map_err(|e| anyhow::anyhow!("{}", e))
            }
        }
    }
}
