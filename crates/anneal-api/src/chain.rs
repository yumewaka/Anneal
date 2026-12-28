use crate::client::{ApiRequest, ApiTestClient};
use anneal_core::config::{ApiExpectedDef, ApiTestDef, RetryConfig};
use anneal_core::template::TemplateContext;
use anneal_core::types::{TestCase, TestOutcome, TestResult};
use std::collections::HashMap;
use std::time::Instant;

/// APIテストチェーン: 複数のAPIテストを順番に実行し、レスポンスから値を抽出して後続テストに渡す
pub struct ApiTestChain {
    template_ctx: TemplateContext,
    global_retry: RetryConfig,
    stop_on_failure: bool,
}

impl ApiTestChain {
    pub fn new(template_ctx: TemplateContext) -> Self {
        Self {
            template_ctx,
            global_retry: RetryConfig::default(),
            stop_on_failure: false,
        }
    }

    pub fn with_retry(mut self, config: RetryConfig) -> Self {
        self.global_retry = config;
        self
    }

    pub fn with_stop_on_failure(mut self, stop: bool) -> Self {
        self.stop_on_failure = stop;
        self
    }

    /// テスト定義リストを順番に実行（抽出値はチェーン内で共有）
    pub async fn run_chain(
        &mut self,
        tests: &[ApiTestDef],
    ) -> anneal_core::Result<Vec<TestResult>> {
        let mut results = Vec::new();

        for test_def in tests {
            let retry_config = test_def
                .retry
                .clone()
                .unwrap_or_else(|| self.global_retry.clone());

            let mut last_result = None;
            let mut delay = std::time::Duration::from_millis(retry_config.delay_ms);

            for attempt in 1..=retry_config.attempts() {
                let result = self.run_single(test_def).await?;

                match result.outcome {
                    TestOutcome::Passed | TestOutcome::Skipped => {
                        if attempt > 1 {
                            tracing::info!(
                                "API test '{}' passed on attempt {}/{}",
                                result.test_case.name,
                                attempt,
                                retry_config.attempts()
                            );
                        }
                        last_result = Some(result);
                        break;
                    }
                    TestOutcome::Failed | TestOutcome::Error => {
                        tracing::warn!(
                            "API test '{}' failed on attempt {}/{}: {}",
                            result.test_case.name,
                            attempt,
                            retry_config.attempts(),
                            result.message.as_deref().unwrap_or("(no message)")
                        );
                        last_result = Some(result);

                        if attempt < retry_config.attempts() {
                            tokio::time::sleep(delay).await;
                            delay = std::time::Duration::from_secs_f64(
                                delay.as_secs_f64() * retry_config.backoff_multiplier,
                            );
                        }
                    }
                }
            }

            let result =
                last_result.expect("attempts() は 1 以上なので、ループは必ず 1 回以上実行される");
            let failed = matches!(result.outcome, TestOutcome::Failed | TestOutcome::Error);
            results.push(result);

            if failed && self.stop_on_failure {
                tracing::warn!("Chain stopped due to test failure (stop_chain_on_failure=true)");
                for remaining in tests.iter().skip(results.len()) {
                    results.push(TestResult {
                        test_case: make_test_case(remaining),
                        outcome: TestOutcome::Skipped,
                        message: Some("Skipped due to prior failure in chain".to_string()),
                        duration: std::time::Duration::ZERO,
                        screenshots: vec![],
                        metadata: HashMap::new(),
                        started_at: jiff::Timestamp::now(),
                    });
                }
                break;
            }
        }

        Ok(results)
    }

    /// 単一のAPIテストを実行（変数展開 + 値抽出対応）
    pub async fn run_single(&mut self, test_def: &ApiTestDef) -> anneal_core::Result<TestResult> {
        let start = Instant::now();
        let started_at = jiff::Timestamp::now();

        // 変数展開: URL, ヘッダー, ボディ
        let resolved_path = self.template_ctx.resolve(&test_def.request.path);
        let resolved_headers: HashMap<String, String> = test_def
            .request
            .headers
            .iter()
            .map(|(k, v)| (k.clone(), self.template_ctx.resolve(v)))
            .collect();
        let resolved_body = test_def
            .request
            .body
            .as_ref()
            .map(|b| self.template_ctx.resolve_json(b));

        let base_url = test_def
            .base_url
            .as_ref()
            .map(|u| self.template_ctx.resolve(u));

        // base_url + resolved_path から完全なURLを構築
        let full_url = match &base_url {
            Some(base) => {
                if resolved_path.starts_with("http://") || resolved_path.starts_with("https://") {
                    resolved_path.clone()
                } else {
                    format!("{}{}", base.trim_end_matches('/'), resolved_path)
                }
            }
            None => resolved_path.clone(),
        };

        let mut metadata = HashMap::new();
        metadata.insert(
            "request_method".to_string(),
            serde_json::Value::String(test_def.request.method.clone()),
        );
        metadata.insert(
            "request_url".to_string(),
            serde_json::Value::String(full_url.clone()),
        );

        // リクエスト構築（完全なURLを使用）
        let request = ApiRequest {
            method: test_def.request.method.clone(),
            url: full_url,
            headers: resolved_headers,
            body: resolved_body,
            timeout: test_def
                .request
                .timeout_secs
                .map(std::time::Duration::from_secs),
        };

        // base_url は既に full_url に組み込み済みなので、クライアントには渡さない
        let client = ApiTestClient::new()?;

        let response = match client.send(&request).await {
            Ok(resp) => resp,
            Err(e) => {
                return Ok(TestResult {
                    test_case: make_test_case(test_def),
                    outcome: TestOutcome::Error,
                    message: Some(format!("Request failed: {}", e)),
                    duration: start.elapsed(),
                    screenshots: vec![],
                    metadata,
                    started_at,
                });
            }
        };

        let status = response.status().as_u16();
        metadata.insert(
            "response_status".to_string(),
            serde_json::Value::Number(status.into()),
        );

        // レスポンスヘッダーを正規化して保存（キーを全て小文字に統一）
        let response_headers: HashMap<String, String> = response
            .headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_lowercase(),
                    v.to_str().unwrap_or("").to_string(),
                )
            })
            .collect();

        let body_bytes = response
            .bytes()
            .await
            .map_err(|e| anneal_core::AppTestError::Http(e.to_string()))?;

        let body_json: Option<serde_json::Value> = serde_json::from_slice(&body_bytes).ok();

        // 検証
        if let Err(e) = validate_response(status, &response_headers, &body_json, &test_def.expected)
        {
            return Ok(TestResult {
                test_case: make_test_case(test_def),
                outcome: TestOutcome::Failed,
                message: Some(e.to_string()),
                duration: start.elapsed(),
                screenshots: vec![],
                metadata,
                started_at,
            });
        }

        // 値抽出
        if let Some(ref body) = body_json {
            for (var_name, json_pointer) in &test_def.extract {
                // JSON Pointer のフォーマット検証
                if !json_pointer.is_empty() && !json_pointer.starts_with('/') {
                    tracing::warn!(
                        "Extract '{}': invalid JSON Pointer '{}' (must start with '/')",
                        var_name,
                        json_pointer
                    );
                    continue;
                }

                if let Some(value) = body.pointer(json_pointer) {
                    let str_value = match value {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    tracing::info!(
                        "Extracted '{}' = '{}' from {}",
                        var_name,
                        str_value,
                        json_pointer
                    );
                    self.template_ctx.set_extracted(var_name, &str_value);
                } else {
                    tracing::warn!(
                        "Extract '{}': JSON pointer '{}' not found in response",
                        var_name,
                        json_pointer
                    );
                }
            }
        }

        Ok(TestResult {
            test_case: make_test_case(test_def),
            outcome: TestOutcome::Passed,
            message: None,
            duration: start.elapsed(),
            screenshots: vec![],
            metadata,
            started_at,
        })
    }

    pub fn template_ctx(&self) -> &TemplateContext {
        &self.template_ctx
    }
}

fn make_test_case(test_def: &ApiTestDef) -> TestCase {
    TestCase {
        name: test_def.name.clone(),
        description: test_def.description.clone(),
        category: "api".to_string(),
        tags: test_def.tags.clone(),
    }
}

fn validate_response(
    status: u16,
    response_headers: &HashMap<String, String>,
    body_json: &Option<serde_json::Value>,
    expected: &ApiExpectedDef,
) -> anneal_core::Result<()> {
    // ステータスコード
    if let Some(expected_status) = expected.status {
        if status != expected_status {
            return Err(anneal_core::AppTestError::AssertionFailure {
                expected: format!("status {}", expected_status),
                actual: format!("status {}", status),
            });
        }
    }

    // ヘッダー検証（キーは小文字正規化済み）
    for (key, expected_value) in &expected.headers {
        let normalized_key = key.to_lowercase();
        match response_headers.get(&normalized_key) {
            Some(v) if v == expected_value => {}
            Some(v) => {
                return Err(anneal_core::AppTestError::AssertionFailure {
                    expected: format!("header '{}' = '{}'", key, expected_value),
                    actual: format!("header '{}' = '{}'", key, v),
                });
            }
            None => {
                return Err(anneal_core::AppTestError::AssertionFailure {
                    expected: format!("header '{}' exists", key),
                    actual: "header not found".to_string(),
                });
            }
        }
    }

    // Content-Type検証
    if let Some(ref expected_ct) = expected.content_type {
        let actual_ct = response_headers
            .get("content-type")
            .map(|s| s.as_str())
            .unwrap_or("");
        if !actual_ct.contains(expected_ct.as_str()) {
            return Err(anneal_core::AppTestError::AssertionFailure {
                expected: format!("Content-Type contains '{}'", expected_ct),
                actual: format!("Content-Type: '{}'", actual_ct),
            });
        }
    }

    // JSONフィールド検証
    if !expected.json_fields.is_empty() {
        let body = body_json.as_ref().ok_or_else(|| {
            anneal_core::AppTestError::Parse("Response body is not valid JSON".to_string())
        })?;

        for (pointer, expected_value) in &expected.json_fields {
            let actual = body.pointer(pointer).ok_or_else(|| {
                anneal_core::AppTestError::AssertionFailure {
                    expected: format!("field '{}' exists", pointer),
                    actual: "field not found".to_string(),
                }
            })?;
            if actual != expected_value {
                return Err(anneal_core::AppTestError::AssertionFailure {
                    expected: expected_value.to_string(),
                    actual: actual.to_string(),
                });
            }
        }
    } else if let Some(ref expected_body) = expected.body {
        let body = body_json.as_ref().ok_or_else(|| {
            anneal_core::AppTestError::Parse("Response body is not valid JSON".to_string())
        })?;
        if body != expected_body {
            return Err(anneal_core::AppTestError::AssertionFailure {
                expected: expected_body.to_string(),
                actual: body.to_string(),
            });
        }
    }

    Ok(())
}
