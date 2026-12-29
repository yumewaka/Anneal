# Anneal 設計書

| 項目       | 内容                         |
|-----------|------------------------------|
| 文書名     | Anneal 詳細設計書             |
| バージョン  | 1.1.0                        |
| 作成日     | 2026-04-16                   |
| 最終更新日  | 2026-04-30                   |

---

## 1. 概要

### 1.1 目的

Anneal は、Rust で実装されたアプリケーション自動テストフレームワークである。以下のテスト対象を統一的なインターフェースで管理・実行し、レポートを自動生成する。

- Rust 製ネイティブアプリケーション（Tauri, egui）の E2E テスト
- Web アプリケーションの E2E テスト
- WebAPI のリクエスト/レスポンステスト
- Rust ソースコードの静的解析
- ソースコード/設計書からのテスト定義自動生成
- 実操作の録画によるテスト定義生成

### 1.2 スコープ

| 対象               | 内容                                                         |
|-------------------|--------------------------------------------------------------|
| Web E2E           | ヘッドレスブラウザによるページ操作・検証・スクリーンショット            |
| ネイティブ E2E     | アプリ起動・キー/マウス操作・ウィンドウ制御・キャプチャ・ベースライン比較 |
| WebAPI            | HTTP リクエスト送信・レスポンス検証・チェーン（値抽出 → 後続テスト参照） |
| 静的解析           | Rust ソースの AST 解析（unwrap 検出、unsafe 検出等）               |
| テスト定義自動生成   | ソースコード/設計書/OpenAPI からテスト定義ファイルを自動生成           |
| 操作レコーディング   | OS グローバルフックでユーザー操作を記録し YAML 化                   |

### 1.3 前提条件

- Rust 1.75 以上
- Chrome / Chromium（Web E2E テスト実行時）
- 対象 OS: Windows 10/11, Linux (X11), macOS

### 1.4 OS 別の追加要件

| OS | ネイティブ入力 | ウィンドウ操作 |
|----|-------------|--------------|
| Windows | 内蔵 (Win32 SendInput 直接呼出) | 内蔵 (PowerShell + user32.dll) |
| Linux | `xdotool` 必須 | `xdotool` 必須 |
| macOS | `osascript` (内蔵), `cliclick` 推奨 | `osascript` (内蔵) |

---

## 2. アーキテクチャ

### 2.1 全体構成

```
┌────────────────────────────────────────────────────────────────┐
│                        anneal-cli                              │
│                  (CLI エントリーポイント)                          │
│  run / dry-run / watch / generate / record / run-all           │
└─┬──────┬──────┬──────┬──────────┬──────────┬─────────────────┘
  │      │      │      │          │          │
  v      v      v      v          v          v
┌─────┐┌─────┐┌─────┐┌──────┐┌─────────┐┌──────────┐
│-e2e ││-api ││-stat││-core ││-generate││-recorder │
│     ││     ││ic   ││      ││         ││          │
│Web  ││Cli  ││Anal ││Runner││Rust     ││Translator│
│Nati ││ent  ││yzer ││Repor ││OpenAPI  ││rdev      │
│Inpu ││Cha  ││Rule ││Confi ││Tauri    ││listener  │
│t    ││in   ││s    ││g     ││HTML     ││          │
│     ││Asse ││     ││Retry ││Markdown ││          │
│     ││rt   ││     ││Hooks ││Generator││          │
│     ││     ││     ││Tmpl  ││         ││          │
│     ││     ││     ││Tag   ││         ││          │
│     ││     ││     ││Base  ││         ││          │
└─────┘└─────┘└─────┘└──────┘└─────────┘└──────────┘
```

### 2.2 クレート一覧

| クレート名          | 役割                                                                            | 主要な外部依存       |
|--------------------|---------------------------------------------------------------------------------|---------------------|
| `anneal-core`      | 共通型定義、テストランナー、レポーター、設定、リトライ、フック、変数展開、タグフィルター、ベースライン管理 | serde, tokio, image, regex |
| `anneal-e2e`       | Web / ネイティブアプリの E2E テスト実行（OS別の入力シミュレーションを含む）              | chromiumoxide, xcap  |
| `anneal-api`       | WebAPI テスト実行、リクエストチェーン                                              | reqwest              |
| `anneal-static`    | Rust ソースコード静的解析                                                          | syn                  |
| `anneal-generate`  | テスト定義ファイル自動生成                                                         | syn, regex, glob     |
| `anneal-recorder`  | 操作レコーダー（OS グローバルフックでイベントを録画）                                  | rdev                 |
| `anneal-cli`       | CLI バイナリ（全クレートを統合、Windows ではアイコン埋込）                            | clap, notify, winresource |

### 2.3 データフロー

```
テスト定義ファイル (YAML/TOML/JSON)
        │
        v
  ┌───────────────┐
  │ TestDefinition │  ← config.rs でパース + パス解決
  │  .settings    │
  │  .web_tests   │
  │  .native_tests│
  │  .api_tests   │
  │  .static_analy│
  └──────┬────────┘
         │
         v
  ┌─────────────┐     ┌──────────────┐
  │ TemplateCtx │────>│ 変数展開      │  ${var}, ${env.X}, ${extract.Y}
  └──────┬──────┘     └──────────────┘
         │
         v
  ┌─────────────┐     ┌──────────────┐
  │ TagFilter   │────>│ テスト絞込み   │  "(api OR web) AND !slow"
  └──────┬──────┘     └──────────────┘
         │
         v
  ┌─────────────┐     ┌──────────────┐     ┌──────────────┐
  │ TestRunner  │────>│ Hooks        │────>│ Retry        │
  │ (逐次/並列) │     │ before/after │     │ with_retry() │
  └──────┬──────┘     └──────────────┘     └──────────────┘
         │
         v
  ┌─────────────┐
  │ TestResult  │ ← 各テストモジュールが生成
  │   .outcome  │
  │   .duration │
  │   .screenshots │
  └──────┬──────┘
         │
         v
  ┌─────────────┐
  │ Reporters   │ → JSON / HTML / JUnit XML / Plugin
  └─────────────┘
```

---

## 3. モジュール詳細設計

### 3.1 anneal-core

#### 3.1.1 config.rs — テスト定義構造

```
TestDefinition
├── name: String
├── description: Option<String>
├── settings: GlobalSettings
│   ├── output_dir, capture_screenshots, tag_filter
│   ├── parallel, max_concurrency
│   ├── retry: RetryConfig { max_attempts, delay_ms, backoff_multiplier }
│   ├── baseline: BaselineConfig { baseline_dir, threshold, update_baseline }
│   ├── variables: HashMap<String, String>
│   ├── env_vars, report_formats, plugin_reporters
│   ├── stop_chain_on_failure: bool
│   └── browser_args: Vec<String>
├── profiles: HashMap<String, ProfileOverrides>
├── hooks: TestHooks { before_all, after_all, before_each, after_each }
├── web_tests: Vec<WebTestDef>
├── native_tests: Vec<NativeTestDef>
├── api_tests: Vec<ApiTestDef>
└── static_analysis: Option<StaticAnalysisDef>
```

`load_with_format()` で読み込み時に定義ファイルからの相対パスを解決:
- `native_tests[].executable`
- `settings.output_dir`
- `settings.baseline.baseline_dir`
- `*.data_provider.path`

#### 3.1.2 runner.rs — テストランナー

| 機能           | 実装                                            |
|---------------|-------------------------------------------------|
| 逐次実行       | `run_sequential()` でテストを順番に実行              |
| 並列実行       | `run_parallel()` + `Semaphore` で同時実行数制御     |
| リトライ       | `retry::with_retry()` で指数バックオフ付きリトライ   |
| フック         | `hooks::execute_hooks()` で Shell/HTTP/Wait/Log    |
| 順序保持       | `(idx, handle)` ペアで管理 → 完了後にソート          |

#### 3.1.3 tag_filter.rs — タグフィルター

再帰下降パーサーで論理式を評価。

```
式     ::= OR式
OR式   ::= AND式 ("OR" AND式)*
AND式  ::= NOT式 ("AND" NOT式)*
NOT式  ::= "!" 基本式 | 基本式
基本式 ::= "(" 式 ")" | タグ名
```

#### 3.1.4 template.rs — 変数展開

`${...}` パターンを正規表現で検出し、以下の優先順で解決:

1. `${env.VAR_NAME}` → 環境変数
2. `${extract.name}` → API レスポンスから抽出した値
3. `${var_name}` → ユーザー定義変数

#### 3.1.5 screenshot.rs — ベースライン管理

```
BaselineManager
├── compare_or_create(screenshot, label)
│   ├── ベースライン存在 → ピクセル差分比較
│   │   ├── diff <= threshold → PASS
│   │   └── diff > threshold → FAIL (差分画像を diffs/ に保存)
│   └── ベースライン不在 → 新規保存
└── update_baseline フラグで強制上書き

check_baseline()    : 比較結果をエラーに変換するヘルパー
save_screenshot()   : 失敗時警告ログ付きの保存ヘルパー
```

#### 3.1.6 report.rs — レポーター

| レポーター         | 出力            | 用途                    |
|-------------------|----------------|------------------------|
| `JsonReporter`     | report.json    | プログラムからの参照      |
| `HtmlReporter`     | report.html    | 人間が読むレポート        |
| `JunitXmlReporter` | report.xml     | CI/CD 連携              |
| `PluginReporter`   | (外部コマンド)   | Slack 通知等のカスタム拡張 |

### 3.2 anneal-e2e

#### 3.2.1 input.rs — OS別入力シミュレーション

プラットフォームごとに `mod platform { ... }` を `#[cfg(...)]` で切替。共通 API を公開:

| 関数 | 用途 |
|-----|------|
| `key_click(vk)` / `key_down(vk)` / `key_up(vk)` | キー操作 |
| `mouse_move(x, y)` | マウス絶対座標移動 |
| `mouse_click(button)` | マウスボタンクリック |
| `mouse_scroll(delta)` | ホイール |
| `type_text(text)` | 文字列入力（レイアウト非依存） |
| `name_to_vk(name)` | キー名 → VK コード |

| OS | バックエンド | 詳細 |
|----|------------|-----|
| Windows | `SendInput` API 直接呼出 | スキャンコード付与で winit/egui への確実な伝達 |
| Linux | `xdotool` コマンド | X11 環境で動作 |
| macOS | `osascript` / `cliclick` | AppleScript ベース |

#### 3.2.2 WebTestClient

| メソッド                         | 説明                                    |
|---------------------------------|----------------------------------------|
| `with_config(headless)`         | 起動ごとの専用プロファイル（一時ディレクトリ）でブラウザを起動 |
| `with_browser_args(headless, args)` | 追加の起動引数を渡して起動（Edge は自動検出しない。`CHROME` で指定可） |
| `close()`                       | ブラウザを終了し、専用プロファイルを削除する（使い終わったら必ず呼ぶ） |
| `new_page(url)`                 | 新しいブラウザタブを開く                    |
| `take_screenshot(page, label)`  | ページ全体のスクリーンショットを PNG で取得   |
| `run_test_def_with_baseline()`  | 定義ファイルからアクション/アサーション実行    |
| `execute_actions()`             | Navigate, Click, Type, Wait, Screenshot, Execute を実行 |
| `verify_assertions()`           | Title, Element, URL に対する検証           |

#### 3.2.3 NativeTestClient

| メソッド                          | 説明                              |
|----------------------------------|----------------------------------|
| `launch(executable)`             | プロセスを起動（パス自動正規化）       |
| `capture_screen()`               | 画面全体のキャプチャ                 |
| `capture_window()`               | アプリウィンドウのキャプチャ           |
| `ensure_focus()`                 | OS 別フォーカス強制設定              |
| `run_test_def_with_baseline()`   | 定義ファイルからアクション実行         |
| `kill()`                         | プロセスを終了（Drop でも自動終了）    |

`execute_actions()` は入力アクションを含む場合、自動的に `ensure_focus()` を呼び出して対象ウィンドウへフォーカスを移動させる。Windows では `AttachThreadInput` + `keybd_event(Alt)` でフォアグラウンドロックを解除してから `SetForegroundWindow` を呼ぶ。

### 3.3 anneal-api

#### 3.3.1 ApiTestChain

チェーン内で `extract` フィールドに指定した JSON Pointer の値を取得し、`${extract.name}` として後続テストで自動展開する。

```
テスト1 (POST /auth/login)
  → extract: { token: "/data/access_token" }
  → template_ctx に "token" = "eyJ..." を格納

テスト2 (GET /api/users)
  → headers: { Authorization: "Bearer ${extract.token}" }
  → "Bearer eyJ..." に展開されて送信
```

`stop_chain_on_failure: true` の場合、テスト失敗時に残りを Skipped として記録し中断。各テストには個別 `retry` 設定も適用可能。

#### 3.3.2 validate_response()

検証順序:
1. ステータスコード (`expected.status`)
2. レスポンスヘッダー (`expected.headers`、キー小文字正規化)
3. Content-Type 部分一致 (`expected.content_type`)
4. JSON フィールド個別検証 (`expected.json_fields`)
5. ボディ全体一致 (`expected.body`)

JSON Pointer は `/` で始まる必要があり、不正な書式は警告ログ出力後スキップ。

### 3.4 anneal-static

#### 3.4.1 組み込みルール

| ルール名          | 検出内容                                     | 重要度    |
|------------------|---------------------------------------------|----------|
| `no-unwrap`      | `.unwrap()` の使用                            | Warning  |
| `todo-comments`  | `TODO`, `FIXME` コメント                      | Info     |
| `unsafe-usage`   | `unsafe` ブロック                             | Warning  |

`AnalysisRule` トレイトを実装することでカスタムルールの追加が可能。

### 3.5 anneal-generate

#### 3.5.1 入力ソースと検出内容

| ソース             | 検出内容                                              |
|-------------------|------------------------------------------------------|
| Rust ソース        | axum `.route()`, actix `#[get()]`, Rocket `#[get()]`   |
| OpenAPI 仕様       | paths オブジェクトの全エンドポイント                     |
| Tauri 設定         | `tauri.conf.json` のウィンドウ設定, `#[tauri::command]`  |
| HTML ファイル       | `<form>` のフィールド・アクション, `<a>` リンク先         |
| Markdown 設計書    | テーブル形式テストケース, 見出し+箇条書き, API 仕様記述     |

#### 3.5.2 自動検出の走査順序

1. `Cargo.toml` → フレームワーク判定 → ルート抽出 + 静的解析設定
2. `openapi.json/yaml` → エンドポイント抽出
3. `tauri.conf.json` → ネイティブ + フロントエンドテスト
4. `public/`, `static/`, `templates/` → HTML フォーム/リンク
5. `docs/design.md`, `SPEC.md` → テストシナリオ

### 3.6 anneal-recorder

#### 3.6.1 構成

| ファイル | 役割 |
|---------|------|
| `recorder.rs` | アプリ起動 + メインループ + YAML 出力 |
| `translator.rs` | rdev::Event → NativeAction 変換 + ヒューリスティクス |

#### 3.6.2 動作フロー

```
1. ターゲット実行ファイルを起動
2. rdev::listen を別スレッドで開始（OS グローバルフック）
3. mpsc チャネル経由で Translator に流す
4. Translator は以下のヒューリスティクスで変換:
   - 連続印字可能文字 (500ms以内) → type_text に集約
   - Ctrl/Alt/Meta + 任意キー → hotkey
   - 単一特殊キー → key_press
   - マウスクリック → click / right_click
   - ホイール → scroll
   - 800ms以上の操作なし → wait / wait_ms 自動挿入
5. F12 押下 → screenshot_window マーカー挿入
6. Ctrl+Alt+Q 押下 → 録画停止 + YAML 保存
```

#### 3.6.3 OS バックエンド

| OS | rdev の実装 |
|----|-----------|
| Windows | `SetWindowsHookEx` (WH_KEYBOARD_LL / WH_MOUSE_LL) |
| Linux | XInput2 (X11) |
| macOS | Quartz Event Tap |

macOS では「アクセシビリティ」「入力監視」のシステム権限が必要。

### 3.7 anneal-cli

#### 3.7.1 構成

| モジュール | 役割 |
|-----------|------|
| `main.rs` | エントリーポイント。サブコマンドの振り分けと、テスト結果からの終了コードの決定 |
| `cli.rs` | コマンドライン引数の定義（clap） |
| `runner.rs` | テスト定義ファイルからの実行（Web / ネイティブ / API / 静的解析）とレポート生成 |
| `data_provider.rs` | データプロバイダー（CSV / JSON）によるテストの展開 |
| `dry_run.rs` | `dry-run` の表示 |
| `watch.rs` | `watch` モード（ファイル変更の監視と再実行） |
| `output.rs` | テスト結果の表示 |

---

## 4. データ構造

### 4.1 テスト実行結果

```rust
TestResult {
    test_case: TestCase {
        name: String,
        description: Option<String>,
        category: String,       // "e2e-web", "e2e-native", "api", "static"
        tags: Vec<String>,
    },
    outcome: TestOutcome,       // Passed | Failed | Skipped | Error
    message: Option<String>,
    duration: Duration,
    screenshots: Vec<PathBuf>,
    metadata: HashMap<String, Value>,
    started_at: Timestamp,      // jiff::Timestamp（JSON では RFC 3339 形式）
}
```

### 4.2 テストスイート

```rust
TestSuite {
    name: String,
    results: Vec<TestResult>,
    total_duration: Duration,
    started_at: Timestamp,      // jiff::Timestamp（JSON では RFC 3339 形式）
}
```

---

## 5. 実行フロー

### 5.1 `anneal run --file tests.yaml` の実行フロー

```
1. TestDefinition::load("tests.yaml") + パス解決
2. プロファイル適用 (--profile 指定時)
3. タグフィルター設定 (--tags 指定時)
4. build_template_ctx() で変数コンテキスト構築
5. build_baseline_manager() でベースライン管理構築
6. hooks.before_all 実行
7. テスト実行 (parallel: true の場合はグループ並列)
   7a. Web E2E: expand_web_data_providers() → run_web_tests_inner()
   7b. Native E2E: expand_native_data_providers() → run_native_tests_inner()
       (executable/args/url に変数展開を適用)
   7c. API: expand_data_providers() → ApiTestChain::run_chain()
   7d. 静的解析: StaticAnalyzer::run_as_test()
8. hooks.after_all 実行
9. generate_reports() でレポート出力
```

### 5.2 並列実行モデル

```
parallel: true, max_concurrency: 2 の場合

Semaphore(2)
  ├── Task 1: Web E2E tests (内部は逐次)  ─┐
  ├── Task 2: Native E2E tests (内部は逐次) ─┤ 同時に2つまで
  └── Task 3: API tests (チェーン=逐次)    ─┘ Task 1,2完了後に3開始
```

### 5.3 録画フロー (`anneal record`)

```
1. アプリ起動 + launch_wait_secs 待機
2. rdev::listen を別スレッドで開始
3. mpsc::Receiver でイベントを受信 → Translator.process()
4. Translator が NativeAction を蓄積
5. Ctrl+Alt+Q 検出 → ループ終了
6. アプリ終了 + YAML 保存
```

---

## 6. 設定ファイル仕様

### 6.1 対応フォーマット

| 拡張子              | フォーマット |
|--------------------|-----------|
| `.yaml`, `.yml`    | YAML      |
| `.toml`            | TOML      |
| `.json`            | JSON      |

### 6.2 HookAction の種類

| type           | パラメーター                          | 説明                |
|---------------|--------------------------------------|---------------------|
| `shell`        | `command: String`                    | シェルコマンド実行     |
| `http_request` | `method, url, headers, body`         | HTTP リクエスト送信   |
| `wait`         | `secs: u64`                          | 秒数待機             |
| `log`          | `message: String`                    | ログ出力             |

### 6.3 WebAction の種類

| type         | パラメーター                | 説明               |
|-------------|---------------------------|-------------------|
| `navigate`   | `url: String`             | URL 遷移            |
| `click`      | `selector: String`        | 要素クリック          |
| `type`       | `selector, text`          | テキスト入力          |
| `wait`       | `secs: u64`               | 秒数待機             |
| `screenshot` | `label: String`           | スクリーンショット撮影  |
| `execute`    | `script: String`          | JavaScript 実行      |

### 6.4 WebAssertion の種類

| type              | パラメーター            | 説明               |
|------------------|------------------------|-------------------|
| `title_equals`    | `expected: String`     | タイトル完全一致      |
| `title_contains`  | `expected: String`     | タイトル部分一致      |
| `element_exists`  | `selector: String`     | 要素の存在確認        |
| `element_text`    | `selector, expected`   | 要素テキスト一致      |
| `url_equals`      | `expected: String`     | URL 完全一致         |
| `url_contains`    | `expected: String`     | URL 部分一致         |

### 6.5 NativeAction の種類

| type | パラメーター | 用途 |
|------|-----------|------|
| `wait` | `secs: u64` | 秒数待機 |
| `wait_ms` | `ms: u64` | ミリ秒待機 |
| `screenshot_full` | `label: String` | 画面全体キャプチャ |
| `screenshot_window` | `label: String` | ウィンドウキャプチャ |
| `key_press` | `key: String` | 単一キークリック |
| `key_down` / `key_up` | `key: String` | キー押下/リリース |
| `type_text` | `text: String` | 文字列入力（レイアウト非依存） |
| `hotkey` | `keys: String` | 修飾キー付き (例 `ctrl+shift+p`) |
| `click` | `x, y, button` | マウスクリック |
| `double_click` / `right_click` | `x, y` | ダブル/右クリック |
| `mouse_move` | `x, y` | マウス絶対座標移動 |
| `drag` | `from_x, from_y, to_x, to_y` | ドラッグ |
| `scroll` | `delta: i32` | ホイールスクロール |
| `resize_window` | `width, height` | ウィンドウリサイズ |
| `move_window` | `x, y` | ウィンドウ移動 |
| `maximize_window` / `minimize_window` / `restore_window` | なし | ウィンドウ状態変更 |
| `focus_window` / `close_window` | なし | フォーカス / 閉じる |
| `shell` | `command: String` | 外部コマンド実行 |
| `log` | `message: String` | ログ出力 |

---

## 7. エラー処理

### 7.1 AppTestError の種類

| バリアント            | 説明                          |
|---------------------|-------------------------------|
| `TestFailure`        | テスト失敗                      |
| `AssertionFailure`   | アサーション不一致               |
| `Timeout`            | タイムアウト                    |
| `Screenshot`         | スクリーンショット関連エラー       |
| `Browser`            | ブラウザ操作エラー               |
| `Http`               | HTTP 通信エラー                |
| `Parse`              | パースエラー                    |
| `Io`                 | ファイル I/O エラー             |
| `ProcessLaunch`      | ネイティブアプリ起動失敗           |
| `Config`             | 設定エラー                      |
| `Other`              | その他 (anyhow)                |

---

## 8. 外部依存関係

| カテゴリ    | クレート名            | バージョン | 用途                   |
|-----------|---------------------|-----------|----------------------|
| 非同期     | tokio               | 1         | 非同期ランタイム         |
| 直列化     | serde, serde_json   | 1         | シリアライズ/デシリアライズ |
|           | serde_norway        | 0.9       | YAML パース（serde_yaml の後継） |
|           | toml                | 0.8       | TOML パース            |
| HTTP      | reqwest             | 0.13      | HTTP クライアント（TLS は native-tls） |
| ブラウザ   | chromiumoxide       | 0.9       | ヘッドレスブラウザ操作    |
| キャプチャ  | xcap                | 0.11      | スクリーンキャプチャ      |
| 画像      | image               | 0.25      | 画像処理               |
| 構文解析   | syn                 | 2         | Rust AST パース         |
| CLI       | clap                | 4         | コマンドライン解析        |
| 監視      | notify              | 7         | ファイル変更監視          |
| 正規表現   | regex               | 1         | パターンマッチ            |
| 録画      | rdev                | 0.5       | OS グローバルイベントフック |
| 日時      | jiff                | 1         | 時刻の取得・書式化         |
| アイコン   | winresource         | 0.1       | Windows リソース埋込（build時） |
| テスト     | wiremock            | 0.6       | 偽の HTTP サーバー（テスト時のみ） |
