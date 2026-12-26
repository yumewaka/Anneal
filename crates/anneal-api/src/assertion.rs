use reqwest::Response;

/// レスポンスに対するアサーションヘルパー
pub struct ResponseAssertion;

impl ResponseAssertion {
    /// ステータスコードを検証
    pub fn status(response: &Response, expected: u16) -> anneal_core::Result<()> {
        let actual = response.status().as_u16();
        if actual != expected {
            return Err(anneal_core::AppTestError::AssertionFailure {
                expected: expected.to_string(),
                actual: actual.to_string(),
            });
        }
        Ok(())
    }

    /// ステータスコードが2xxであることを検証
    pub fn status_success(response: &Response) -> anneal_core::Result<()> {
        if !response.status().is_success() {
            return Err(anneal_core::AppTestError::AssertionFailure {
                expected: "2xx".to_string(),
                actual: response.status().as_u16().to_string(),
            });
        }
        Ok(())
    }

    /// レスポンスヘッダーの存在と値を検証
    pub fn header(response: &Response, key: &str, expected: &str) -> anneal_core::Result<()> {
        let actual = response
            .headers()
            .get(key)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| anneal_core::AppTestError::AssertionFailure {
                expected: format!("header '{}' = '{}'", key, expected),
                actual: format!("header '{}' not found", key),
            })?;

        if actual != expected {
            return Err(anneal_core::AppTestError::AssertionFailure {
                expected: expected.to_string(),
                actual: actual.to_string(),
            });
        }
        Ok(())
    }

    /// Content-Typeを検証
    pub fn content_type(response: &Response, expected: &str) -> anneal_core::Result<()> {
        let ct = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| anneal_core::AppTestError::AssertionFailure {
                expected: format!("Content-Type: {}", expected),
                actual: "Content-Type header not found".to_string(),
            })?;

        if !ct.contains(expected) {
            return Err(anneal_core::AppTestError::AssertionFailure {
                expected: expected.to_string(),
                actual: ct.to_string(),
            });
        }
        Ok(())
    }

    /// JSONレスポンスボディを取得・検証
    pub async fn json_body<T: serde::de::DeserializeOwned>(
        response: Response,
    ) -> anneal_core::Result<T> {
        response
            .json::<T>()
            .await
            .map_err(|e| anneal_core::AppTestError::Parse(e.to_string()))
    }

    /// JSONレスポンスの特定フィールドの値を検証
    pub async fn json_field(
        response: Response,
        field: &str,
        expected: &serde_json::Value,
    ) -> anneal_core::Result<()> {
        let body: serde_json::Value = response
            .json()
            .await
            .map_err(|e| anneal_core::AppTestError::Parse(e.to_string()))?;

        let actual =
            body.pointer(field)
                .ok_or_else(|| anneal_core::AppTestError::AssertionFailure {
                    expected: format!("field '{}' exists", field),
                    actual: "field not found".to_string(),
                })?;

        if actual != expected {
            return Err(anneal_core::AppTestError::AssertionFailure {
                expected: expected.to_string(),
                actual: actual.to_string(),
            });
        }
        Ok(())
    }
}
