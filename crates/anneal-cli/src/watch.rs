//! watch モード: ファイルの変更を監視して再実行する

use crate::cli::DEFAULT_OUTPUT_DIR;
use crate::output::print_suite_summary;
use crate::runner::{generate_reports, run_from_definition};
use anneal_core::config::TestDefinition;
use anyhow::Result;
use std::path::Path;

pub(crate) async fn run_watch_mode(
    file: &Path,
    watch_dir: &Path,
    tags: Option<String>,
    profile: Option<String>,
    output: &Path,
) -> Result<()> {
    use notify::RecursiveMode;
    use notify_debouncer_mini::new_debouncer;

    println!(
        "Watching {} for changes... (Ctrl+C to stop)",
        watch_dir.display()
    );
    println!("Test definition: {}", file.display());
    println!();

    if let Err(e) = run_once(file, &tags, &profile, output).await {
        tracing::error!("Test run failed: {}", e);
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let mut debouncer = new_debouncer(std::time::Duration::from_secs(2), tx)?;
    debouncer
        .watcher()
        .watch(watch_dir, RecursiveMode::Recursive)?;

    loop {
        match rx.recv() {
            Ok(Ok(events)) => {
                let relevant = events.iter().any(|e| {
                    let p = e.path.display().to_string();
                    p.ends_with(".rs")
                        || p.ends_with(".yaml")
                        || p.ends_with(".yml")
                        || p.ends_with(".toml")
                        || p.ends_with(".json")
                });
                if relevant {
                    println!("\n--- File change detected, re-running tests ---\n");
                    if let Err(e) = run_once(file, &tags, &profile, output).await {
                        tracing::error!("Test run failed: {}", e);
                    }
                }
            }
            Ok(Err(e)) => tracing::error!("Watch error: {:?}", e),
            Err(e) => {
                tracing::error!("Channel error: {}", e);
                break;
            }
        }
    }

    Ok(())
}

pub(crate) async fn run_once(
    file: &Path,
    tags: &Option<String>,
    profile: &Option<String>,
    output: &Path,
) -> Result<()> {
    let mut def = TestDefinition::load(file)?;
    if let Some(ref p) = profile {
        def.apply_profile(p)?;
    }
    if let Some(ref t) = tags {
        def.settings.tag_filter = Some(t.clone());
    }
    if output != Path::new(DEFAULT_OUTPUT_DIR) {
        def.settings.output_dir = output.to_path_buf();
    }

    let results = run_from_definition(&def).await?;
    print_suite_summary(&results);
    generate_reports(&def, &results)?;
    Ok(())
}
