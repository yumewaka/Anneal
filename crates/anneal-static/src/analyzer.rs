use crate::rules::{AnalysisRule, Finding};
use anneal_core::types::{TestCase, TestContext, TestOutcome, TestResult};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Rustソースコードの静的解析エンジン
pub struct StaticAnalyzer {
    rules: Vec<Box<dyn AnalysisRule>>,
    target_paths: Vec<PathBuf>,
}

impl Default for StaticAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl StaticAnalyzer {
    pub fn new() -> Self {
        Self {
            rules: Vec::new(),
            target_paths: Vec::new(),
        }
    }

    /// 解析ルールを追加
    pub fn add_rule(&mut self, rule: Box<dyn AnalysisRule>) {
        self.rules.push(rule);
    }

    /// 解析対象パスを追加（globパターン対応）
    pub fn add_target(&mut self, pattern: &str) -> anneal_core::Result<()> {
        let paths: Vec<PathBuf> = glob::glob(pattern)
            .map_err(|e| anneal_core::AppTestError::Config(e.to_string()))?
            .filter_map(|entry| entry.ok())
            .filter(|p| p.extension().is_some_and(|ext| ext == "rs"))
            .collect();

        tracing::info!("Found {} Rust files matching '{}'", paths.len(), pattern);
        self.target_paths.extend(paths);
        Ok(())
    }

    /// 単一ファイルを解析
    pub fn analyze_file(&self, path: &Path) -> anneal_core::Result<Vec<Finding>> {
        let source = std::fs::read_to_string(path)?;
        let syntax = syn::parse_file(&source)
            .map_err(|e| anneal_core::AppTestError::Parse(format!("{}: {}", path.display(), e)))?;

        let mut findings = Vec::new();
        for rule in &self.rules {
            let mut rule_findings = rule.check(&syntax, path);
            findings.append(&mut rule_findings);
        }

        Ok(findings)
    }

    /// 全対象ファイルを解析
    pub fn analyze_all(&self) -> anneal_core::Result<Vec<Finding>> {
        let mut all_findings = Vec::new();

        for path in &self.target_paths {
            match self.analyze_file(path) {
                Ok(findings) => {
                    if !findings.is_empty() {
                        tracing::info!(
                            "{}: {} findings",
                            path.display(),
                            findings.len()
                        );
                    }
                    all_findings.extend(findings);
                }
                Err(e) => {
                    tracing::warn!("Failed to analyze {}: {}", path.display(), e);
                }
            }
        }

        Ok(all_findings)
    }

    /// 静的解析をTestResultとして実行
    pub fn run_as_test(&self, _ctx: &TestContext) -> anneal_core::Result<TestResult> {
        let start = Instant::now();
        let started_at = chrono::Utc::now();

        let findings = self.analyze_all()?;

        let error_count = findings
            .iter()
            .filter(|f| f.severity == crate::rules::Severity::Error)
            .count();
        let warning_count = findings
            .iter()
            .filter(|f| f.severity == crate::rules::Severity::Warning)
            .count();

        let mut metadata = HashMap::new();
        metadata.insert(
            "total_findings".to_string(),
            serde_json::Value::Number(findings.len().into()),
        );
        metadata.insert(
            "errors".to_string(),
            serde_json::Value::Number(error_count.into()),
        );
        metadata.insert(
            "warnings".to_string(),
            serde_json::Value::Number(warning_count.into()),
        );
        metadata.insert(
            "files_analyzed".to_string(),
            serde_json::Value::Number(self.target_paths.len().into()),
        );

        // findings をJSONに変換してメタデータに追加
        if let Ok(findings_json) = serde_json::to_value(&findings) {
            metadata.insert("findings".to_string(), findings_json);
        }

        let outcome = if error_count > 0 {
            TestOutcome::Failed
        } else {
            TestOutcome::Passed
        };

        let message = if findings.is_empty() {
            None
        } else {
            Some(format!(
                "{} findings ({} errors, {} warnings)",
                findings.len(),
                error_count,
                warning_count
            ))
        };

        Ok(TestResult {
            test_case: TestCase {
                name: "static-analysis".to_string(),
                description: Some("Rust source code static analysis".to_string()),
                category: "static".to_string(),
                tags: vec!["static".to_string()],
            },
            outcome,
            message,
            duration: start.elapsed(),
            screenshots: vec![],
            metadata,
            started_at,
        })
    }
}
