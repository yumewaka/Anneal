use crate::config::RetryConfig;
use crate::types::{TestOutcome, TestResult};
use std::future::Future;
use std::time::Duration;

/// リトライのコアロジック。結果を受け取り、リトライ判定を返す。
fn should_retry(result: &TestResult, attempt: u32, config: &RetryConfig) -> bool {
    match result.outcome {
        TestOutcome::Passed | TestOutcome::Skipped => {
            if attempt > 1 {
                tracing::info!(
                    "Test '{}' passed on attempt {}/{}",
                    result.test_case.name,
                    attempt,
                    config.attempts()
                );
            }
            false
        }
        TestOutcome::Failed | TestOutcome::Error => {
            tracing::warn!(
                "Test '{}' failed on attempt {}/{}: {}",
                result.test_case.name,
                attempt,
                config.attempts(),
                result.message.as_deref().unwrap_or("(no message)")
            );
            attempt < config.attempts()
        }
    }
}

fn next_delay(current: Duration, config: &RetryConfig) -> Duration {
    Duration::from_secs_f64(current.as_secs_f64() * config.backoff_multiplier)
}

/// リトライ付きでテスト関数を実行（非同期版）
pub async fn with_retry<F, Fut>(config: &RetryConfig, test_fn: F) -> crate::Result<TestResult>
where
    F: Fn() -> Fut,
    Fut: Future<Output = crate::Result<TestResult>>,
{
    let mut delay = Duration::from_millis(config.delay_ms);
    let mut attempt = 1;

    loop {
        let result = test_fn().await?;

        // 成功したか、試行回数の上限に達したら終える
        if !should_retry(&result, attempt, config) {
            return Ok(result);
        }

        tracing::info!("Retrying in {:?}...", delay);
        tokio::time::sleep(delay).await;
        delay = next_delay(delay, config);
        attempt += 1;
    }
}

/// リトライ付きで同期テスト関数を実行
pub async fn with_retry_sync<F>(config: &RetryConfig, test_fn: F) -> crate::Result<TestResult>
where
    F: Fn() -> crate::Result<TestResult>,
{
    let mut delay = Duration::from_millis(config.delay_ms);
    let mut attempt = 1;

    loop {
        let result = test_fn()?;

        // 成功したか、試行回数の上限に達したら終える
        if !should_retry(&result, attempt, config) {
            return Ok(result);
        }

        tracing::info!("Retrying in {:?}...", delay);
        tokio::time::sleep(delay).await;
        delay = next_delay(delay, config);
        attempt += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TestCase;
    use std::cell::Cell;
    use std::collections::HashMap;

    fn result(outcome: TestOutcome) -> TestResult {
        TestResult {
            test_case: TestCase {
                name: "t".to_string(),
                description: None,
                category: "test".to_string(),
                tags: Vec::new(),
            },
            outcome,
            message: None,
            duration: Duration::ZERO,
            screenshots: Vec::new(),
            metadata: HashMap::new(),
            started_at: jiff::Timestamp::now(),
        }
    }

    fn config(max_attempts: u32) -> RetryConfig {
        RetryConfig {
            max_attempts,
            delay_ms: 0,
            backoff_multiplier: 1.0,
        }
    }

    #[tokio::test]
    async fn zero_max_attempts_runs_once_instead_of_panicking() {
        let calls = Cell::new(0);

        let r = with_retry_sync(&config(0), || {
            calls.set(calls.get() + 1);
            Ok(result(TestOutcome::Failed))
        })
        .await
        .unwrap();

        assert_eq!(calls.get(), 1);
        assert_eq!(r.outcome, TestOutcome::Failed);
    }

    #[tokio::test]
    async fn retries_until_test_passes() {
        let calls = Cell::new(0);

        let r = with_retry_sync(&config(5), || {
            calls.set(calls.get() + 1);
            let outcome = if calls.get() < 3 {
                TestOutcome::Failed
            } else {
                TestOutcome::Passed
            };
            Ok(result(outcome))
        })
        .await
        .unwrap();

        assert_eq!(calls.get(), 3);
        assert_eq!(r.outcome, TestOutcome::Passed);
    }

    #[tokio::test]
    async fn stops_after_max_attempts_and_returns_last_result() {
        let calls = Cell::new(0);

        let r = with_retry(&config(3), || {
            calls.set(calls.get() + 1);
            async { Ok(result(TestOutcome::Error)) }
        })
        .await
        .unwrap();

        assert_eq!(calls.get(), 3);
        assert_eq!(r.outcome, TestOutcome::Error);
    }

    #[tokio::test]
    async fn zero_max_attempts_runs_once_in_async_version() {
        let calls = Cell::new(0);

        let r = with_retry(&config(0), || {
            calls.set(calls.get() + 1);
            async { Ok(result(TestOutcome::Passed)) }
        })
        .await
        .unwrap();

        assert_eq!(calls.get(), 1);
        assert_eq!(r.outcome, TestOutcome::Passed);
    }
}
