use anneal_core::types::{TestCase, TestOutcome, TestResult};
use reqwest::{Client, Method, Response};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// APIリクエスト定義
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiRequest {
    pub method: String,
    pub url: String,
    pub headers: HashMap<String, String>,
    pub body: Option<serde_json::Value>,
    pub timeout: Option<Duration>,
}

impl ApiRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: "GET".to_string(),
            url: url.into(),
            headers: HashMap::new(),
            body: None,
            timeout: None,
        }
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self {
            method: "POST".to_string(),
            url: url.into(),
            headers: HashMap::new(),
            body: None,
            timeout: None,
        }
    }

    pub fn put(url: impl Into<String>) -> Self {
        Self {
            method: "PUT".to_string(),
            url: url.into(),
            headers: HashMap::new(),
            body: None,
            timeout: None,
        }
    }

    pub fn delete(url: impl Into<String>) -> Self {
        Self {
            method: "DELETE".to_string(),
            url: url.into(),
            headers: HashMap::new(),
            body: None,
            timeout: None,
        }
    }

    pub fn header(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(key.into(), value.into());
        self
    }

    pub fn json_body(mut self, body: serde_json::Value) -> Self {
        self.body = Some(body);
        self
    }

    pub fn timeout(mut self, duration: Duration) -> Self {
        self.timeout = Some(duration);
        self
    }
}

/// APIテスト用クライアント
pub struct ApiTestClient {
    client: Client,
    base_url: Option<String>,
    default_headers: HashMap<String, String>,
}

impl ApiTestClient {
    pub fn new() -> anneal_core::Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| anneal_core::AppTestError::Http(e.to_string()))?;

        Ok(Self {
            client,
            base_url: None,
            default_headers: HashMap::new(),
        })
    }

    /// ベースURLを設定
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = Some(base_url.into());
        self
    }

    /// デフォルトヘッダーを追加
    pub fn with_default_header(
        mut self,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        self.default_headers.insert(key.into(), value.into());
        self
    }

    /// URLを解決（ベースURL + パス）
    fn resolve_url(&self, url: &str) -> String {
        if url.starts_with("http://") || url.starts_with("https://") {
            url.to_string()
        } else if let Some(ref base) = self.base_url {
            format!("{}{}", base.trim_end_matches('/'), url)
        } else {
            url.to_string()
        }
    }

    /// リクエストを送信
    pub async fn send(&self, request: &ApiRequest) -> anneal_core::Result<Response> {
        let url = self.resolve_url(&request.url);
        let method: Method = request
            .method
            .parse()
            .map_err(|e| anneal_core::AppTestError::Http(format!("Invalid method: {}", e)))?;

        let mut req_builder = self.client.request(method, &url);

        // デフォルトヘッダーを適用
        for (key, value) in &self.default_headers {
            req_builder = req_builder.header(key, value);
        }

        // リクエスト固有ヘッダーを適用
        for (key, value) in &request.headers {
            req_builder = req_builder.header(key, value);
        }

        // ボディを設定
        if let Some(ref body) = request.body {
            req_builder = req_builder.json(body);
        }

        // タイムアウト
        if let Some(timeout) = request.timeout {
            req_builder = req_builder.timeout(timeout);
        }

        req_builder
            .send()
            .await
            .map_err(|e| anneal_core::AppTestError::Http(e.to_string()))
    }

    /// APIテストを実行しTestResultを返すヘルパー
    pub async fn run_test<F, Fut>(
        &self,
        name: &str,
        request: &ApiRequest,
        validate: F,
    ) -> anneal_core::Result<TestResult>
    where
        F: FnOnce(Response) -> Fut,
        Fut: std::future::Future<Output = anneal_core::Result<()>>,
    {
        let start = Instant::now();
        let started_at = chrono::Utc::now();

        let mut metadata = HashMap::new();
        metadata.insert(
            "request_method".to_string(),
            serde_json::Value::String(request.method.clone()),
        );
        metadata.insert(
            "request_url".to_string(),
            serde_json::Value::String(self.resolve_url(&request.url)),
        );

        let response = match self.send(request).await {
            Ok(resp) => resp,
            Err(e) => {
                return Ok(TestResult {
                    test_case: TestCase {
                        name: name.to_string(),
                        description: None,
                        category: "api".to_string(),
                        tags: vec!["api".to_string()],
                    },
                    outcome: TestOutcome::Error,
                    message: Some(format!("Request failed: {}", e)),
                    duration: start.elapsed(),
                    screenshots: vec![],
                    metadata,
                    started_at,
                });
            }
        };

        metadata.insert(
            "response_status".to_string(),
            serde_json::Value::Number(response.status().as_u16().into()),
        );

        let outcome = match validate(response).await {
            Ok(()) => TestOutcome::Passed,
            Err(e) => {
                return Ok(TestResult {
                    test_case: TestCase {
                        name: name.to_string(),
                        description: None,
                        category: "api".to_string(),
                        tags: vec!["api".to_string()],
                    },
                    outcome: TestOutcome::Failed,
                    message: Some(e.to_string()),
                    duration: start.elapsed(),
                    screenshots: vec![],
                    metadata,
                    started_at,
                });
            }
        };

        Ok(TestResult {
            test_case: TestCase {
                name: name.to_string(),
                description: None,
                category: "api".to_string(),
                tags: vec!["api".to_string()],
            },
            outcome,
            message: None,
            duration: start.elapsed(),
            screenshots: vec![],
            metadata,
            started_at,
        })
    }
}
