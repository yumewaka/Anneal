use crate::types::{TestOutcome, TestSuite};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ReportFormat {
    Json,
    Html,
    JunitXml,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestReport {
    pub suite: TestSuite,
    pub summary: ReportSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportSummary {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub errors: usize,
    pub success_rate: f64,
}

impl TestReport {
    pub fn from_suite(suite: TestSuite) -> Self {
        let total = suite.total_count();
        let passed = suite.passed_count();
        let summary = ReportSummary {
            total,
            passed,
            failed: suite.failed_count(),
            skipped: suite.skipped_count(),
            errors: suite.error_count(),
            success_rate: if total > 0 {
                passed as f64 / total as f64 * 100.0
            } else {
                0.0
            },
        };
        Self { suite, summary }
    }
}

/// レポーターのトレイト
pub trait TestReporter: Send + Sync {
    /// レポーター名（一意であること）
    fn name(&self) -> &str;
    fn generate(&self, suite: &TestSuite, output_dir: &Path) -> crate::Result<()>;
}

// ===== JSON =====

pub struct JsonReporter;

impl TestReporter for JsonReporter {
    fn name(&self) -> &str {
        "json"
    }
    fn generate(&self, suite: &TestSuite, output_dir: &Path) -> crate::Result<()> {
        std::fs::create_dir_all(output_dir)?;
        let report = TestReport::from_suite(suite.clone());
        let path = output_dir.join("report.json");
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| crate::AppTestError::Parse(e.to_string()))?;
        std::fs::write(&path, json)?;
        tracing::info!("JSON report saved: {}", path.display());
        Ok(())
    }
}

// ===== HTML =====

pub struct HtmlReporter;

impl TestReporter for HtmlReporter {
    fn name(&self) -> &str {
        "html"
    }
    fn generate(&self, suite: &TestSuite, output_dir: &Path) -> crate::Result<()> {
        std::fs::create_dir_all(output_dir)?;
        let report = TestReport::from_suite(suite.clone());
        let path = output_dir.join("report.html");
        let html = generate_html_report(&report);
        std::fs::write(&path, html)?;
        tracing::info!("HTML report saved: {}", path.display());
        Ok(())
    }
}

// ===== JUnit XML =====

pub struct JunitXmlReporter;

impl TestReporter for JunitXmlReporter {
    fn name(&self) -> &str {
        "junit-xml"
    }
    fn generate(&self, suite: &TestSuite, output_dir: &Path) -> crate::Result<()> {
        std::fs::create_dir_all(output_dir)?;
        let path = output_dir.join("report.xml");
        let xml = generate_junit_xml(suite);
        std::fs::write(&path, xml)?;
        tracing::info!("JUnit XML report saved: {}", path.display());
        Ok(())
    }
}

fn generate_junit_xml(suite: &TestSuite) -> String {
    let failures = suite.failed_count();
    let errors = suite.error_count();
    let skipped = suite.skipped_count();
    let tests = suite.total_count();
    let time = suite.total_duration.as_secs_f64();

    let mut test_cases = String::new();
    for result in &suite.results {
        let tc_time = result.duration.as_secs_f64();
        let classname = xml_escape(&result.test_case.category);
        let name = xml_escape(&result.test_case.name);

        test_cases.push_str(&format!(
            "    <testcase classname=\"{classname}\" name=\"{name}\" time=\"{tc_time:.3}\">\n"
        ));

        match result.outcome {
            TestOutcome::Failed => {
                let msg = xml_escape(result.message.as_deref().unwrap_or("Test failed"));
                test_cases.push_str(&format!(
                    "      <failure message=\"{msg}\">{msg}</failure>\n"
                ));
            }
            TestOutcome::Error => {
                let msg = xml_escape(result.message.as_deref().unwrap_or("Test error"));
                test_cases.push_str(&format!(
                    "      <error message=\"{msg}\">{msg}</error>\n"
                ));
            }
            TestOutcome::Skipped => {
                test_cases.push_str("      <skipped/>\n");
            }
            TestOutcome::Passed => {}
        }

        test_cases.push_str("    </testcase>\n");
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuites>
  <testsuite name="{name}" tests="{tests}" failures="{failures}" errors="{errors}" skipped="{skipped}" time="{time:.3}">
{test_cases}  </testsuite>
</testsuites>
"#,
        name = xml_escape(&suite.name),
    )
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

// ===== カスタムレポータープラグイン =====

/// 外部コマンドを実行してレポートを生成するプラグインレポーター
pub struct PluginReporter {
    pub plugin_name: String,
    pub command: String,
}

impl TestReporter for PluginReporter {
    fn name(&self) -> &str {
        &self.plugin_name
    }

    fn generate(&self, suite: &TestSuite, output_dir: &Path) -> crate::Result<()> {
        std::fs::create_dir_all(output_dir)?;

        // レポートデータをJSONとして一時ファイルに書き出し
        let report = TestReport::from_suite(suite.clone());
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| crate::AppTestError::Parse(e.to_string()))?;
        let temp_path = output_dir.join(format!(".{}_input.json", self.plugin_name));
        std::fs::write(&temp_path, &json)?;

        // コマンド実行
        let output = std::process::Command::new(if cfg!(windows) { "cmd" } else { "sh" })
            .args(if cfg!(windows) {
                vec!["/C", &self.command]
            } else {
                vec!["-c", &self.command]
            })
            .env("APPTEST_REPORT_JSON", &temp_path)
            .env("APPTEST_OUTPUT_DIR", output_dir)
            .output()?;

        // 一時ファイル削除
        let _ = std::fs::remove_file(&temp_path);

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            tracing::warn!("Plugin reporter '{}' failed: {}", self.plugin_name, stderr);
        } else {
            tracing::info!("Plugin reporter '{}' completed", self.plugin_name);
        }

        Ok(())
    }
}

fn generate_html_report(report: &TestReport) -> String {
    let mut rows = String::new();
    for result in &report.suite.results {
        let status_class = match result.outcome {
            TestOutcome::Passed => "passed",
            TestOutcome::Failed => "failed",
            TestOutcome::Skipped => "skipped",
            TestOutcome::Error => "error",
        };
        let message = result.message.as_deref().unwrap_or("-");
        rows.push_str(&format!(
            r#"<tr class="{status_class}">
  <td>{name}</td>
  <td>{category}</td>
  <td class="status">{outcome:?}</td>
  <td>{duration:.2?}</td>
  <td>{message}</td>
</tr>
"#,
            name = result.test_case.name,
            category = result.test_case.category,
            outcome = result.outcome,
            duration = result.duration,
        ));
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="UTF-8">
<title>Test Report - {suite_name}</title>
<style>
  body {{ font-family: sans-serif; margin: 2rem; background: #f5f5f5; }}
  h1 {{ color: #333; }}
  .summary {{ display: flex; gap: 1rem; margin: 1rem 0; }}
  .summary .card {{ padding: 1rem; border-radius: 8px; color: #fff; min-width: 120px; text-align: center; }}
  .summary .total {{ background: #607d8b; }}
  .summary .pass {{ background: #4caf50; }}
  .summary .fail {{ background: #f44336; }}
  .summary .skip {{ background: #ff9800; }}
  table {{ border-collapse: collapse; width: 100%; background: #fff; box-shadow: 0 1px 3px rgba(0,0,0,0.1); }}
  th, td {{ padding: 0.75rem 1rem; text-align: left; border-bottom: 1px solid #eee; }}
  th {{ background: #333; color: #fff; }}
  tr.passed .status {{ color: #4caf50; font-weight: bold; }}
  tr.failed .status {{ color: #f44336; font-weight: bold; }}
  tr.skipped .status {{ color: #ff9800; font-weight: bold; }}
  tr.error .status {{ color: #9c27b0; font-weight: bold; }}
</style>
</head>
<body>
<h1>Test Report: {suite_name}</h1>
<div class="summary">
  <div class="card total"><div>Total</div><div style="font-size:2rem">{total}</div></div>
  <div class="card pass"><div>Passed</div><div style="font-size:2rem">{passed}</div></div>
  <div class="card fail"><div>Failed</div><div style="font-size:2rem">{failed}</div></div>
  <div class="card skip"><div>Skipped</div><div style="font-size:2rem">{skipped}</div></div>
</div>
<p>Success Rate: {rate:.1}% | Duration: {duration:.2?}</p>
<table>
<thead><tr><th>Test Name</th><th>Category</th><th>Status</th><th>Duration</th><th>Message</th></tr></thead>
<tbody>
{rows}
</tbody>
</table>
</body>
</html>"#,
        suite_name = report.suite.name,
        total = report.summary.total,
        passed = report.summary.passed,
        failed = report.summary.failed,
        skipped = report.summary.skipped,
        rate = report.summary.success_rate,
        duration = report.suite.total_duration,
    )
}
