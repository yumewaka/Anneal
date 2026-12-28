//! テスト結果の表示

use anneal_core::types::{TestOutcome, TestResult};

pub(crate) fn print_result(result: &TestResult) {
    let icon = match result.outcome {
        TestOutcome::Passed => "[PASS]",
        TestOutcome::Failed => "[FAIL]",
        TestOutcome::Skipped => "[SKIP]",
        TestOutcome::Error => "[ERR ]",
    };
    println!("{} {} ({:?})", icon, result.test_case.name, result.duration);
    if let Some(ref msg) = result.message {
        println!("  -> {}", msg);
    }
    for ss in &result.screenshots {
        println!("  screenshot: {}", ss.display());
    }
}

pub(crate) fn print_suite_summary(results: &[TestResult]) {
    let passed = results
        .iter()
        .filter(|r| r.outcome == TestOutcome::Passed)
        .count();
    let failed = results
        .iter()
        .filter(|r| r.outcome == TestOutcome::Failed)
        .count();
    let errors = results
        .iter()
        .filter(|r| r.outcome == TestOutcome::Error)
        .count();
    let skipped = results
        .iter()
        .filter(|r| r.outcome == TestOutcome::Skipped)
        .count();

    println!();
    println!("========================================");
    println!(
        "Results: {} passed, {} failed, {} errors, {} skipped (total: {})",
        passed,
        failed,
        errors,
        skipped,
        results.len()
    );
    println!("========================================");
}
