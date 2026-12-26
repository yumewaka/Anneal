//! rdev のイベントを Anneal の NativeAction に翻訳する
//!
//! ヒューリスティクス:
//! - 連続する印字可能文字（500ms以内）→ TypeText に集約
//! - 修飾キー(Ctrl/Alt/Meta)と非修飾キーの組み合わせ → Hotkey
//! - 単一の特殊キー（Enter, Tab, Esc等） → KeyPress
//! - 短時間のマウスダウン+アップ → Click
//! - 長いポーズ → Wait に変換
//! - F12 → ScreenshotWindow をマーカーとして挿入
//! - Ctrl+Alt+Q → 録画停止

use anneal_core::config::NativeAction;
use rdev::{Event, EventType, Key};
use std::time::{Duration, Instant};

/// 録画停止のホットキー
pub const STOP_KEYS: &[Key] = &[Key::ControlLeft, Key::Alt, Key::KeyQ];

/// スクリーンショット挿入用ホットキー (F12)
pub const SCREENSHOT_KEY: Key = Key::F12;

/// 連続文字入力を type_text にまとめる時間しきい値（ミリ秒）
const TEXT_GROUP_THRESHOLD_MS: u128 = 500;

/// 操作なしの時間がこれを超えたら wait に変換（ミリ秒）
const WAIT_THRESHOLD_MS: u128 = 800;

/// 翻訳器の状態
pub struct Translator {
    /// 現在押下中の修飾キー
    modifiers: Modifiers,
    /// 蓄積中のテキスト入力（type_text に集約される）
    pending_text: String,
    /// pending_text の最後の更新時刻
    last_text_at: Option<Instant>,
    /// 直近のイベント時刻
    last_event_at: Option<Instant>,
    /// 録画開始時刻
    recording_started_at: Instant,
    /// 出力されたアクション
    pub actions: Vec<NativeAction>,
    /// スクリーンショット連番
    screenshot_count: u32,
    /// 録画停止フラグ
    pub stopped: bool,
    /// 最後のマウス位置
    last_mouse_pos: Option<(i32, i32)>,
}

#[derive(Default, Clone, Copy)]
struct Modifiers {
    ctrl: bool,
    shift: bool,
    alt: bool,
    meta: bool,
}

impl Modifiers {
    fn any_non_shift(&self) -> bool {
        self.ctrl || self.alt || self.meta
    }

    fn to_string_parts(self) -> Vec<&'static str> {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("ctrl");
        }
        if self.alt {
            parts.push("alt");
        }
        if self.shift {
            parts.push("shift");
        }
        if self.meta {
            parts.push("meta");
        }
        parts
    }
}

impl Translator {
    pub fn new() -> Self {
        Self {
            modifiers: Modifiers::default(),
            pending_text: String::new(),
            last_text_at: None,
            last_event_at: None,
            recording_started_at: Instant::now(),
            actions: Vec::new(),
            screenshot_count: 0,
            stopped: false,
            last_mouse_pos: None,
        }
    }

    /// rdev イベントを処理
    pub fn process(&mut self, event: Event) {
        let now = Instant::now();

        // 経過時間チェック → 必要なら wait を挿入
        if let Some(prev) = self.last_event_at {
            let elapsed_ms = now.duration_since(prev).as_millis();
            if elapsed_ms > WAIT_THRESHOLD_MS {
                // pending_text を確定してから wait
                self.flush_pending_text();
                let secs = (elapsed_ms / 1000) as u64;
                let ms = (elapsed_ms % 1000) as u64;
                if secs > 0 {
                    self.actions.push(NativeAction::Wait { secs });
                } else if ms >= 200 {
                    self.actions.push(NativeAction::WaitMs { ms });
                }
            }
        }
        self.last_event_at = Some(now);

        // 古いテキスト入力のフラッシュ
        if let Some(last_text) = self.last_text_at {
            if now.duration_since(last_text).as_millis() > TEXT_GROUP_THRESHOLD_MS
                && !self.pending_text.is_empty()
            {
                self.flush_pending_text();
            }
        }

        match event.event_type {
            EventType::KeyPress(key) => self.on_key_press(key, event.name),
            EventType::KeyRelease(key) => self.on_key_release(key),
            EventType::ButtonPress(button) => self.on_button_press(button),
            EventType::ButtonRelease(_button) => { /* 現状は press 時に Click として処理 */
            }
            EventType::MouseMove { x, y } => {
                // 位置は追跡するがアクションとしては記録しない（次のクリックで使用）
                self.last_mouse_pos = Some((x as i32, y as i32));
            }
            EventType::Wheel {
                delta_x: _,
                delta_y,
            } => {
                self.flush_pending_text();
                if delta_y != 0 {
                    let delta = if delta_y > 0 { 3 } else { -3 };
                    self.actions.push(NativeAction::Scroll { delta });
                }
            }
        }
    }

    fn on_key_press(&mut self, key: Key, name: Option<String>) {
        // 修飾キーの状態更新
        match key {
            Key::ControlLeft | Key::ControlRight => {
                self.modifiers.ctrl = true;
                return;
            }
            Key::ShiftLeft | Key::ShiftRight => {
                self.modifiers.shift = true;
                return;
            }
            Key::Alt | Key::AltGr => {
                self.modifiers.alt = true;
                return;
            }
            Key::MetaLeft | Key::MetaRight => {
                self.modifiers.meta = true;
                return;
            }
            _ => {}
        }

        // 録画停止ホットキー (Ctrl+Alt+Q)
        if self.modifiers.ctrl && self.modifiers.alt && key == Key::KeyQ {
            self.flush_pending_text();
            self.stopped = true;
            tracing::info!("録画停止ホットキー検出 (Ctrl+Alt+Q)");
            return;
        }

        // スクリーンショットマーカー (F12)
        if key == SCREENSHOT_KEY {
            self.flush_pending_text();
            self.screenshot_count += 1;
            self.actions.push(NativeAction::ScreenshotWindow {
                label: format!("step_{}", self.screenshot_count),
            });
            tracing::info!("スクリーンショット追加: step_{}", self.screenshot_count);
            return;
        }

        // 修飾キー(Ctrl/Alt/Meta)が押されている → Hotkey として記録
        if self.modifiers.any_non_shift() {
            self.flush_pending_text();
            if let Some(key_name) = key_to_name(key) {
                let mut parts: Vec<String> = self
                    .modifiers
                    .to_string_parts()
                    .into_iter()
                    .map(|s| s.to_string())
                    .collect();
                parts.push(key_name);
                self.actions.push(NativeAction::Hotkey {
                    keys: parts.join("+"),
                });
            }
            return;
        }

        // 印字可能文字 → pending_text に蓄積
        if let Some(text) = name {
            // rdev の event.name はキーボードレイアウト解釈済みの文字
            // 例: Shift+a → "A", q → "q"
            if !text.is_empty() && text.chars().all(|c| !c.is_control()) {
                self.pending_text.push_str(&text);
                self.last_text_at = Some(Instant::now());
                return;
            }
        }

        // 印字不可能なキー → KeyPress として記録
        if let Some(key_name) = key_to_name(key) {
            self.flush_pending_text();
            self.actions.push(NativeAction::KeyPress { key: key_name });
        }
    }

    fn on_key_release(&mut self, key: Key) {
        match key {
            Key::ControlLeft | Key::ControlRight => self.modifiers.ctrl = false,
            Key::ShiftLeft | Key::ShiftRight => self.modifiers.shift = false,
            Key::Alt | Key::AltGr => self.modifiers.alt = false,
            Key::MetaLeft | Key::MetaRight => self.modifiers.meta = false,
            _ => {}
        }
    }

    fn on_button_press(&mut self, button: rdev::Button) {
        self.flush_pending_text();
        // 現在のマウス位置は別途取得が必要。rdev の MouseMove で追跡する仕組みを使う場合は
        // 別の状態管理が必要。ここでは座標 0,0 を仮置きし、後で last_mouse_pos を使う。
        let (x, y) = self.last_mouse_pos.unwrap_or((0, 0));
        let action = match button {
            rdev::Button::Left => NativeAction::Click {
                x,
                y,
                button: "left".to_string(),
            },
            rdev::Button::Right => NativeAction::RightClick { x, y },
            rdev::Button::Middle => NativeAction::Click {
                x,
                y,
                button: "middle".to_string(),
            },
            _ => return,
        };
        self.actions.push(action);
    }

    /// 現在保留中のテキストを TypeText アクションとして確定
    fn flush_pending_text(&mut self) {
        if !self.pending_text.is_empty() {
            self.actions.push(NativeAction::TypeText {
                text: std::mem::take(&mut self.pending_text),
            });
        }
        self.last_text_at = None;
    }

    /// 録画終了時の最終フラッシュ
    pub fn finalize(&mut self) {
        self.flush_pending_text();
    }

    /// 経過時間（録画開始から）
    pub fn elapsed(&self) -> Duration {
        self.recording_started_at.elapsed()
    }
}

impl Default for Translator {
    fn default() -> Self {
        Self::new()
    }
}

/// rdev::Key を Anneal のキー名文字列に変換
fn key_to_name(key: Key) -> Option<String> {
    let name = match key {
        // 文字キー
        Key::KeyA => "a",
        Key::KeyB => "b",
        Key::KeyC => "c",
        Key::KeyD => "d",
        Key::KeyE => "e",
        Key::KeyF => "f",
        Key::KeyG => "g",
        Key::KeyH => "h",
        Key::KeyI => "i",
        Key::KeyJ => "j",
        Key::KeyK => "k",
        Key::KeyL => "l",
        Key::KeyM => "m",
        Key::KeyN => "n",
        Key::KeyO => "o",
        Key::KeyP => "p",
        Key::KeyQ => "q",
        Key::KeyR => "r",
        Key::KeyS => "s",
        Key::KeyT => "t",
        Key::KeyU => "u",
        Key::KeyV => "v",
        Key::KeyW => "w",
        Key::KeyX => "x",
        Key::KeyY => "y",
        Key::KeyZ => "z",
        // 数字キー
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        // 特殊キー
        Key::Return => "enter",
        Key::Tab => "tab",
        Key::Escape => "escape",
        Key::Backspace => "backspace",
        Key::Delete => "delete",
        Key::Space => "space",
        Key::UpArrow => "up",
        Key::DownArrow => "down",
        Key::LeftArrow => "left",
        Key::RightArrow => "right",
        Key::Home => "home",
        Key::End => "end",
        Key::PageUp => "pageup",
        Key::PageDown => "pagedown",
        // ファンクションキー
        Key::F1 => "f1",
        Key::F2 => "f2",
        Key::F3 => "f3",
        Key::F4 => "f4",
        Key::F5 => "f5",
        Key::F6 => "f6",
        Key::F7 => "f7",
        Key::F8 => "f8",
        Key::F9 => "f9",
        Key::F10 => "f10",
        Key::F11 => "f11",
        Key::F12 => "f12",
        // 記号キー
        Key::Minus => "-",
        Key::Equal => "=",
        Key::LeftBracket => "[",
        Key::RightBracket => "]",
        Key::SemiColon => ";",
        Key::Quote => "'",
        Key::Comma => ",",
        Key::Dot => ".",
        Key::Slash => "/",
        Key::BackQuote => "`",
        Key::BackSlash => "\\",
        _ => return None,
    };
    Some(name.to_string())
}
