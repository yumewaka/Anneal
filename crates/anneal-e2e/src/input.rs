//! OS レベルのキーボード・マウス入力シミュレーション
//!
//! プラットフォームごとに最適な方式を使用:
//! - **Windows**: SendInput API 直接呼び出し（スキャンコード付き）
//! - **Linux**: xdotool コマンド経由（X11）
//! - **macOS**: osascript (AppleScript) 経由

// ===== 共通インターフェース =====

/// キー名を各プラットフォームの内部表現に変換してキークリック
pub fn key_click(vk: u16) {
    platform::key_click(vk);
}

/// キー押下
pub fn key_down(vk: u16) {
    platform::key_down(vk);
}

/// キーリリース
pub fn key_up(vk: u16) {
    platform::key_up(vk);
}

/// マウス移動（絶対座標）
pub fn mouse_move(x: i32, y: i32) {
    platform::mouse_move(x, y);
}

/// マウスクリック（"left", "right", "middle"）
pub fn mouse_click(button: &str) {
    platform::mouse_click(button);
}

/// マウスホイールスクロール（正=上、負=下）
pub fn mouse_scroll(delta: i32) {
    platform::mouse_scroll(delta);
}

/// テキスト入力（キーボードレイアウト非依存）
pub fn type_text(text: &str) {
    platform::type_text(text);
}

/// キー名を内部キーコードに変換
pub fn name_to_vk(name: &str) -> Option<u16> {
    platform::name_to_vk(name)
}

// ===== Windows 実装 =====

#[cfg(windows)]
mod platform {
    use std::mem;

    const INPUT_KEYBOARD: u32 = 1;
    const INPUT_MOUSE: u32 = 0;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const KEYEVENTF_SCANCODE: u32 = 0x0008;
    const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
    const KEYEVENTF_UNICODE: u32 = 0x0004;
    const MOUSEEVENTF_MOVE: u32 = 0x0001;
    const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;
    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
    const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
    const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x0020;
    const MOUSEEVENTF_MIDDLEUP: u32 = 0x0040;
    const MOUSEEVENTF_WHEEL: u32 = 0x0800;

    pub const VK_BACK: u16 = 0x08;
    pub const VK_TAB: u16 = 0x09;
    pub const VK_RETURN: u16 = 0x0D;
    pub const VK_SHIFT: u16 = 0x10;
    pub const VK_CONTROL: u16 = 0x11;
    pub const VK_MENU: u16 = 0x12;
    pub const VK_ESCAPE: u16 = 0x1B;
    pub const VK_SPACE: u16 = 0x20;
    pub const VK_PRIOR: u16 = 0x21;
    pub const VK_NEXT: u16 = 0x22;
    pub const VK_END: u16 = 0x23;
    pub const VK_HOME: u16 = 0x24;
    pub const VK_LEFT: u16 = 0x25;
    pub const VK_UP: u16 = 0x26;
    pub const VK_RIGHT: u16 = 0x27;
    pub const VK_DOWN: u16 = 0x28;
    pub const VK_DELETE: u16 = 0x2E;
    pub const VK_LWIN: u16 = 0x5B;
    pub const VK_F1: u16 = 0x70;
    pub const VK_F12: u16 = 0x7B;
    pub const VK_OEM_1: u16 = 0xBA;
    pub const VK_OEM_PLUS: u16 = 0xBB;
    pub const VK_OEM_COMMA: u16 = 0xBC;
    pub const VK_OEM_MINUS: u16 = 0xBD;
    pub const VK_OEM_PERIOD: u16 = 0xBE;
    pub const VK_OEM_2: u16 = 0xBF;
    pub const VK_OEM_3: u16 = 0xC0;
    pub const VK_OEM_4: u16 = 0xDB;
    pub const VK_OEM_5: u16 = 0xDC;
    pub const VK_OEM_6: u16 = 0xDD;
    pub const VK_OEM_7: u16 = 0xDE;

    #[repr(C)]
    struct KeyboardInput {
        r#type: u32,
        ki: KeybdInput,
    }

    #[repr(C)]
    struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
        _pad: [u8; 8],
    }

    #[repr(C)]
    struct MouseInputStruct {
        r#type: u32,
        mi: MouseInput,
    }

    #[repr(C)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    extern "system" {
        fn SendInput(c_inputs: u32, p_inputs: *const u8, cb_size: i32) -> u32;
        fn MapVirtualKeyW(u_code: u32, u_map_type: u32) -> u32;
        fn GetSystemMetrics(n_index: i32) -> i32;
    }

    fn vk_to_scan(vk: u16) -> u16 {
        unsafe { MapVirtualKeyW(vk as u32, 0) as u16 }
    }

    fn is_extended_key(vk: u16) -> bool {
        matches!(
            vk,
            VK_LEFT
                | VK_RIGHT
                | VK_UP
                | VK_DOWN
                | VK_HOME
                | VK_END
                | VK_PRIOR
                | VK_NEXT
                | VK_DELETE
                | VK_LWIN
        )
    }

    fn send_key(vk: u16, flags_extra: u32) {
        let scan = vk_to_scan(vk);
        let mut flags = KEYEVENTF_SCANCODE | flags_extra;
        if is_extended_key(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        let input = KeyboardInput {
            r#type: INPUT_KEYBOARD,
            ki: KeybdInput {
                w_vk: vk,
                w_scan: scan,
                dw_flags: flags,
                time: 0,
                dw_extra_info: 0,
                _pad: [0; 8],
            },
        };
        unsafe {
            SendInput(
                1,
                &input as *const _ as *const u8,
                mem::size_of::<KeyboardInput>() as i32,
            );
        }
    }

    pub fn key_down(vk: u16) {
        send_key(vk, 0);
    }
    pub fn key_up(vk: u16) {
        send_key(vk, KEYEVENTF_KEYUP);
    }
    pub fn key_click(vk: u16) {
        key_down(vk);
        std::thread::sleep(std::time::Duration::from_millis(20));
        key_up(vk);
    }

    pub fn mouse_move(x: i32, y: i32) {
        let sw = unsafe { GetSystemMetrics(0) } as f64;
        let sh = unsafe { GetSystemMetrics(1) } as f64;
        let input = MouseInputStruct {
            r#type: INPUT_MOUSE,
            mi: MouseInput {
                dx: ((x as f64) * 65535.0 / sw) as i32,
                dy: ((y as f64) * 65535.0 / sh) as i32,
                mouse_data: 0,
                dw_flags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
                time: 0,
                dw_extra_info: 0,
            },
        };
        unsafe {
            SendInput(
                1,
                &input as *const _ as *const u8,
                mem::size_of::<MouseInputStruct>() as i32,
            );
        }
    }

    pub fn mouse_click(button: &str) {
        let (down, up) = match button {
            "right" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            "middle" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        let mut input = MouseInputStruct {
            r#type: INPUT_MOUSE,
            mi: MouseInput {
                dx: 0,
                dy: 0,
                mouse_data: 0,
                dw_flags: down,
                time: 0,
                dw_extra_info: 0,
            },
        };
        unsafe {
            SendInput(
                1,
                &input as *const _ as *const u8,
                mem::size_of::<MouseInputStruct>() as i32,
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        input.mi.dw_flags = up;
        unsafe {
            SendInput(
                1,
                &input as *const _ as *const u8,
                mem::size_of::<MouseInputStruct>() as i32,
            );
        }
    }

    pub fn mouse_scroll(delta: i32) {
        let input = MouseInputStruct {
            r#type: INPUT_MOUSE,
            mi: MouseInput {
                dx: 0,
                dy: 0,
                mouse_data: (delta * 120) as u32,
                dw_flags: MOUSEEVENTF_WHEEL,
                time: 0,
                dw_extra_info: 0,
            },
        };
        unsafe {
            SendInput(
                1,
                &input as *const _ as *const u8,
                mem::size_of::<MouseInputStruct>() as i32,
            );
        }
    }

    pub fn type_text(text: &str) {
        for ch in text.encode_utf16() {
            let down = KeyboardInput {
                r#type: INPUT_KEYBOARD,
                ki: KeybdInput {
                    w_vk: 0,
                    w_scan: ch,
                    dw_flags: KEYEVENTF_UNICODE,
                    time: 0,
                    dw_extra_info: 0,
                    _pad: [0; 8],
                },
            };
            unsafe {
                SendInput(
                    1,
                    &down as *const _ as *const u8,
                    mem::size_of::<KeyboardInput>() as i32,
                );
            }
            let up = KeyboardInput {
                r#type: INPUT_KEYBOARD,
                ki: KeybdInput {
                    w_vk: 0,
                    w_scan: ch,
                    dw_flags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dw_extra_info: 0,
                    _pad: [0; 8],
                },
            };
            unsafe {
                SendInput(
                    1,
                    &up as *const _ as *const u8,
                    mem::size_of::<KeyboardInput>() as i32,
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    pub fn name_to_vk(name: &str) -> Option<u16> {
        match name.to_lowercase().as_str() {
            "enter" | "return" => Some(VK_RETURN),
            "tab" => Some(VK_TAB),
            "escape" | "esc" => Some(VK_ESCAPE),
            "backspace" | "bs" => Some(VK_BACK),
            "delete" | "del" => Some(VK_DELETE),
            "space" => Some(VK_SPACE),
            "up" => Some(VK_UP),
            "down" => Some(VK_DOWN),
            "left" => Some(VK_LEFT),
            "right" => Some(VK_RIGHT),
            "home" => Some(VK_HOME),
            "end" => Some(VK_END),
            "pageup" | "pgup" => Some(VK_PRIOR),
            "pagedown" | "pgdn" => Some(VK_NEXT),
            "f1" => Some(VK_F1),
            "f2" => Some(VK_F1 + 1),
            "f3" => Some(VK_F1 + 2),
            "f4" => Some(VK_F1 + 3),
            "f5" => Some(VK_F1 + 4),
            "f6" => Some(VK_F1 + 5),
            "f7" => Some(VK_F1 + 6),
            "f8" => Some(VK_F1 + 7),
            "f9" => Some(VK_F1 + 8),
            "f10" => Some(VK_F1 + 9),
            "f11" => Some(VK_F1 + 10),
            "f12" => Some(VK_F12),
            "ctrl" | "control" => Some(VK_CONTROL),
            "alt" => Some(VK_MENU),
            "shift" => Some(VK_SHIFT),
            "meta" | "win" | "super" | "command" | "cmd" => Some(VK_LWIN),
            s if s.len() == 1 => {
                let c = s.chars().next()?;
                match c {
                    'a'..='z' => Some(0x41 + (c as u16 - 'a' as u16)),
                    'A'..='Z' => Some(0x41 + (c as u16 - 'A' as u16)),
                    '0'..='9' => Some(0x30 + (c as u16 - '0' as u16)),
                    '-' => Some(VK_OEM_MINUS),
                    '=' => Some(VK_OEM_PLUS),
                    '[' => Some(VK_OEM_4),
                    ']' => Some(VK_OEM_6),
                    '\\' => Some(VK_OEM_5),
                    ';' => Some(VK_OEM_1),
                    '\'' => Some(VK_OEM_7),
                    ',' => Some(VK_OEM_COMMA),
                    '.' => Some(VK_OEM_PERIOD),
                    '/' => Some(VK_OEM_2),
                    '`' => Some(VK_OEM_3),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

// ===== Linux 実装 (xdotool) =====

#[cfg(target_os = "linux")]
mod platform {
    use std::process::Command;

    fn xdotool(args: &[&str]) {
        let _ = Command::new("xdotool").args(args).output();
    }

    fn vk_to_xdotool_name(vk: u16) -> String {
        // VK コードから xdotool キー名に変換
        match vk {
            0x08 => "BackSpace".into(),
            0x09 => "Tab".into(),
            0x0D => "Return".into(),
            0x10 => "Shift_L".into(),
            0x11 => "Control_L".into(),
            0x12 => "Alt_L".into(),
            0x1B => "Escape".into(),
            0x20 => "space".into(),
            0x21 => "Prior".into(),
            0x22 => "Next".into(),
            0x23 => "End".into(),
            0x24 => "Home".into(),
            0x25 => "Left".into(),
            0x26 => "Up".into(),
            0x27 => "Right".into(),
            0x28 => "Down".into(),
            0x2E => "Delete".into(),
            0x5B => "Super_L".into(),
            vk @ 0x30..=0x39 => ((vk as u8 - 0x30 + b'0') as char).to_string(),
            vk @ 0x41..=0x5A => ((vk as u8 - 0x41 + b'a') as char).to_string(),
            vk @ 0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
            0xBA => "semicolon".into(),
            0xBB => "equal".into(),
            0xBC => "comma".into(),
            0xBD => "minus".into(),
            0xBE => "period".into(),
            0xBF => "slash".into(),
            0xC0 => "grave".into(),
            0xDB => "bracketleft".into(),
            0xDC => "backslash".into(),
            0xDD => "bracketright".into(),
            0xDE => "apostrophe".into(),
            _ => format!("0x{:04x}", vk),
        }
    }

    pub fn key_down(vk: u16) {
        xdotool(&["keydown", &vk_to_xdotool_name(vk)]);
    }

    pub fn key_up(vk: u16) {
        xdotool(&["keyup", &vk_to_xdotool_name(vk)]);
    }

    pub fn key_click(vk: u16) {
        xdotool(&["key", &vk_to_xdotool_name(vk)]);
    }

    pub fn mouse_move(x: i32, y: i32) {
        xdotool(&["mousemove", "--sync", &x.to_string(), &y.to_string()]);
    }

    pub fn mouse_click(button: &str) {
        let btn = match button {
            "right" => "3",
            "middle" => "2",
            _ => "1",
        };
        xdotool(&["click", btn]);
    }

    pub fn mouse_scroll(delta: i32) {
        let (btn, count) = if delta > 0 {
            ("4", delta)
        } else {
            ("5", -delta)
        };
        for _ in 0..count {
            xdotool(&["click", btn]);
        }
    }

    pub fn type_text(text: &str) {
        xdotool(&["type", "--clearmodifiers", "--delay", "10", text]);
    }

    pub fn name_to_vk(name: &str) -> Option<u16> {
        // 同じ VK コード体系を共通インターフェースとして使用
        match name.to_lowercase().as_str() {
            "enter" | "return" => Some(0x0D),
            "tab" => Some(0x09),
            "escape" | "esc" => Some(0x1B),
            "backspace" | "bs" => Some(0x08),
            "delete" | "del" => Some(0x2E),
            "space" => Some(0x20),
            "up" => Some(0x26),
            "down" => Some(0x28),
            "left" => Some(0x25),
            "right" => Some(0x27),
            "home" => Some(0x24),
            "end" => Some(0x23),
            "pageup" | "pgup" => Some(0x21),
            "pagedown" | "pgdn" => Some(0x22),
            "f1" => Some(0x70),
            "f2" => Some(0x71),
            "f3" => Some(0x72),
            "f4" => Some(0x73),
            "f5" => Some(0x74),
            "f6" => Some(0x75),
            "f7" => Some(0x76),
            "f8" => Some(0x77),
            "f9" => Some(0x78),
            "f10" => Some(0x79),
            "f11" => Some(0x7A),
            "f12" => Some(0x7B),
            "ctrl" | "control" => Some(0x11),
            "alt" => Some(0x12),
            "shift" => Some(0x10),
            "meta" | "win" | "super" | "command" | "cmd" => Some(0x5B),
            s if s.len() == 1 => {
                let c = s.chars().next()?;
                match c {
                    'a'..='z' => Some(0x41 + (c as u16 - 'a' as u16)),
                    'A'..='Z' => Some(0x41 + (c as u16 - 'A' as u16)),
                    '0'..='9' => Some(0x30 + (c as u16 - '0' as u16)),
                    '-' => Some(0xBD),
                    '=' => Some(0xBB),
                    '[' => Some(0xDB),
                    ']' => Some(0xDD),
                    '\\' => Some(0xDC),
                    ';' => Some(0xBA),
                    '\'' => Some(0xDE),
                    ',' => Some(0xBC),
                    '.' => Some(0xBE),
                    '/' => Some(0xBF),
                    '`' => Some(0xC0),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

// ===== macOS 実装 (osascript) =====

#[cfg(target_os = "macos")]
mod platform {
    use std::process::Command;

    fn applescript(script: &str) {
        let _ = Command::new("osascript").args(["-e", script]).output();
    }

    fn vk_to_keycode_and_name(vk: u16) -> (Option<u16>, Option<String>) {
        // macOS key code と keystroke 文字列のペア
        match vk {
            0x0D => (Some(36), None),  // Return
            0x09 => (Some(48), None),  // Tab
            0x1B => (Some(53), None),  // Escape
            0x08 => (Some(51), None),  // Delete (Backspace)
            0x2E => (Some(117), None), // Forward Delete
            0x20 => (None, Some("space".into())),
            0x26 => (Some(126), None), // Up
            0x28 => (Some(125), None), // Down
            0x25 => (Some(123), None), // Left
            0x27 => (Some(124), None), // Right
            0x24 => (Some(115), None), // Home
            0x23 => (Some(119), None), // End
            0x21 => (Some(116), None), // Page Up
            0x22 => (Some(121), None), // Page Down
            vk @ 0x41..=0x5A => (None, Some(((vk as u8 - 0x41 + b'a') as char).to_string())),
            vk @ 0x30..=0x39 => (None, Some(((vk as u8 - 0x30 + b'0') as char).to_string())),
            _ => (None, None),
        }
    }

    pub fn key_down(vk: u16) {
        key_click(vk); // macOS AppleScript では press/release 分離が複雑なため click で代用
    }

    pub fn key_up(_vk: u16) {
        // key_down で click 済み
    }

    pub fn key_click(vk: u16) {
        let (keycode, name) = vk_to_keycode_and_name(vk);
        if let Some(name) = name {
            applescript(&format!(
                r#"tell application "System Events" to keystroke "{}""#,
                name
            ));
        } else if let Some(kc) = keycode {
            applescript(&format!(
                r#"tell application "System Events" to key code {}"#,
                kc
            ));
        }
    }

    pub fn mouse_move(x: i32, y: i32) {
        // cliclick が利用可能な場合に使用
        let _ = Command::new("cliclick")
            .args(["m:", &format!("{},{}", x, y)])
            .output();
    }

    pub fn mouse_click(button: &str) {
        let btn = if button == "right" { "rc:" } else { "c:" };
        // 現在位置でクリック (cliclick)
        let _ = Command::new("cliclick").args([btn, "."]).output();
    }

    pub fn mouse_scroll(delta: i32) {
        applescript(&format!(
            r#"tell application "System Events" to scroll area 1 of front window by {}"#,
            delta
        ));
    }

    pub fn type_text(text: &str) {
        applescript(&format!(
            r#"tell application "System Events" to keystroke "{}""#,
            text.replace('\\', "\\\\").replace('"', "\\\"")
        ));
    }

    pub fn name_to_vk(name: &str) -> Option<u16> {
        // 共通 VK コード体系を使用（name_to_vk は Linux と同じ）
        match name.to_lowercase().as_str() {
            "enter" | "return" => Some(0x0D),
            "tab" => Some(0x09),
            "escape" | "esc" => Some(0x1B),
            "backspace" | "bs" => Some(0x08),
            "delete" | "del" => Some(0x2E),
            "space" => Some(0x20),
            "up" => Some(0x26),
            "down" => Some(0x28),
            "left" => Some(0x25),
            "right" => Some(0x27),
            "home" => Some(0x24),
            "end" => Some(0x23),
            "pageup" | "pgup" => Some(0x21),
            "pagedown" | "pgdn" => Some(0x22),
            "f1" => Some(0x70),
            "f2" => Some(0x71),
            "f3" => Some(0x72),
            "f4" => Some(0x73),
            "f5" => Some(0x74),
            "f6" => Some(0x75),
            "f7" => Some(0x76),
            "f8" => Some(0x77),
            "f9" => Some(0x78),
            "f10" => Some(0x79),
            "f11" => Some(0x7A),
            "f12" => Some(0x7B),
            "ctrl" | "control" => Some(0x11),
            "alt" => Some(0x12),
            "shift" => Some(0x10),
            "meta" | "win" | "super" | "command" | "cmd" => Some(0x5B),
            s if s.len() == 1 => {
                let c = s.chars().next()?;
                match c {
                    'a'..='z' => Some(0x41 + (c as u16 - 'a' as u16)),
                    'A'..='Z' => Some(0x41 + (c as u16 - 'A' as u16)),
                    '0'..='9' => Some(0x30 + (c as u16 - '0' as u16)),
                    '-' => Some(0xBD),
                    '=' => Some(0xBB),
                    '[' => Some(0xDB),
                    ']' => Some(0xDD),
                    '\\' => Some(0xDC),
                    ';' => Some(0xBA),
                    '\'' => Some(0xDE),
                    ',' => Some(0xBC),
                    '.' => Some(0xBE),
                    '/' => Some(0xBF),
                    '`' => Some(0xC0),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}
