use anyhow::Result;
use std::path::Path;

/// OpenAPI仕様から抽出されたエンドポイント情報
#[derive(Debug, Clone)]
pub struct OpenApiEndpoint {
    pub method: String,
    pub path: String,
    pub summary: Option<String>,
    pub operation_id: Option<String>,
    pub request_content_type: Option<String>,
    pub request_body_example: Option<serde_json::Value>,
    pub response_status: u16,
    pub response_content_type: Option<String>,
    pub parameters: Vec<OpenApiParam>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct OpenApiParam {
    pub name: String,
    pub location: String, // query, path, header
    pub required: bool,
    pub example: Option<String>,
}

/// OpenAPI仕様ファイルを読み込んでエンドポイント一覧を抽出
pub fn parse_openapi(path: &Path) -> Result<Vec<OpenApiEndpoint>> {
    let content = std::fs::read_to_string(path)?;

    // JSON or YAML を判定してパース
    let spec: serde_json::Value = if path
        .extension()
        .map_or(false, |e| e == "json")
    {
        serde_json::from_str(&content)?
    } else {
        serde_yaml::from_str(&content)?
    };

    extract_endpoints(&spec)
}

fn extract_endpoints(spec: &serde_json::Value) -> Result<Vec<OpenApiEndpoint>> {
    let mut endpoints = Vec::new();

    let paths = spec
        .get("paths")
        .and_then(|p| p.as_object())
        .unwrap_or(&serde_json::Map::new())
        .clone();

    let http_methods = [
        "get", "post", "put", "delete", "patch", "head", "options",
    ];

    for (path, path_item) in &paths {
        let path_item = match path_item.as_object() {
            Some(o) => o,
            None => continue,
        };

        // パスレベルのパラメーター
        let path_params = extract_parameters(path_item.get("parameters"));

        for method in &http_methods {
            if let Some(operation) = path_item.get(*method) {
                let summary = operation
                    .get("summary")
                    .and_then(|s| s.as_str())
                    .map(|s| s.to_string());

                let operation_id = operation
                    .get("operationId")
                    .and_then(|s| s.as_str())
                    .map(|s| s.to_string());

                let tags: Vec<String> = operation
                    .get("tags")
                    .and_then(|t| t.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str())
                            .map(|s| s.to_string())
                            .collect()
                    })
                    .unwrap_or_default();

                // リクエストボディ
                let (req_ct, req_body) = extract_request_body(operation.get("requestBody"));

                // パラメーター (パスレベル + オペレーションレベル)
                let mut params = path_params.clone();
                params.extend(extract_parameters(operation.get("parameters")));

                // レスポンス (最初の2xx or デフォルトを使用)
                let (resp_status, resp_ct) = extract_response_info(operation.get("responses"));

                endpoints.push(OpenApiEndpoint {
                    method: method.to_uppercase(),
                    path: path.clone(),
                    summary,
                    operation_id,
                    request_content_type: req_ct,
                    request_body_example: req_body,
                    response_status: resp_status,
                    response_content_type: resp_ct,
                    parameters: params,
                    tags,
                });
            }
        }
    }

    tracing::info!("Parsed {} endpoints from OpenAPI spec", endpoints.len());
    Ok(endpoints)
}

fn extract_parameters(params: Option<&serde_json::Value>) -> Vec<OpenApiParam> {
    let mut result = Vec::new();
    if let Some(arr) = params.and_then(|p| p.as_array()) {
        for param in arr {
            let name = param
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            let location = param
                .get("in")
                .and_then(|i| i.as_str())
                .unwrap_or("query")
                .to_string();
            let required = param
                .get("required")
                .and_then(|r| r.as_bool())
                .unwrap_or(false);
            let example = param
                .get("example")
                .or_else(|| {
                    param
                        .get("schema")
                        .and_then(|s| s.get("example"))
                })
                .map(|e| match e {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                });

            result.push(OpenApiParam {
                name,
                location,
                required,
                example,
            });
        }
    }
    result
}

fn extract_request_body(
    body: Option<&serde_json::Value>,
) -> (Option<String>, Option<serde_json::Value>) {
    let body = match body {
        Some(b) => b,
        None => return (None, None),
    };

    let content = match body.get("content").and_then(|c| c.as_object()) {
        Some(c) => c,
        None => return (None, None),
    };

    // application/json を優先
    for (ct, media) in content {
        if ct.contains("json") {
            let example = media
                .get("example")
                .or_else(|| {
                    media
                        .get("schema")
                        .and_then(|s| s.get("example"))
                })
                .cloned();
            return (Some(ct.clone()), example);
        }
    }

    // それ以外の最初のContent-Type
    if let Some((ct, media)) = content.iter().next() {
        let example = media.get("example").cloned();
        return (Some(ct.clone()), example);
    }

    (None, None)
}

fn extract_response_info(responses: Option<&serde_json::Value>) -> (u16, Option<String>) {
    let responses = match responses.and_then(|r| r.as_object()) {
        Some(r) => r,
        None => return (200, None),
    };

    // 2xx レスポンスを探す
    for status_str in ["200", "201", "202", "204"] {
        if let Some(resp) = responses.get(status_str) {
            let ct = resp
                .get("content")
                .and_then(|c| c.as_object())
                .and_then(|c| c.keys().next())
                .map(|s| s.to_string());
            return (status_str.parse().unwrap_or(200), ct);
        }
    }

    // default
    (200, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_openapi_json() {
        let spec = serde_json::json!({
            "openapi": "3.0.0",
            "paths": {
                "/api/users": {
                    "get": {
                        "summary": "List users",
                        "operationId": "listUsers",
                        "tags": ["users"],
                        "responses": {
                            "200": {
                                "content": { "application/json": {} }
                            }
                        }
                    },
                    "post": {
                        "summary": "Create user",
                        "requestBody": {
                            "content": {
                                "application/json": {
                                    "example": { "name": "test", "email": "test@test.com" }
                                }
                            }
                        },
                        "responses": {
                            "201": {
                                "content": { "application/json": {} }
                            }
                        }
                    }
                },
                "/api/users/{id}": {
                    "get": {
                        "parameters": [
                            { "name": "id", "in": "path", "required": true, "example": "1" }
                        ],
                        "responses": { "200": {} }
                    }
                }
            }
        });

        let endpoints = extract_endpoints(&spec).unwrap();
        assert_eq!(endpoints.len(), 3);
        assert_eq!(endpoints[0].method, "GET");
        assert_eq!(endpoints[0].path, "/api/users");
        assert_eq!(endpoints[1].method, "POST");
        assert!(endpoints[1].request_body_example.is_some());
        assert_eq!(endpoints[1].response_status, 201);
        assert_eq!(endpoints[2].parameters.len(), 1);
        assert_eq!(endpoints[2].parameters[0].name, "id");
    }
}
