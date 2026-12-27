//! Translator に rdev のイベント列を与え、テスト定義のアクションへの変換を確かめる

use anneal_recorder::translator::Translator;
use rdev::{Button, Event, EventType, Key};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime};

fn event(event_type: EventType, name: Option<&str>) -> Event {
    Event {
        time: SystemTime::now(),
        name: name.map(String::from),
        event_type,
    }
}

/// キーを押して離す（name は印字される文字。印字されないキーは None）
fn tap(t: &mut Translator, key: Key, name: Option<&str>) {
    t.process(event(EventType::KeyPress(key), name));
    t.process(event(EventType::KeyRelease(key), None));
}

/// 変換結果を定義ファイルと同じ JSON 形式にする
fn actions(t: &Translator) -> Value {
    serde_json::to_value(&t.actions).unwrap()
}

#[test]
fn consecutive_characters_are_grouped_into_type_text() {
    let mut t = Translator::new();
    tap(&mut t, Key::KeyH, Some("h"));
    tap(&mut t, Key::KeyI, Some("i"));
    tap(&mut t, Key::Return, None);
    t.finalize();

    assert_eq!(
        actions(&t),
        json!([
            { "type": "type_text", "text": "hi" },
            { "type": "key_press", "key": "enter" }
        ])
    );
}

#[test]
fn modifier_combination_becomes_hotkey() {
    let mut t = Translator::new();
    t.process(event(EventType::KeyPress(Key::ControlLeft), None));
    t.process(event(EventType::KeyPress(Key::ShiftLeft), None));
    tap(&mut t, Key::KeyS, Some("S"));
    t.process(event(EventType::KeyRelease(Key::ShiftLeft), None));
    t.process(event(EventType::KeyRelease(Key::ControlLeft), None));
    // 修飾キーを離した後の文字は通常の入力として扱う
    tap(&mut t, Key::KeyA, Some("a"));
    t.finalize();

    assert_eq!(
        actions(&t),
        json!([
            { "type": "hotkey", "keys": "ctrl+shift+s" },
            { "type": "type_text", "text": "a" }
        ])
    );
}

#[test]
fn f12_inserts_numbered_screenshot_markers() {
    let mut t = Translator::new();
    tap(&mut t, Key::F12, None);
    tap(&mut t, Key::KeyX, Some("x"));
    tap(&mut t, Key::F12, None);

    assert_eq!(
        actions(&t),
        json!([
            { "type": "screenshot_window", "label": "step_1" },
            { "type": "type_text", "text": "x" },
            { "type": "screenshot_window", "label": "step_2" }
        ])
    );
}

#[test]
fn ctrl_alt_q_stops_recording_without_recording_the_keys() {
    let mut t = Translator::new();
    tap(&mut t, Key::KeyA, Some("a"));
    t.process(event(EventType::KeyPress(Key::ControlLeft), None));
    t.process(event(EventType::KeyPress(Key::Alt), None));
    t.process(event(EventType::KeyPress(Key::KeyQ), Some("q")));

    assert!(t.stopped);
    // 停止前の入力は確定し、停止キーそのものは記録しない
    assert_eq!(actions(&t), json!([{ "type": "type_text", "text": "a" }]));
}

#[test]
fn mouse_buttons_are_recorded_at_last_mouse_position() {
    let mut t = Translator::new();
    t.process(event(EventType::MouseMove { x: 120.0, y: 45.0 }, None));
    t.process(event(EventType::ButtonPress(Button::Left), None));
    t.process(event(EventType::ButtonRelease(Button::Left), None));
    t.process(event(EventType::ButtonPress(Button::Right), None));
    t.process(event(
        EventType::Wheel {
            delta_x: 0,
            delta_y: -1,
        },
        None,
    ));

    assert_eq!(
        actions(&t),
        json!([
            { "type": "click", "x": 120, "y": 45, "button": "left" },
            { "type": "right_click", "x": 120, "y": 45 },
            { "type": "scroll", "delta": -3 }
        ])
    );
}

#[test]
fn long_pause_becomes_wait() {
    let mut t = Translator::new();
    tap(&mut t, Key::KeyA, Some("a"));
    std::thread::sleep(Duration::from_millis(1100));
    tap(&mut t, Key::KeyB, Some("b"));
    t.finalize();

    let actions = actions(&t);
    let types: Vec<&str> = actions
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["type"].as_str().unwrap())
        .collect();
    // 入力の途中に間があれば、そこで入力を区切って wait を挟む
    assert_eq!(types, ["type_text", "wait", "type_text"], "{actions}");
}
