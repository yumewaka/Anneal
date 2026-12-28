use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

static VAR_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\$\{([^}]+)\}").expect("固定パターンなので必ずコンパイルできる"));

/// テンプレート変数の解決コンテキスト
///
/// `${...}` 形式の変数を以下の優先順で解決する:
/// 1. `${env.VAR_NAME}` → `env_vars` マップ → OS 環境変数
/// 2. `${extract.name}` → `extracted` マップ（APIレスポンスから抽出した値）
/// 3. `${name}` → `variables` マップ（ユーザー定義変数）
///
/// 該当なしの場合は `${name}` のまま保持される（エラーにはならない）。
#[derive(Debug, Clone, Default)]
pub struct TemplateContext {
    /// ユーザー定義変数
    pub variables: HashMap<String, String>,
    /// APIレスポンスから抽出した値
    pub extracted: HashMap<String, String>,
    /// 環境変数
    pub env_vars: HashMap<String, String>,
}

impl TemplateContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// 変数を追加
    pub fn set_var(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.variables.insert(key.into(), value.into());
    }

    /// 抽出値を追加
    pub fn set_extracted(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.extracted.insert(key.into(), value.into());
    }

    /// 文字列内の ${...} を変数値で置換
    ///
    /// 解決順序:
    /// 1. ${env.VAR_NAME} -> 環境変数
    /// 2. ${extract.name} -> APIレスポンスから抽出した値
    /// 3. ${name} -> ユーザー定義変数
    pub fn resolve(&self, input: &str) -> String {
        VAR_PATTERN
            .replace_all(input, |caps: &regex::Captures| {
                let key = &caps[1];
                self.resolve_key(key)
                    .unwrap_or_else(|| format!("${{{}}}", key))
            })
            .to_string()
    }

    /// JSONの全文字列値を再帰的に置換
    pub fn resolve_json(&self, value: &serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::String(s) => serde_json::Value::String(self.resolve(s)),
            serde_json::Value::Array(arr) => {
                serde_json::Value::Array(arr.iter().map(|v| self.resolve_json(v)).collect())
            }
            serde_json::Value::Object(obj) => {
                let map = obj
                    .iter()
                    .map(|(k, v)| (self.resolve(k), self.resolve_json(v)))
                    .collect();
                serde_json::Value::Object(map)
            }
            other => other.clone(),
        }
    }

    fn resolve_key(&self, key: &str) -> Option<String> {
        if let Some(env_key) = key.strip_prefix("env.") {
            // 環境変数を参照
            self.env_vars
                .get(env_key)
                .cloned()
                .or_else(|| std::env::var(env_key).ok())
        } else if let Some(extract_key) = key.strip_prefix("extract.") {
            self.extracted.get(extract_key).cloned()
        } else {
            self.variables.get(key).cloned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simple_variable() {
        let mut ctx = TemplateContext::new();
        ctx.set_var("host", "example.com");
        assert_eq!(
            ctx.resolve("https://${host}/api"),
            "https://example.com/api"
        );
    }

    #[test]
    fn test_extract_variable() {
        let mut ctx = TemplateContext::new();
        ctx.set_extracted("token", "abc123");
        assert_eq!(ctx.resolve("Bearer ${extract.token}"), "Bearer abc123");
    }

    #[test]
    fn test_env_variable() {
        let mut ctx = TemplateContext::new();
        ctx.env_vars
            .insert("MY_VAR".to_string(), "hello".to_string());
        assert_eq!(ctx.resolve("${env.MY_VAR}"), "hello");
    }

    #[test]
    fn test_unresolved_kept() {
        let ctx = TemplateContext::new();
        assert_eq!(ctx.resolve("${unknown}"), "${unknown}");
    }

    #[test]
    fn test_multiple_vars() {
        let mut ctx = TemplateContext::new();
        ctx.set_var("a", "1");
        ctx.set_var("b", "2");
        assert_eq!(ctx.resolve("${a}+${b}"), "1+2");
    }

    #[test]
    fn test_resolve_json() {
        let mut ctx = TemplateContext::new();
        ctx.set_var("name", "test");
        let input = serde_json::json!({"user": "${name}", "count": 42});
        let resolved = ctx.resolve_json(&input);
        assert_eq!(resolved["user"], "test");
        assert_eq!(resolved["count"], 42);
    }
}
