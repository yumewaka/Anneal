use crate::config::RetryConfig;
use crate::hooks;
use crate::report::TestReporter;
use crate::retry;
use crate::types::{TestContext, TestOutcome, TestResult, TestSuite};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

/// テスト関数の型定義
pub type TestFn = Arc<
    dyn Fn(TestContext) -> Pin<Box<dyn Future<Output = crate::Result<TestResult>> + Send>>
        + Send
        + Sync,
>;

/// テストランナー：テストの登録・実行・レポート生成を管理
pub struct TestRunner {
    context: TestContext,
    tests: Vec<(String, TestFn)>,
    reporters: Vec<Box<dyn TestReporter>>,
    retry_config: RetryConfig,
    parallel: bool,
    max_concurrency: usize,
    before_all: Vec<crate::config::HookAction>,
    after_all: Vec<crate::config::HookAction>,
    before_each: Vec<crate::config::HookAction>,
    after_each: Vec<crate::config::HookAction>,
}

impl TestRunner {
    pub fn new(context: TestContext) -> Self {
        Self {
            context,
            tests: Vec::new(),
            reporters: Vec::new(),
            retry_config: RetryConfig::default(),
            parallel: false,
            max_concurrency: 0,
            before_all: Vec::new(),
            after_all: Vec::new(),
            before_each: Vec::new(),
            after_each: Vec::new(),
        }
    }

    pub fn with_retry(mut self, config: RetryConfig) -> Self {
        self.retry_config = config;
        self
    }

    pub fn with_parallel(mut self, parallel: bool, max_concurrency: usize) -> Self {
        self.parallel = parallel;
        self.max_concurrency = max_concurrency;
        self
    }

    pub fn with_hooks(mut self, test_hooks: &crate::config::TestHooks) -> Self {
        self.before_all = test_hooks.before_all.clone();
        self.after_all = test_hooks.after_all.clone();
        self.before_each = test_hooks.before_each.clone();
        self.after_each = test_hooks.after_each.clone();
        self
    }

    pub fn add_test(&mut self, name: impl Into<String>, test_fn: TestFn) {
        self.tests.push((name.into(), test_fn));
    }

    pub fn add_reporter(&mut self, reporter: Box<dyn TestReporter>) {
        self.reporters.push(reporter);
    }

    /// 登録された全テストを実行
    pub async fn run_all(&mut self) -> crate::Result<TestSuite> {
        let mut suite = TestSuite::new("All Tests");
        let suite_start = Instant::now();

        tracing::info!("Running {} tests...", self.tests.len());

        if !self.before_all.is_empty() {
            tracing::info!("Executing before_all hooks...");
            hooks::execute_hooks(&self.before_all).await?;
        }

        if self.parallel && self.tests.len() > 1 {
            let results = self.run_parallel().await?;
            for result in results {
                suite.add_result(result);
            }
        } else {
            let results = self.run_sequential().await?;
            for result in results {
                suite.add_result(result);
            }
        }

        if !self.after_all.is_empty() {
            tracing::info!("Executing after_all hooks...");
            hooks::execute_hooks(&self.after_all).await?;
        }

        suite.total_duration = suite_start.elapsed();

        tracing::info!(
            "Test run complete: {} passed, {} failed, {} errors, {} skipped (total: {:?})",
            suite.passed_count(),
            suite.failed_count(),
            suite.error_count(),
            suite.skipped_count(),
            suite.total_duration,
        );

        for reporter in &self.reporters {
            if let Err(e) = reporter.generate(&suite, &self.context.output_dir) {
                tracing::error!("Report generation failed: {}", e);
            }
        }

        Ok(suite)
    }

    async fn run_sequential(&self) -> crate::Result<Vec<TestResult>> {
        let mut results = Vec::new();

        for (name, test_fn) in &self.tests {
            if !self.before_each.is_empty() {
                hooks::execute_hooks(&self.before_each).await?;
            }

            tracing::info!("Running test: {}", name);
            let ctx = self.context.clone();
            let test_fn = test_fn.clone();
            let retry_config = self.retry_config.clone();

            let result = retry::with_retry(&retry_config, || {
                let ctx = ctx.clone();
                let test_fn = test_fn.clone();
                async move { test_fn(ctx).await }
            })
            .await?;

            log_result(&result);
            results.push(result);

            if !self.after_each.is_empty() {
                hooks::execute_hooks(&self.after_each).await?;
            }
        }

        Ok(results)
    }

    async fn run_parallel(&self) -> crate::Result<Vec<TestResult>> {
        use tokio::sync::Semaphore;

        let concurrency = if self.max_concurrency > 0 {
            self.max_concurrency
        } else {
            self.tests.len()
        };
        let semaphore = Arc::new(Semaphore::new(concurrency));

        // 不変データを Arc で共有し clone コストを削減
        let ctx = Arc::new(self.context.clone());
        let retry_config = Arc::new(self.retry_config.clone());
        let before_each = Arc::new(self.before_each.clone());
        let after_each = Arc::new(self.after_each.clone());

        // テスト順序を保持するため (index, handle) で管理
        let mut indexed_handles = Vec::new();

        for (idx, (_name, test_fn)) in self.tests.iter().enumerate() {
            let sem = semaphore.clone();
            let ctx = ctx.clone();
            let test_fn = test_fn.clone();
            let retry_config = retry_config.clone();
            let before_each = before_each.clone();
            let after_each = after_each.clone();

            let handle = tokio::spawn(async move {
                let permit = sem
                    .acquire()
                    .await
                    .map_err(|e| crate::AppTestError::Other(anyhow::anyhow!("Semaphore closed: {}", e)))?;

                // before_each フック（失敗時はエラーを伝播）
                if !before_each.is_empty() {
                    hooks::execute_hooks(&before_each).await?;
                }

                let result = retry::with_retry(&retry_config, || {
                    let ctx = (*ctx).clone();
                    let test_fn = test_fn.clone();
                    async move { test_fn(ctx).await }
                })
                .await;

                // after_each フック（失敗時はエラーを伝播）
                if !after_each.is_empty() {
                    hooks::execute_hooks(&after_each).await?;
                }

                drop(permit); // 明示的にリリース
                result
            });

            indexed_handles.push((idx, handle));
        }

        // 結果を元の順序で収集
        let mut indexed_results: Vec<(usize, TestResult)> = Vec::new();
        for (idx, handle) in indexed_handles {
            match handle.await {
                Ok(Ok(result)) => {
                    log_result(&result);
                    indexed_results.push((idx, result));
                }
                Ok(Err(e)) => {
                    tracing::error!("Test error: {}", e);
                }
                Err(e) => {
                    tracing::error!("Task join error: {}", e);
                }
            }
        }

        indexed_results.sort_by_key(|(idx, _)| *idx);
        Ok(indexed_results.into_iter().map(|(_, r)| r).collect())
    }
}

fn log_result(result: &TestResult) {
    let outcome_str = match &result.outcome {
        TestOutcome::Passed => "PASSED",
        TestOutcome::Failed => "FAILED",
        TestOutcome::Skipped => "SKIPPED",
        TestOutcome::Error => "ERROR",
    };
    tracing::info!(
        "  {} - {} ({:?})",
        outcome_str,
        result.test_case.name,
        result.duration
    );
}
