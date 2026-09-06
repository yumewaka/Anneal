//! 操作レコーダー
//!
//! ターゲットアプリケーションを起動し、ユーザーの操作（キー入力、マウス操作）を
//! グローバルフックで監視してテスト定義ファイル(YAML)に変換する。
//!
//! プラットフォーム対応:
//! - Windows: SetWindowsHookEx (rdev 経由)
//! - Linux: X11 (rdev 経由)
//! - macOS: Quartz Event Tap (rdev 経由)

pub mod recorder;
pub mod translator;

pub use recorder::{record, RecorderOptions};
