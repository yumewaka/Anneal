use crate::error::{AppTestError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// テスト定義ファイルのフォーマット
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFormat {
    Yaml,
    Toml,
    Json,
}

impl ConfigFormat {
    pub fn from_extension(path: &Path) -> Result<Self> {
        match path.extension().and_then(|e| e.to_str()) {
            Some("yaml" | "yml") => Ok(Self::Yaml),
            Some("toml") => Ok(Self::Toml),
            Some("json") => Ok(Self::Json),
            Some(ext) => Err(AppTestError::Config(format!(
                "Unsupported file extension: .{ext} (supported: .yaml, .yml, .toml, .json)"
            ))),
            None => Err(AppTestError::Config(
                "File has no extension. Cannot determine format.".to_string(),
            )),
        }
    }
}

// ===== テスト定義ファイルのルート構造 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestDefinition {
    #[serde(default = "default_suite_name")]
    pub name: String,

    #[serde(default)]
    pub description: Option<String>,

    #[serde(default)]
    pub settings: GlobalSettings,

    /// 環境プロファイル (dev, staging, prod 等)
    #[serde(default)]
    pub profiles: HashMap<String, ProfileOverrides>,

    /// グローバルフック
    #[serde(default)]
    pub hooks: TestHooks,

    #[serde(default)]
    pub web_tests: Vec<WebTestDef>,

    #[serde(default)]
    pub native_tests: Vec<NativeTestDef>,

    #[serde(default)]
    pub api_tests: Vec<ApiTestDef>,

    #[serde(default)]
    pub static_analysis: Option<StaticAnalysisDef>,
}

fn default_suite_name() -> String {
    "Test Suite".to_string()
}

// ===== グローバル設定 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalSettings {
    #[serde(default = "default_output_dir")]
    pub output_dir: PathBuf,

    #[serde(default = "default_true")]
    pub capture_screenshots: bool,

    /// タグフィルター式 (例: "api AND !slow", "web OR smoke")
    #[serde(default)]
    pub tag_filter: Option<String>,

    #[serde(default)]
    pub env_vars: HashMap<String, String>,

    #[serde(default = "default_report_formats")]
    pub report_formats: Vec<String>,

    #[serde(default = "default_timeout_secs")]
    pub default_timeout_secs: u64,

    /// テストの並列実行
    #[serde(default)]
    pub parallel: bool,

    /// 並列実行時の最大同時実行数 (0 = 無制限)
    #[serde(default)]
    pub max_concurrency: usize,

    /// デフォルトリトライ設定
    #[serde(default)]
    pub retry: RetryConfig,

    /// スクリーンショットベースライン設定
    #[serde(default)]
    pub baseline: Option<BaselineConfig>,

    /// 変数定義 (テスト定義内で ${var_name} として参照可能)
    #[serde(default)]
    pub variables: HashMap<String, String>,

    /// プラグインレポーター (名前 -> コマンド)
    #[serde(default)]
    pub plugin_reporters: HashMap<String, String>,

    /// APIテストチェーンで失敗時に後続テストを中断するか
    #[serde(default)]
    pub stop_chain_on_failure: bool,

    /// Web E2E でブラウザに渡す追加の起動引数
    /// （例: Docker コンテナ内で root 実行するときの `--no-sandbox`）
    #[serde(default)]
    pub browser_args: Vec<String>,
}

impl Default for GlobalSettings {
    fn default() -> Self {
        Self {
            output_dir: default_output_dir(),
            capture_screenshots: true,
            tag_filter: None,
            env_vars: HashMap::new(),
            report_formats: default_report_formats(),
            default_timeout_secs: default_timeout_secs(),
            parallel: false,
            max_concurrency: 0,
            retry: RetryConfig::default(),
            baseline: None,
            variables: HashMap::new(),
            plugin_reporters: HashMap::new(),
            stop_chain_on_failure: false,
            browser_args: Vec::new(),
        }
    }
}

fn default_output_dir() -> PathBuf {
    PathBuf::from("./test-output")
}

fn default_true() -> bool {
    true
}

fn default_report_formats() -> Vec<String> {
    vec!["json".to_string(), "html".to_string()]
}

fn default_timeout_secs() -> u64 {
    30
}

// ===== リトライ設定 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetryConfig {
    /// 最大試行回数 (1 = リトライなし。0 は 1 として扱う)
    #[serde(default = "default_max_attempts")]
    pub max_attempts: u32,
    /// リトライ間隔 (ミリ秒)
    #[serde(default = "default_delay_ms")]
    pub delay_ms: u64,
    /// バックオフ倍率 (1.0 = 固定間隔)
    #[serde(default = "default_backoff")]
    pub backoff_multiplier: f64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_attempts: 1,
            delay_ms: 1000,
            backoff_multiplier: 1.0,
        }
    }
}

impl RetryConfig {
    /// 実際の試行回数。max_attempts に 0 が指定されても、テストは必ず 1 回実行する
    pub fn attempts(&self) -> u32 {
        self.max_attempts.max(1)
    }
}

fn default_max_attempts() -> u32 {
    1
}
fn default_delay_ms() -> u64 {
    1000
}
fn default_backoff() -> f64 {
    1.0
}

// ===== ベースライン設定 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineConfig {
    /// ベースライン画像の保存ディレクトリ
    #[serde(default = "default_baseline_dir")]
    pub baseline_dir: PathBuf,
    /// 許容する差分の閾値 (0.0 - 1.0)
    #[serde(default = "default_threshold")]
    pub threshold: f64,
    /// ベースラインを更新するか
    #[serde(default)]
    pub update_baseline: bool,
}

fn default_baseline_dir() -> PathBuf {
    PathBuf::from("./test-baselines")
}
fn default_threshold() -> f64 {
    0.01
}

// ===== 環境プロファイル =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileOverrides {
    #[serde(default)]
    pub env_vars: HashMap<String, String>,
    #[serde(default)]
    pub variables: HashMap<String, String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub output_dir: Option<PathBuf>,
}

// ===== フック定義 =====

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TestHooks {
    #[serde(default)]
    pub before_all: Vec<HookAction>,
    #[serde(default)]
    pub after_all: Vec<HookAction>,
    #[serde(default)]
    pub before_each: Vec<HookAction>,
    #[serde(default)]
    pub after_each: Vec<HookAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HookAction {
    /// シェルコマンド実行
    Shell { command: String },
    /// HTTP リクエスト
    HttpRequest {
        method: String,
        url: String,
        #[serde(default)]
        headers: HashMap<String, String>,
        #[serde(default)]
        body: Option<serde_json::Value>,
    },
    /// 待機
    Wait { secs: u64 },
    /// ログ出力
    Log { message: String },
}

// ===== Web E2E テスト定義 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebTestDef {
    pub name: String,

    #[serde(default)]
    pub description: Option<String>,

    pub url: String,

    #[serde(default = "default_true")]
    pub headless: bool,

    #[serde(default = "default_wait_secs")]
    pub wait_secs: u64,

    #[serde(default)]
    pub tags: Vec<String>,

    /// テスト固有リトライ設定 (未指定時はグローバル設定を使用)
    #[serde(default)]
    pub retry: Option<RetryConfig>,

    #[serde(default)]
    pub actions: Vec<WebAction>,

    #[serde(default)]
    pub assertions: Vec<WebAssertion>,

    /// テストデータプロバイダー（パラメータ化テスト用）
    #[serde(default)]
    pub data_provider: Option<DataProvider>,
}

fn default_wait_secs() -> u64 {
    2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WebAction {
    Navigate { url: String },
    Click { selector: String },
    Type { selector: String, text: String },
    Wait { secs: u64 },
    Screenshot { label: String },
    Execute { script: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WebAssertion {
    TitleEquals { expected: String },
    TitleContains { expected: String },
    ElementExists { selector: String },
    ElementText { selector: String, expected: String },
    UrlEquals { expected: String },
    UrlContains { expected: String },
}

// ===== ネイティブアプリ E2E テスト定義 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeTestDef {
    pub name: String,

    #[serde(default)]
    pub description: Option<String>,

    pub executable: PathBuf,

    #[serde(default)]
    pub args: Vec<String>,

    #[serde(default = "default_launch_wait_secs")]
    pub launch_wait_secs: u64,

    #[serde(default)]
    pub tags: Vec<String>,

    #[serde(default)]
    pub retry: Option<RetryConfig>,

    #[serde(default)]
    pub actions: Vec<NativeAction>,

    /// テストデータプロバイダー（パラメータ化テスト用）
    #[serde(default)]
    pub data_provider: Option<DataProvider>,
}

fn default_launch_wait_secs() -> u64 {
    3
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NativeAction {
    // --- 基本 ---
    /// 待機 (秒)
    Wait { secs: u64 },
    /// 待機 (ミリ秒)
    WaitMs { ms: u64 },

    // --- スクリーンショット ---
    /// スクリーンショット（画面全体）
    ScreenshotFull { label: String },
    /// スクリーンショット（ウィンドウ）
    ScreenshotWindow { label: String },

    // --- キーボード ---
    /// キー入力（単一キー: enter, tab, escape, f1-f12, etc.）
    KeyPress { key: String },
    /// キー長押し
    KeyDown { key: String },
    /// キーリリース
    KeyUp { key: String },
    /// 文字列入力（テキストを1文字ずつタイプ）
    TypeText { text: String },
    /// 修飾キー付きキー入力（例: ctrl+c, alt+f4, ctrl+shift+s）
    Hotkey { keys: String },

    // --- マウス ---
    /// マウスクリック（座標指定、ボタン省略時は左）
    Click {
        x: i32,
        y: i32,
        #[serde(default = "default_left")]
        button: String,
    },
    /// マウスダブルクリック
    DoubleClick { x: i32, y: i32 },
    /// マウス右クリック
    RightClick { x: i32, y: i32 },
    /// マウス移動
    MouseMove { x: i32, y: i32 },
    /// マウスドラッグ（from → to）
    Drag {
        from_x: i32,
        from_y: i32,
        to_x: i32,
        to_y: i32,
    },
    /// マウスホイールスクロール（正=上、負=下）
    Scroll { delta: i32 },

    // --- ウィンドウ操作 ---
    /// ウィンドウリサイズ
    ResizeWindow { width: u32, height: u32 },
    /// ウィンドウ移動
    MoveWindow { x: i32, y: i32 },
    /// ウィンドウ最大化
    MaximizeWindow,
    /// ウィンドウ最小化
    MinimizeWindow,
    /// ウィンドウを元のサイズに復元
    RestoreWindow,
    /// ウィンドウにフォーカス
    FocusWindow,
    /// ウィンドウを閉じる
    CloseWindow,

    // --- プロセス ---
    /// 外部コマンド実行
    Shell { command: String },
    /// ログ出力
    Log { message: String },
}

fn default_left() -> String {
    "left".to_string()
}

// ===== WebAPI テスト定義 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiTestDef {
    pub name: String,

    #[serde(default)]
    pub description: Option<String>,

    #[serde(default)]
    pub base_url: Option<String>,

    #[serde(default)]
    pub tags: Vec<String>,

    #[serde(default)]
    pub retry: Option<RetryConfig>,

    pub request: ApiRequestDef,

    #[serde(default)]
    pub expected: ApiExpectedDef,

    /// レスポンスから値を抽出 (変数名 -> JSON Pointer)
    /// 後続テストで ${extract.変数名} として参照可能
    #[serde(default)]
    pub extract: HashMap<String, String>,

    /// テストデータプロバイダー（パラメータ化テスト用）
    #[serde(default)]
    pub data_provider: Option<DataProvider>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiRequestDef {
    #[serde(default = "default_method")]
    pub method: String,

    pub path: String,

    #[serde(default)]
    pub headers: HashMap<String, String>,

    #[serde(default)]
    pub body: Option<serde_json::Value>,

    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

fn default_method() -> String {
    "GET".to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApiExpectedDef {
    #[serde(default)]
    pub status: Option<u16>,

    #[serde(default)]
    pub headers: HashMap<String, String>,

    #[serde(default)]
    pub content_type: Option<String>,

    #[serde(default)]
    pub body: Option<serde_json::Value>,

    /// JSON Pointer -> 期待値
    #[serde(default)]
    pub json_fields: HashMap<String, serde_json::Value>,
}

// ===== 静的解析定義 =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticAnalysisDef {
    #[serde(default = "default_static_patterns")]
    pub patterns: Vec<String>,

    #[serde(default = "default_static_rules")]
    pub rules: Vec<String>,

    #[serde(default)]
    pub tags: Vec<String>,
}

fn default_static_patterns() -> Vec<String> {
    vec!["src/**/*.rs".to_string()]
}

fn default_static_rules() -> Vec<String> {
    vec![
        "no-unwrap".to_string(),
        "todo-comments".to_string(),
        "unsafe-usage".to_string(),
    ]
}

// ===== テストデータプロバイダー =====

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataProvider {
    /// データソースの種類
    pub source: DataSourceType,
    /// ファイルパス
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataSourceType {
    Csv,
    Json,
}

// ===== ロード機能 =====

impl TestDefinition {
    pub fn load(path: &Path) -> Result<Self> {
        let format = ConfigFormat::from_extension(path)?;
        Self::load_with_format(path, format)
    }

    pub fn load_with_format(path: &Path, format: ConfigFormat) -> Result<Self> {
        let content = std::fs::read_to_string(path).map_err(|e| {
            AppTestError::Config(format!("Failed to read {}: {}", path.display(), e))
        })?;
        let mut def = Self::parse(&content, format)?;

        // 定義ファイルからの相対パスを解決
        let base_dir = path
            .parent()
            .map(|p| {
                if p.as_os_str().is_empty() {
                    PathBuf::from(".")
                } else {
                    p.to_path_buf()
                }
            })
            .unwrap_or_else(|| PathBuf::from("."));
        def.resolve_paths(&base_dir);

        Ok(def)
    }

    /// 定義ファイル内の相対パスを、基準ディレクトリからの絶対パスに解決
    pub fn resolve_paths(&mut self, base_dir: &Path) {
        // native_tests の executable パスを解決
        for test in &mut self.native_tests {
            if test.executable.is_relative() {
                let resolved = base_dir.join(&test.executable);
                if resolved.exists() {
                    test.executable = resolved;
                }
                // 存在しない場合はカレントディレクトリからの相対パスとして残す
                // (NativeTestClient::launch で再度解決を試行)
            }
        }

        // output_dir の解決
        if self.settings.output_dir.is_relative() {
            self.settings.output_dir = base_dir.join(&self.settings.output_dir);
        }

        // baseline_dir の解決
        if let Some(ref mut bl) = self.settings.baseline {
            if bl.baseline_dir.is_relative() {
                bl.baseline_dir = base_dir.join(&bl.baseline_dir);
            }
        }

        // data_provider パスの解決
        for test in &mut self.api_tests {
            if let Some(ref mut dp) = test.data_provider {
                if dp.path.is_relative() {
                    let resolved = base_dir.join(&dp.path);
                    if resolved.exists() {
                        dp.path = resolved;
                    }
                }
            }
        }
        for test in &mut self.web_tests {
            if let Some(ref mut dp) = test.data_provider {
                if dp.path.is_relative() {
                    let resolved = base_dir.join(&dp.path);
                    if resolved.exists() {
                        dp.path = resolved;
                    }
                }
            }
        }
        for test in &mut self.native_tests {
            if let Some(ref mut dp) = test.data_provider {
                if dp.path.is_relative() {
                    let resolved = base_dir.join(&dp.path);
                    if resolved.exists() {
                        dp.path = resolved;
                    }
                }
            }
        }
    }

    pub fn parse(content: &str, format: ConfigFormat) -> Result<Self> {
        match format {
            ConfigFormat::Yaml => {
                serde_norway::from_str(content).map_err(|e| AppTestError::Parse(e.to_string()))
            }
            ConfigFormat::Toml => {
                toml::from_str(content).map_err(|e| AppTestError::Parse(e.to_string()))
            }
            ConfigFormat::Json => {
                serde_json::from_str(content).map_err(|e| AppTestError::Parse(e.to_string()))
            }
        }
    }

    /// プロファイルを適用してsettingsを上書き
    pub fn apply_profile(&mut self, profile_name: &str) -> Result<()> {
        let overrides =
            self.profiles.get(profile_name).cloned().ok_or_else(|| {
                AppTestError::Config(format!("Profile '{}' not found", profile_name))
            })?;

        self.settings.env_vars.extend(overrides.env_vars);
        self.settings.variables.extend(overrides.variables);

        if let Some(base_url) = overrides.base_url {
            // 全APIテストのbase_urlを上書き
            for test in &mut self.api_tests {
                if test.base_url.is_none() {
                    test.base_url = Some(base_url.clone());
                }
            }
        }
        if let Some(output_dir) = overrides.output_dir {
            self.settings.output_dir = output_dir;
        }

        Ok(())
    }

    pub fn to_context(&self) -> crate::types::TestContext {
        crate::types::TestContext {
            output_dir: self.settings.output_dir.clone(),
            capture_screenshots: self.settings.capture_screenshots,
            tag_filter: self.settings.tag_filter.clone(),
            env_vars: self.settings.env_vars.clone(),
        }
    }

    pub fn default_timeout(&self) -> Duration {
        Duration::from_secs(self.settings.default_timeout_secs)
    }

    /// 定義ファイルの検証 (dry-run 用)
    pub fn validate(&self) -> Vec<String> {
        let mut warnings = Vec::new();

        for test in &self.web_tests {
            if test.url.is_empty() {
                warnings.push(format!("web_test '{}': url is empty", test.name));
            }
        }
        for test in &self.native_tests {
            if !test.executable.exists() {
                warnings.push(format!(
                    "native_test '{}': executable not found: {}",
                    test.name,
                    test.executable.display()
                ));
            }
        }
        for test in &self.api_tests {
            if test.request.path.is_empty() {
                warnings.push(format!("api_test '{}': request path is empty", test.name));
            }
            if test.base_url.is_none() {
                warnings.push(format!(
                    "api_test '{}': no base_url (will use path as full URL)",
                    test.name
                ));
            }
        }

        let total = self.web_tests.len()
            + self.native_tests.len()
            + self.api_tests.len()
            + if self.static_analysis.is_some() { 1 } else { 0 };
        if total == 0 {
            warnings.push("No tests defined".to_string());
        }

        warnings
    }
}

// ===== データプロバイダー読み込み =====

impl DataProvider {
    /// CSVまたはJSONファイルからテストデータを読み込む
    pub fn load(&self) -> Result<Vec<HashMap<String, String>>> {
        match self.source {
            DataSourceType::Csv => self.load_csv(),
            DataSourceType::Json => self.load_json(),
        }
    }

    fn load_csv(&self) -> Result<Vec<HashMap<String, String>>> {
        let content = std::fs::read_to_string(&self.path)?;
        let mut rows = Vec::new();
        let mut lines = content.lines();

        let headers: Vec<&str> = match lines.next() {
            Some(h) => h.split(',').map(|s| s.trim()).collect(),
            None => return Ok(rows),
        };

        for line in lines {
            if line.trim().is_empty() {
                continue;
            }
            let values: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
            if values.len() != headers.len() {
                tracing::warn!(
                    "CSV row {} has {} columns, expected {} (headers). Missing values will be empty.",
                    rows.len() + 1,
                    values.len(),
                    headers.len()
                );
            }
            let mut row = HashMap::new();
            for (i, header) in headers.iter().enumerate() {
                row.insert(header.to_string(), values.get(i).unwrap_or(&"").to_string());
            }
            rows.push(row);
        }

        Ok(rows)
    }

    fn load_json(&self) -> Result<Vec<HashMap<String, String>>> {
        let content = std::fs::read_to_string(&self.path)?;
        let data: Vec<HashMap<String, serde_json::Value>> =
            serde_json::from_str(&content).map_err(|e| AppTestError::Parse(e.to_string()))?;

        Ok(data
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|(k, v)| {
                        let s = match v {
                            serde_json::Value::String(s) => s,
                            other => other.to_string(),
                        };
                        (k, s)
                    })
                    .collect()
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML_SAMPLE: &str = r#"
name: "Sample Test Suite"
description: "Example test definition"
settings:
  output_dir: "./output"
  capture_screenshots: true
  default_timeout_secs: 60
  parallel: true
  retry:
    max_attempts: 3
    delay_ms: 500
  variables:
    base_api: "https://api.example.com"

profiles:
  staging:
    base_url: "https://staging-api.example.com"
    variables:
      base_api: "https://staging-api.example.com"

hooks:
  before_all:
    - type: log
      message: "Starting test suite"
  after_each:
    - type: wait
      secs: 1

api_tests:
  - name: "Get users"
    base_url: "https://api.example.com"
    request:
      method: GET
      path: "/users"
    expected:
      status: 200
      content_type: "application/json"
    extract:
      first_user_id: "/0/id"
"#;

    const TOML_SAMPLE: &str = r#"
name = "Sample Test Suite"
description = "Example test definition"

[settings]
output_dir = "./output"
capture_screenshots = true
default_timeout_secs = 60

[[api_tests]]
name = "Get users"
base_url = "https://api.example.com"

[api_tests.request]
method = "GET"
path = "/users"

[api_tests.expected]
status = 200
content_type = "application/json"
"#;

    const JSON_SAMPLE: &str = r#"{
  "name": "Sample Test Suite",
  "settings": {
    "output_dir": "./output",
    "default_timeout_secs": 60
  },
  "api_tests": [
    {
      "name": "Get users",
      "base_url": "https://api.example.com",
      "request": { "method": "GET", "path": "/users" },
      "expected": { "status": 200 }
    }
  ]
}"#;

    #[test]
    fn test_parse_yaml_with_new_fields() {
        let def = TestDefinition::parse(YAML_SAMPLE, ConfigFormat::Yaml).unwrap();
        assert_eq!(def.name, "Sample Test Suite");
        assert!(def.settings.parallel);
        assert_eq!(def.settings.retry.max_attempts, 3);
        assert_eq!(
            def.settings.variables.get("base_api").unwrap(),
            "https://api.example.com"
        );
        assert!(def.profiles.contains_key("staging"));
        assert_eq!(def.hooks.before_all.len(), 1);
        assert_eq!(def.hooks.after_each.len(), 1);
        assert_eq!(
            def.api_tests[0].extract.get("first_user_id").unwrap(),
            "/0/id"
        );
    }

    #[test]
    fn test_parse_toml() {
        let def = TestDefinition::parse(TOML_SAMPLE, ConfigFormat::Toml).unwrap();
        assert_eq!(def.name, "Sample Test Suite");
        assert_eq!(def.api_tests.len(), 1);
    }

    #[test]
    fn test_parse_json() {
        let def = TestDefinition::parse(JSON_SAMPLE, ConfigFormat::Json).unwrap();
        assert_eq!(def.name, "Sample Test Suite");
        assert_eq!(def.settings.default_timeout_secs, 60);
    }

    #[test]
    fn test_defaults() {
        let def = TestDefinition::parse("{}", ConfigFormat::Json).unwrap();
        assert_eq!(def.name, "Test Suite");
        assert_eq!(def.settings.retry.max_attempts, 1);
        assert!(!def.settings.parallel);
        assert!(def.profiles.is_empty());
    }

    #[test]
    fn test_format_detection() {
        assert_eq!(
            ConfigFormat::from_extension(Path::new("test.yaml")).unwrap(),
            ConfigFormat::Yaml
        );
        assert_eq!(
            ConfigFormat::from_extension(Path::new("test.yml")).unwrap(),
            ConfigFormat::Yaml
        );
        assert_eq!(
            ConfigFormat::from_extension(Path::new("test.toml")).unwrap(),
            ConfigFormat::Toml
        );
        assert_eq!(
            ConfigFormat::from_extension(Path::new("test.json")).unwrap(),
            ConfigFormat::Json
        );
        assert!(ConfigFormat::from_extension(Path::new("test.txt")).is_err());
    }

    #[test]
    fn test_apply_profile() {
        let mut def = TestDefinition::parse(YAML_SAMPLE, ConfigFormat::Yaml).unwrap();
        def.apply_profile("staging").unwrap();
        assert_eq!(
            def.settings.variables.get("base_api").unwrap(),
            "https://staging-api.example.com"
        );
    }

    #[test]
    fn test_validate() {
        let def = TestDefinition::parse("{}", ConfigFormat::Json).unwrap();
        let warnings = def.validate();
        assert!(warnings.iter().any(|w| w.contains("No tests defined")));
    }
}
