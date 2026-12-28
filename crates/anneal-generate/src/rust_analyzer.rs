use anyhow::Result;
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

static AXUM_ROUTE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\.route\(\s*"([^"]+)"\s*,\s*([^)]+\))\s*\)"#)
        .expect("固定パターンなので必ずコンパイルできる")
});

static AXUM_METHOD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(get|post|put|delete|patch|head|options)\((\w+)\)")
        .expect("固定パターンなので必ずコンパイルできる")
});

static AXUM_METHOD_ROUTE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\.(get|post|put|delete|patch)\(\s*"([^"]+)"\s*,\s*(\w+)"#)
        .expect("固定パターンなので必ずコンパイルできる")
});

static ACTIX_ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"#\[(get|post|put|delete|patch|head)\(\s*"([^"]+)"\s*\)\]"#)
        .expect("固定パターンなので必ずコンパイルできる")
});

static ACTIX_RESOURCE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"resource\(\s*"([^"]+)"\s*\)"#).expect("固定パターンなので必ずコンパイルできる")
});

static ACTIX_WEB_METHOD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"web::(get|post|put|delete|patch)\(\s*\)\s*\.to\(\s*(\w+)"#)
        .expect("固定パターンなので必ずコンパイルできる")
});

static ROCKET_ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"#\[(get|post|put|delete|patch|head)\(\s*"([^"]+)"(?:\s*,\s*[^)]*)?\)\]"#)
        .expect("固定パターンなので必ずコンパイルできる")
});

static FN_NAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:pub\s+)?(?:async\s+)?fn\s+(\w+)")
        .expect("固定パターンなので必ずコンパイルできる")
});

/// 検出されたAPIルート情報
#[derive(Debug, Clone)]
pub struct DetectedRoute {
    pub method: String,
    pub path: String,
    pub handler_name: String,
    pub file: String,
    pub line: usize,
}

/// 検出されたフレームワーク
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Framework {
    Axum,
    ActixWeb,
    Rocket,
    Unknown,
}

impl std::fmt::Display for Framework {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Framework::Axum => write!(f, "axum"),
            Framework::ActixWeb => write!(f, "actix-web"),
            Framework::Rocket => write!(f, "rocket"),
            Framework::Unknown => write!(f, "unknown"),
        }
    }
}

/// Cargo.toml からフレームワークを自動検出
pub fn detect_framework(project_dir: &Path) -> Framework {
    let cargo_toml = project_dir.join("Cargo.toml");
    if let Ok(content) = std::fs::read_to_string(&cargo_toml) {
        if content.contains("axum") {
            return Framework::Axum;
        }
        if content.contains("actix-web") {
            return Framework::ActixWeb;
        }
        if content.contains("rocket") {
            return Framework::Rocket;
        }
    }
    Framework::Unknown
}

/// Rustソースコードからルート定義を抽出
pub fn extract_routes(source_dir: &Path, framework: &Framework) -> Result<Vec<DetectedRoute>> {
    let pattern = source_dir.join("**/*.rs");
    let files: Vec<_> = glob::glob(pattern.to_str().unwrap_or("**/*.rs"))?
        .filter_map(|e| e.ok())
        .collect();

    let mut routes = Vec::new();

    for file in &files {
        let source = std::fs::read_to_string(file)?;
        let file_str = file.display().to_string();

        match framework {
            Framework::Axum => {
                routes.extend(extract_axum_routes(&source, &file_str));
            }
            Framework::ActixWeb => {
                routes.extend(extract_actix_routes(&source, &file_str));
            }
            Framework::Rocket => {
                routes.extend(extract_rocket_routes(&source, &file_str));
            }
            Framework::Unknown => {
                // 全パターンを試行
                routes.extend(extract_axum_routes(&source, &file_str));
                routes.extend(extract_actix_routes(&source, &file_str));
                routes.extend(extract_rocket_routes(&source, &file_str));
            }
        }
    }

    tracing::info!(
        "Detected {} routes from {} files (framework: {})",
        routes.len(),
        files.len(),
        framework
    );

    Ok(routes)
}

/// axum のルート定義を抽出
/// .route("/path", get(handler)) / .route("/path", post(handler).put(handler2))
fn extract_axum_routes(source: &str, file: &str) -> Vec<DetectedRoute> {
    let mut routes = Vec::new();

    // .route("path", method(handler)) パターン

    for (line_num, line) in source.lines().enumerate() {
        if let Some(caps) = AXUM_ROUTE_RE.captures(line) {
            let path = caps[1].to_string();
            let methods_str = &caps[2];

            for mcap in AXUM_METHOD_RE.captures_iter(methods_str) {
                routes.push(DetectedRoute {
                    method: mcap[1].to_uppercase(),
                    path: path.clone(),
                    handler_name: mcap[2].to_string(),
                    file: file.to_string(),
                    line: line_num + 1,
                });
            }
        }
    }

    // Router::new() チェーンも走査 (.get("/path", handler) 形式)
    for (line_num, line) in source.lines().enumerate() {
        for mcap in AXUM_METHOD_ROUTE_RE.captures_iter(line) {
            routes.push(DetectedRoute {
                method: mcap[1].to_uppercase(),
                path: mcap[2].to_string(),
                handler_name: mcap[3].to_string(),
                file: file.to_string(),
                line: line_num + 1,
            });
        }
    }

    routes
}

/// actix-web の属性マクロからルートを抽出
/// #[get("/path")] / #[post("/path")]
fn extract_actix_routes(source: &str, file: &str) -> Vec<DetectedRoute> {
    let mut routes = Vec::new();

    let lines: Vec<&str> = source.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if let Some(caps) = ACTIX_ATTR_RE.captures(line) {
            let method = caps[1].to_uppercase();
            let path = caps[2].to_string();

            // 次の行から関数名を取得
            let handler = if i + 1 < lines.len() {
                extract_fn_name(lines[i + 1]).unwrap_or_else(|| "handler".to_string())
            } else {
                "handler".to_string()
            };

            routes.push(DetectedRoute {
                method,
                path,
                handler_name: handler,
                file: file.to_string(),
                line: i + 1,
            });
        }
    }

    // web::resource("/path").route(web::get().to(handler)) パターン

    for (line_num, line) in source.lines().enumerate() {
        if let Some(rcap) = ACTIX_RESOURCE_RE.captures(line) {
            let path = rcap[1].to_string();
            for mcap in ACTIX_WEB_METHOD_RE.captures_iter(line) {
                routes.push(DetectedRoute {
                    method: mcap[1].to_uppercase(),
                    path: path.clone(),
                    handler_name: mcap[2].to_string(),
                    file: file.to_string(),
                    line: line_num + 1,
                });
            }
        }
    }

    routes
}

/// Rocket の属性マクロからルートを抽出
/// #[get("/path")] / #[post("/path")]
fn extract_rocket_routes(source: &str, file: &str) -> Vec<DetectedRoute> {
    let mut routes = Vec::new();

    let lines: Vec<&str> = source.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if let Some(caps) = ROCKET_ATTR_RE.captures(line) {
            let method = caps[1].to_uppercase();
            let path = caps[2].to_string();

            let handler = if i + 1 < lines.len() {
                extract_fn_name(lines[i + 1]).unwrap_or_else(|| "handler".to_string())
            } else {
                "handler".to_string()
            };

            routes.push(DetectedRoute {
                method,
                path,
                handler_name: handler,
                file: file.to_string(),
                line: i + 1,
            });
        }
    }

    routes
}

fn extract_fn_name(line: &str) -> Option<String> {
    FN_NAME_RE.captures(line).map(|c| c[1].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_axum_routes() {
        let source = r#"
let app = Router::new()
    .route("/api/users", get(list_users))
    .route("/api/users/:id", get(get_user))
    .route("/api/users", post(create_user));
"#;
        let routes = extract_axum_routes(source, "test.rs");
        assert_eq!(routes.len(), 3);
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[0].path, "/api/users");
        assert_eq!(routes[0].handler_name, "list_users");
        assert_eq!(routes[2].method, "POST");
    }

    #[test]
    fn test_extract_actix_routes() {
        let source = r#"
#[get("/api/health")]
async fn health() -> impl Responder { }

#[post("/api/login")]
async fn login(body: web::Json<LoginReq>) -> impl Responder { }
"#;
        let routes = extract_actix_routes(source, "test.rs");
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[0].path, "/api/health");
        assert_eq!(routes[0].handler_name, "health");
        assert_eq!(routes[1].method, "POST");
        assert_eq!(routes[1].path, "/api/login");
    }

    #[test]
    fn test_extract_rocket_routes() {
        let source = r#"
#[get("/api/items?<page>&<limit>")]
fn list_items(page: u32, limit: u32) -> Json<Vec<Item>> { }

#[post("/api/items", data = "<item>")]
fn create_item(item: Json<NewItem>) -> Json<Item> { }
"#;
        let routes = extract_rocket_routes(source, "test.rs");
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[0].path, "/api/items?<page>&<limit>");
        assert_eq!(routes[1].method, "POST");
    }

    #[test]
    fn all_patterns_compile() {
        for re in [
            &AXUM_ROUTE_RE,
            &AXUM_METHOD_RE,
            &AXUM_METHOD_ROUTE_RE,
            &ACTIX_ATTR_RE,
            &ACTIX_RESOURCE_RE,
            &ACTIX_WEB_METHOD_RE,
            &ROCKET_ATTR_RE,
            &FN_NAME_RE,
        ] {
            LazyLock::force(re);
        }
    }
}
