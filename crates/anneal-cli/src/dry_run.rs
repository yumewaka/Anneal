//! dry-run: テスト定義の内容を表示する

use anneal_core::config::TestDefinition;

pub(crate) fn print_dry_run(def: &TestDefinition) {
    println!("=== Dry Run: {} ===", def.name);
    if let Some(ref desc) = def.description {
        println!("Description: {}", desc);
    }
    println!();

    println!("Tests to run:");
    println!("  Web E2E:         {}", def.web_tests.len());
    println!("  Native E2E:      {}", def.native_tests.len());
    println!("  API:             {}", def.api_tests.len());
    println!(
        "  Static analysis: {}",
        if def.static_analysis.is_some() {
            "yes"
        } else {
            "no"
        }
    );
    println!();

    println!("Settings:");
    println!("  Output dir:      {}", def.settings.output_dir.display());
    println!("  Screenshots:     {}", def.settings.capture_screenshots);
    println!("  Parallel:        {}", def.settings.parallel);
    println!(
        "  Retry:           {} attempts",
        def.settings.retry.max_attempts
    );
    println!("  Timeout:         {}s", def.settings.default_timeout_secs);
    if let Some(ref bl) = def.settings.baseline {
        println!(
            "  Baseline:        {} (threshold: {:.1}%)",
            bl.baseline_dir.display(),
            bl.threshold * 100.0
        );
    }
    if !def.settings.plugin_reporters.is_empty() {
        println!(
            "  Plugin reporters: {}",
            def.settings
                .plugin_reporters
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if !def.profiles.is_empty() {
        println!(
            "  Profiles:        {}",
            def.profiles.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    println!();

    let warnings = def.validate();
    if warnings.is_empty() {
        println!("Validation: OK (no warnings)");
    } else {
        println!("Validation warnings:");
        for w in &warnings {
            println!("  - {}", w);
        }
    }

    println!();
    println!("Test list:");
    for t in &def.web_tests {
        println!("  [web]    {} -> {}", t.name, t.url);
    }
    for t in &def.native_tests {
        println!("  [native] {} -> {}", t.name, t.executable.display());
    }
    for t in &def.api_tests {
        let dp_info = if t.data_provider.is_some() {
            " (parameterized)"
        } else {
            ""
        };
        println!(
            "  [api]    {} {} {}{}",
            t.name, t.request.method, t.request.path, dp_info
        );
    }
    if let Some(ref sa) = def.static_analysis {
        println!(
            "  [static] patterns: {:?}, rules: {:?}",
            sa.patterns, sa.rules
        );
    }
}
