//! StaticAnalyzer と組み込みルールを、一時ディレクトリに置いたソースに対して実行して確かめる

use anneal_core::types::{TestContext, TestOutcome};
use anneal_static::rules::{NoUnwrapRule, TodoCommentRule, UnsafeUsageRule};
use anneal_static::{AnalysisRule, Finding, Severity, StaticAnalyzer};
use std::path::{Path, PathBuf};

fn write_source(dir: &Path, name: &str, source: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, source).unwrap();
    path
}

/// 検出結果を (ルール名, 行) の組にする
fn rule_lines(findings: &[Finding]) -> Vec<(&str, Option<usize>)> {
    findings
        .iter()
        .map(|f| (f.rule_name.as_str(), f.line))
        .collect()
}

#[test]
fn builtin_rules_report_findings_with_line_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_source(
        dir.path(),
        "lib.rs",
        "fn a(x: Option<u8>) -> u8 {\n\
         \x20   x.unwrap()\n\
         }\n\
         // TODO: 後で直す\n\
         fn b(x: Option<u8>) -> u8 {\n\
         \x20   unsafe { std::hint::unreachable_unchecked() }\n\
         }\n\
         fn c(x: Option<u8>) -> u8 {\n\
         \x20   x.unwrap_or(0) // FIXME\n\
         }\n",
    );
    let mut analyzer = StaticAnalyzer::new();
    analyzer.add_rule(Box::new(NoUnwrapRule));
    analyzer.add_rule(Box::new(UnsafeUsageRule));
    analyzer.add_rule(Box::new(TodoCommentRule));

    let findings = analyzer.analyze_file(&path).unwrap();

    // unwrap_or は unwrap として検出しない
    assert_eq!(
        rule_lines(&findings),
        [
            ("no-unwrap", Some(2)),
            ("unsafe-usage", Some(6)),
            ("todo-comments", Some(4)),
            ("todo-comments", Some(9)),
        ]
    );
}

#[test]
fn invalid_rust_source_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_source(dir.path(), "broken.rs", "fn broken( {");
    let mut analyzer = StaticAnalyzer::new();
    analyzer.add_rule(Box::new(NoUnwrapRule));

    assert!(analyzer.analyze_file(&path).is_err());
}

#[test]
fn add_target_collects_only_rust_files_matching_pattern() {
    let dir = tempfile::tempdir().unwrap();
    write_source(dir.path(), "a.rs", "fn a() { None::<u8>.unwrap(); }");
    write_source(dir.path(), "b.rs", "fn b() {}");
    write_source(dir.path(), "notes.txt", "x.unwrap()");
    let pattern = dir.path().join("*").display().to_string();
    let mut analyzer = StaticAnalyzer::new();
    analyzer.add_rule(Box::new(NoUnwrapRule));

    analyzer.add_target(&pattern).unwrap();
    let result = analyzer.run_as_test(&TestContext::default()).unwrap();

    assert_eq!(result.metadata["files_analyzed"], 2);
    assert_eq!(result.metadata["total_findings"], 1);
}

#[test]
fn warnings_only_pass_with_summary_message() {
    let dir = tempfile::tempdir().unwrap();
    write_source(dir.path(), "a.rs", "fn a() { None::<u8>.unwrap(); }");
    let mut analyzer = StaticAnalyzer::new();
    analyzer.add_rule(Box::new(NoUnwrapRule));
    analyzer
        .add_target(&dir.path().join("*.rs").display().to_string())
        .unwrap();

    let result = analyzer.run_as_test(&TestContext::default()).unwrap();

    assert_eq!(result.outcome, TestOutcome::Passed);
    assert_eq!(
        result.message.as_deref(),
        Some("1 findings (0 errors, 1 warnings)")
    );
}

/// すべての関数を重要度 Error で報告するルール（Error による失敗の確認用）
struct ErrorOnEveryFn;

impl AnalysisRule for ErrorOnEveryFn {
    fn name(&self) -> &str {
        "error-on-every-fn"
    }

    fn description(&self) -> &str {
        "test rule"
    }

    fn check(&self, file: &syn::File, path: &Path) -> Vec<Finding> {
        file.items
            .iter()
            .filter(|item| matches!(item, syn::Item::Fn(_)))
            .map(|_| Finding {
                rule_name: self.name().to_string(),
                severity: Severity::Error,
                message: "fn found".to_string(),
                file: path.display().to_string(),
                line: None,
            })
            .collect()
    }
}

#[test]
fn error_finding_fails_the_test() {
    let dir = tempfile::tempdir().unwrap();
    write_source(dir.path(), "a.rs", "fn a() {}");
    let mut analyzer = StaticAnalyzer::new();
    analyzer.add_rule(Box::new(ErrorOnEveryFn));
    analyzer
        .add_target(&dir.path().join("*.rs").display().to_string())
        .unwrap();

    let result = analyzer.run_as_test(&TestContext::default()).unwrap();

    assert_eq!(result.outcome, TestOutcome::Failed);
    assert_eq!(result.metadata["errors"], 1);
}
