use crate::input;
use anneal_core::config::{NativeAction, NativeTestDef};
use anneal_core::types::{TestCase, TestContext, TestOutcome, TestResult};
use anneal_core::Screenshot;
use image::DynamicImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// ネイティブアプリケーション E2E テストクライアント
pub struct NativeTestClient {
    process: Option<Child>,
    app_name: String,
}

impl NativeTestClient {
    pub fn launch(executable: &Path, args: &[&str]) -> anneal_core::Result<Self> {
        // 相対パスを絶対パスに正規化（Windows / Unix 両対応）
        let resolved = if executable.is_relative() {
            let abs = std::env::current_dir().unwrap_or_default().join(executable);
            if abs.exists() {
                abs
            } else {
                // カレントディレクトリ結合でも見つからない場合は元のパスを試行
                executable.to_path_buf()
            }
        } else {
            executable.to_path_buf()
        };

        // Windows: パスに / が混在している場合に正規化
        let resolved = PathBuf::from(
            resolved
                .to_string_lossy()
                .replace('/', std::path::MAIN_SEPARATOR_STR),
        );

        if !resolved.exists() {
            return Err(anneal_core::AppTestError::ProcessLaunch(format!(
                "Executable not found: {} (resolved: {})",
                executable.display(),
                resolved.display()
            )));
        }

        let app_name = resolved
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();

        tracing::debug!(
            "Launching: {} (resolved from {})",
            resolved.display(),
            executable.display()
        );

        let child = Command::new(&resolved).args(args).spawn().map_err(|e| {
            anneal_core::AppTestError::ProcessLaunch(format!(
                "Failed to launch {}: {}",
                resolved.display(),
                e
            ))
        })?;

        tracing::info!("Launched application: {} (PID: {})", app_name, child.id());

        Ok(Self {
            process: Some(child),
            app_name,
        })
    }

    pub fn capture_screen(&self, label: &str) -> anneal_core::Result<Screenshot> {
        let monitors = xcap::Monitor::all()
            .map_err(|e| anneal_core::AppTestError::Screenshot(e.to_string()))?;

        let monitor = monitors
            .into_iter()
            .next()
            .ok_or_else(|| anneal_core::AppTestError::Screenshot("No monitor found".into()))?;

        let capture = monitor
            .capture_image()
            .map_err(|e| anneal_core::AppTestError::Screenshot(e.to_string()))?;

        Ok(Screenshot::new(DynamicImage::ImageRgba8(capture), label))
    }

    pub fn capture_window(&self, label: &str) -> anneal_core::Result<Screenshot> {
        let windows = xcap::Window::all()
            .map_err(|e| anneal_core::AppTestError::Screenshot(e.to_string()))?;

        let app_name = self.app_name.to_lowercase();
        // タイトルやアプリ名が取れないウィンドウ（権限不足など）は対象外として扱う
        let window = windows
            .into_iter()
            .find(|w| {
                let matches = |name: xcap::XCapResult<String>| {
                    name.is_ok_and(|n| n.to_lowercase().contains(&app_name))
                };
                matches(w.title()) || matches(w.app_name())
            })
            .ok_or_else(|| {
                anneal_core::AppTestError::Screenshot(format!(
                    "Window not found for app: {}",
                    self.app_name
                ))
            })?;

        let capture = window
            .capture_image()
            .map_err(|e| anneal_core::AppTestError::Screenshot(e.to_string()))?;

        Ok(Screenshot::new(DynamicImage::ImageRgba8(capture), label))
    }

    /// テスト定義からネイティブアプリE2Eテストを実行
    pub async fn run_test_def(
        &self,
        test_def: &NativeTestDef,
        ctx: &TestContext,
    ) -> anneal_core::Result<TestResult> {
        self.run_test_def_with_baseline(test_def, ctx, None).await
    }

    /// テスト定義からネイティブアプリE2Eテストを実行（ベースライン比較付き）
    pub async fn run_test_def_with_baseline(
        &self,
        test_def: &NativeTestDef,
        ctx: &TestContext,
        baseline: Option<&anneal_core::BaselineManager>,
    ) -> anneal_core::Result<TestResult> {
        let start = Instant::now();
        let started_at = chrono::Utc::now();
        let mut screenshots: Vec<PathBuf> = Vec::new();
        let ss_dir = ctx.output_dir.join("screenshots");

        // 初期スクリーンショット + ベースライン比較
        if ctx.capture_screenshots {
            let label = format!("{}_initial", test_def.name);
            match self.capture_window(&label) {
                Ok(ss) => {
                    if let Some(bm) = baseline {
                        if let Err(e) = anneal_core::screenshot::check_baseline(bm, &ss, &label) {
                            return Ok(make_native_result(
                                test_def,
                                TestOutcome::Failed,
                                Some(e.to_string()),
                                start.elapsed(),
                                screenshots,
                                started_at,
                            ));
                        }
                    }
                    anneal_core::screenshot::save_screenshot(&ss, &ss_dir, &mut screenshots);
                }
                // ベースライン比較の指定があるのに撮れなければ比較できないので、失敗とする
                Err(e) if baseline.is_some() => {
                    let msg = format!("Initial screenshot failed: {}", e);
                    return Ok(make_native_result(
                        test_def,
                        TestOutcome::Failed,
                        Some(msg),
                        start.elapsed(),
                        screenshots,
                        started_at,
                    ));
                }
                Err(e) => tracing::warn!("Failed to take screenshot '{}': {}", label, e),
            }
        }

        // アクションを実行
        if let Err(e) = self
            .execute_actions(
                &test_def.actions,
                &test_def.name,
                ctx,
                &mut screenshots,
                baseline,
            )
            .await
        {
            return Ok(make_native_result(
                test_def,
                TestOutcome::Failed,
                Some(format!("Action failed: {}", e)),
                start.elapsed(),
                screenshots,
                started_at,
            ));
        }

        Ok(make_native_result(
            test_def,
            TestOutcome::Passed,
            None,
            start.elapsed(),
            screenshots,
            started_at,
        ))
    }

    /// 対象ウィンドウにフォーカスを強制設定
    ///
    /// Windows では SetForegroundWindow はバックグラウンドプロセスから呼ぶと
    /// 無視される制約があるため、以下の手順で回避する:
    /// 1. Alt キーを送信してシステムのフォアグラウンドロックを解除
    /// 2. ShowWindow(SW_RESTORE) で最小化されていた場合に復元
    /// 3. SetForegroundWindow でフォーカス移動
    /// 4. BringWindowToTop で最前面化
    async fn ensure_focus(&self) -> anneal_core::Result<()> {
        #[cfg(windows)]
        {
            let script = format!(
                r#"
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WinFocus {{
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint processId);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    public static void ForceForeground(IntPtr hWnd) {{
        uint targetThread = GetWindowThreadProcessId(hWnd, out _);
        uint currentThread = GetCurrentThreadId();
        IntPtr foreWnd = GetForegroundWindow();
        uint foreThread = GetWindowThreadProcessId(foreWnd, out _);
        if (foreThread != currentThread) {{ AttachThreadInput(foreThread, currentThread, true); }}
        keybd_event(0x12, 0, 0, UIntPtr.Zero);
        keybd_event(0x12, 0, 2, UIntPtr.Zero);
        ShowWindow(hWnd, 9);
        SetForegroundWindow(hWnd);
        BringWindowToTop(hWnd);
        if (foreThread != currentThread) {{ AttachThreadInput(foreThread, currentThread, false); }}
    }}
}}
"@
$proc = Get-Process | Where-Object {{ $_.MainWindowTitle -like '*{app}*' }} | Select-Object -First 1
if ($proc -and $proc.MainWindowHandle -ne [IntPtr]::Zero) {{
    [WinFocus]::ForceForeground($proc.MainWindowHandle)
    Write-Output "Focused: $($proc.MainWindowTitle)"
}} else {{
    Write-Output "Window not found for: {app}"
}}
"#,
                app = self.app_name
            );
            let output = tokio::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .output()
                .await?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            if !stdout.trim().is_empty() {
                tracing::info!("[native] Focus: {}", stdout.trim());
            }
        }

        #[cfg(target_os = "linux")]
        {
            let _ = tokio::process::Command::new("xdotool")
                .args([
                    "search",
                    "--name",
                    &self.app_name,
                    "windowactivate",
                    "--sync",
                ])
                .output()
                .await;
        }

        #[cfg(target_os = "macos")]
        {
            let script = format!(r#"tell application "{}" to activate"#, self.app_name);
            let _ = tokio::process::Command::new("osascript")
                .args(["-e", &script])
                .output()
                .await;
        }

        tokio::time::sleep(Duration::from_millis(300)).await;
        Ok(())
    }

    /// アクション一覧を実行
    async fn execute_actions(
        &self,
        actions: &[NativeAction],
        test_name: &str,
        ctx: &TestContext,
        screenshots: &mut Vec<PathBuf>,
        baseline: Option<&anneal_core::BaselineManager>,
    ) -> anneal_core::Result<()> {
        let ss_dir = ctx.output_dir.join("screenshots");

        // キー入力/マウスアクションを含む場合、先にフォーカスを確保
        let needs_focus = actions.iter().any(|a| {
            matches!(
                a,
                NativeAction::KeyPress { .. }
                    | NativeAction::KeyDown { .. }
                    | NativeAction::KeyUp { .. }
                    | NativeAction::TypeText { .. }
                    | NativeAction::Hotkey { .. }
                    | NativeAction::Click { .. }
                    | NativeAction::DoubleClick { .. }
                    | NativeAction::RightClick { .. }
                    | NativeAction::Drag { .. }
            )
        });
        if needs_focus {
            tracing::debug!(
                "  Auto-focusing window '{}' before input actions",
                self.app_name
            );
            self.ensure_focus().await?;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }

        for (i, action) in actions.iter().enumerate() {
            tracing::debug!("  Action [{}/{}]: {:?}", i + 1, actions.len(), action);

            match action {
                NativeAction::Wait { secs } => {
                    tokio::time::sleep(Duration::from_secs(*secs)).await;
                }
                NativeAction::ScreenshotFull { label } => {
                    if ctx.capture_screenshots {
                        let full_label = format!("{}_{}", test_name, label);
                        let ss = self.capture_screen(&full_label)?;
                        if let Some(bm) = baseline {
                            anneal_core::screenshot::check_baseline(bm, &ss, &full_label)?;
                        }
                        anneal_core::screenshot::save_screenshot(&ss, &ss_dir, screenshots);
                    }
                }
                NativeAction::ScreenshotWindow { label } => {
                    if ctx.capture_screenshots {
                        let full_label = format!("{}_{}", test_name, label);
                        let ss = self.capture_window(&full_label)?;
                        if let Some(bm) = baseline {
                            anneal_core::screenshot::check_baseline(bm, &ss, &full_label)?;
                        }
                        anneal_core::screenshot::save_screenshot(&ss, &ss_dir, screenshots);
                    }
                }
                NativeAction::KeyPress { key } => {
                    self.ensure_focus().await?;
                    let vk = resolve_vk(key)?;
                    input::key_click(vk);
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                NativeAction::TypeText { text } => {
                    self.ensure_focus().await?;
                    input::type_text(text);
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
                NativeAction::Hotkey { keys } => {
                    self.ensure_focus().await?;
                    let parts: Vec<&str> = keys.split('+').map(|s| s.trim()).collect();
                    // 修飾キーを押下
                    for part in &parts[..parts.len().saturating_sub(1)] {
                        let vk = resolve_vk(part)?;
                        input::key_down(vk);
                        std::thread::sleep(std::time::Duration::from_millis(30));
                    }
                    // 最後のキーをクリック
                    if let Some(last) = parts.last() {
                        let vk = resolve_vk(last)?;
                        input::key_click(vk);
                    }
                    // 修飾キーをリリース（逆順）
                    for part in parts[..parts.len().saturating_sub(1)].iter().rev() {
                        if let Ok(vk) = resolve_vk(part) {
                            input::key_up(vk);
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
                NativeAction::KeyDown { key } => {
                    let vk = resolve_vk(key)?;
                    input::key_down(vk);
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                NativeAction::KeyUp { key } => {
                    let vk = resolve_vk(key)?;
                    input::key_up(vk);
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                NativeAction::Click { x, y, button } => {
                    input::mouse_move(*x, *y);
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    input::mouse_click(button);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                NativeAction::DoubleClick { x, y } => {
                    input::mouse_move(*x, *y);
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    input::mouse_click("left");
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    input::mouse_click("left");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                NativeAction::RightClick { x, y } => {
                    input::mouse_move(*x, *y);
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    input::mouse_click("right");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                NativeAction::MouseMove { x, y } => {
                    input::mouse_move(*x, *y);
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                NativeAction::Drag {
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                } => {
                    input::mouse_move(*from_x, *from_y);
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    // mouse down
                    input::mouse_click("left"); // TODO: proper drag with press/release
                    input::mouse_move(*to_x, *to_y);
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                NativeAction::Scroll { delta } => {
                    input::mouse_scroll(*delta);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                NativeAction::WaitMs { ms } => {
                    tokio::time::sleep(Duration::from_millis(*ms)).await;
                }
                // --- ウィンドウ操作 (Windows API via PowerShell) ---
                NativeAction::ResizeWindow { width, height } => {
                    window_action(&self.app_name, &format!(
                        "$w = Get-Process | Where-Object {{$_.MainWindowTitle -like '*{}*'}} | Select-Object -First 1; \
                         if ($w) {{ \
                           Add-Type -Name W -Namespace W -Member '[DllImport(\"user32.dll\")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int h2, bool r);'; \
                           $r = New-Object System.Drawing.Rectangle; \
                           [W.W]::MoveWindow($w.MainWindowHandle, 0, 0, {}, {}, $true) \
                         }}",
                        self.app_name, width, height
                    )).await?;
                }
                NativeAction::MoveWindow { x, y } => {
                    window_action(&self.app_name, &format!(
                        "$w = Get-Process | Where-Object {{$_.MainWindowTitle -like '*{}*'}} | Select-Object -First 1; \
                         if ($w) {{ \
                           Add-Type -Name W2 -Namespace W2 -Member '[DllImport(\"user32.dll\")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);'; \
                           [W2.W2]::SetWindowPos($w.MainWindowHandle, [IntPtr]::Zero, {}, {}, 0, 0, 0x0001) \
                         }}",
                        self.app_name, x, y
                    )).await?;
                }
                NativeAction::MaximizeWindow => {
                    window_action(&self.app_name, &format!(
                        "$w = Get-Process | Where-Object {{$_.MainWindowTitle -like '*{}*'}} | Select-Object -First 1; \
                         if ($w) {{ \
                           Add-Type -Name W3 -Namespace W3 -Member '[DllImport(\"user32.dll\")] public static extern bool ShowWindow(IntPtr h, int c);'; \
                           [W3.W3]::ShowWindow($w.MainWindowHandle, 3) \
                         }}",
                        self.app_name
                    )).await?;
                }
                NativeAction::MinimizeWindow => {
                    window_action(&self.app_name, &format!(
                        "$w = Get-Process | Where-Object {{$_.MainWindowTitle -like '*{}*'}} | Select-Object -First 1; \
                         if ($w) {{ \
                           Add-Type -Name W4 -Namespace W4 -Member '[DllImport(\"user32.dll\")] public static extern bool ShowWindow(IntPtr h, int c);'; \
                           [W4.W4]::ShowWindow($w.MainWindowHandle, 6) \
                         }}",
                        self.app_name
                    )).await?;
                }
                NativeAction::RestoreWindow => {
                    window_action(&self.app_name, &format!(
                        "$w = Get-Process | Where-Object {{$_.MainWindowTitle -like '*{}*'}} | Select-Object -First 1; \
                         if ($w) {{ \
                           Add-Type -Name W5 -Namespace W5 -Member '[DllImport(\"user32.dll\")] public static extern bool ShowWindow(IntPtr h, int c);'; \
                           [W5.W5]::ShowWindow($w.MainWindowHandle, 9) \
                         }}",
                        self.app_name
                    )).await?;
                }
                NativeAction::FocusWindow => {
                    self.ensure_focus().await?;
                }
                NativeAction::CloseWindow => {
                    window_action(&self.app_name, &format!(
                        "$w = Get-Process | Where-Object {{$_.MainWindowTitle -like '*{}*'}} | Select-Object -First 1; \
                         if ($w) {{ $w.CloseMainWindow() }}",
                        self.app_name
                    )).await?;
                }
                NativeAction::Shell { command } => {
                    tracing::info!("[native] Shell: {}", command);
                    let output =
                        tokio::process::Command::new(if cfg!(windows) { "cmd" } else { "sh" })
                            .args(if cfg!(windows) {
                                vec!["/C", command.as_str()]
                            } else {
                                vec!["-c", command.as_str()]
                            })
                            .output()
                            .await?;
                    if !output.status.success() {
                        let stderr = String::from_utf8_lossy(&output.stderr);
                        return Err(anneal_core::AppTestError::Other(anyhow::anyhow!(
                            "Shell command failed: {}",
                            stderr
                        )));
                    }
                }
                NativeAction::Log { message } => {
                    tracing::info!("[native] {}", message);
                }
            }
        }
        Ok(())
    }

    /// 旧API互換: カスタムクロージャ付きテスト
    pub fn run_test<F>(
        &self,
        name: &str,
        ctx: &TestContext,
        test_fn: F,
    ) -> anneal_core::Result<TestResult>
    where
        F: FnOnce(&Self) -> anneal_core::Result<()>,
    {
        let start = Instant::now();
        let started_at = chrono::Utc::now();

        let mut screenshots = Vec::new();
        if ctx.capture_screenshots {
            let label = format!("{}_before", name);
            match self.capture_window(&label) {
                Ok(ss) => anneal_core::screenshot::save_screenshot(
                    &ss,
                    &ctx.output_dir.join("screenshots"),
                    &mut screenshots,
                ),
                Err(e) => tracing::warn!("Failed to take screenshot '{}': {}", label, e),
            }
        }

        let outcome = match test_fn(self) {
            Ok(()) => TestOutcome::Passed,
            Err(e) => {
                return Ok(TestResult {
                    test_case: TestCase {
                        name: name.to_string(),
                        description: None,
                        category: "e2e-native".to_string(),
                        tags: vec!["native".to_string()],
                    },
                    outcome: TestOutcome::Failed,
                    message: Some(e.to_string()),
                    duration: start.elapsed(),
                    screenshots,
                    metadata: HashMap::new(),
                    started_at,
                });
            }
        };

        Ok(TestResult {
            test_case: TestCase {
                name: name.to_string(),
                description: None,
                category: "e2e-native".to_string(),
                tags: vec!["native".to_string()],
            },
            outcome,
            message: None,
            duration: start.elapsed(),
            screenshots,
            metadata: HashMap::new(),
            started_at,
        })
    }

    pub fn kill(&mut self) -> anneal_core::Result<()> {
        if let Some(ref mut child) = self.process {
            child.kill()?;
            tracing::info!("Application terminated: {}", self.app_name);
        }
        Ok(())
    }
}

impl Drop for NativeTestClient {
    fn drop(&mut self) {
        let _ = self.kill();
    }
}

/// キー名を Windows VK コードに変換
fn resolve_vk(name: &str) -> anneal_core::Result<u16> {
    input::name_to_vk(name).ok_or_else(|| {
        anneal_core::AppTestError::Config(format!(
            "Unknown key: '{}'. Supported: enter, tab, escape, backspace, delete, space, \
             up, down, left, right, home, end, pageup, pagedown, f1-f12, \
             ctrl, alt, shift, meta/win, or single character (a-z, 0-9)",
            name
        ))
    })
}

async fn window_action(app_name: &str, ps_script: &str) -> anneal_core::Result<()> {
    tracing::debug!("[native] Window action for '{}'", app_name);

    #[cfg(windows)]
    {
        let output = tokio::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", ps_script])
            .output()
            .await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            tracing::warn!("[native] Window action warning: {}", stderr.trim());
        }
    }

    #[cfg(target_os = "linux")]
    {
        // Linux: xdotool で同等の操作（ps_script は無視し app_name から推定）
        let _ = ps_script; // suppress unused warning
        tracing::debug!("[native] Linux window action for '{}' (xdotool)", app_name);
        let _ = tokio::process::Command::new("xdotool")
            .args(["search", "--name", app_name, "windowactivate"])
            .output()
            .await;
    }

    #[cfg(target_os = "macos")]
    {
        let _ = ps_script;
        tracing::debug!(
            "[native] macOS window action for '{}' (osascript)",
            app_name
        );
        let script = format!(r#"tell application "{}" to activate"#, app_name);
        let _ = tokio::process::Command::new("osascript")
            .args(["-e", &script])
            .output()
            .await;
    }

    tokio::time::sleep(Duration::from_millis(200)).await;
    Ok(())
}

fn make_native_result(
    test_def: &NativeTestDef,
    outcome: TestOutcome,
    message: Option<String>,
    duration: std::time::Duration,
    screenshots: Vec<PathBuf>,
    started_at: chrono::DateTime<chrono::Utc>,
) -> TestResult {
    TestResult {
        test_case: TestCase {
            name: test_def.name.clone(),
            description: test_def.description.clone(),
            category: "e2e-native".to_string(),
            tags: test_def.tags.clone(),
        },
        outcome,
        message,
        duration,
        screenshots,
        metadata: HashMap::new(),
        started_at,
    }
}
