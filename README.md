# Anneal

Rust製のアプリケーション自動テストフレームワーク。YAML / TOML / JSON でテスト定義を記述し、複数種類のテストを統一的に実行・レポート生成できます。

## 対象テスト

- **Web E2E テスト** — ヘッドレスブラウザ (Chromium) によるページ操作・検証・スクリーンショット
- **ネイティブアプリ E2E テスト** — Tauri / egui 等のデスクトップアプリ起動・キー/マウス操作・ウィンドウキャプチャ
- **WebAPI テスト** — HTTP リクエスト/レスポンスの検証、リクエストチェーン（値抽出→後続テスト）
- **Rust 静的解析** — `syn` による AST 解析（unwrap 検出、unsafe 検出、TODO コメント等）

## インストール

```bash
git clone <repository-url>
cd Anneal
cargo build --release
```

ビルド完了後、`target/release/anneal`（Windows では `anneal.exe`）が生成されます。

## 使い方

### テスト定義ファイルから実行

```bash
# 基本実行
anneal run --file tests.yaml

# プロファイル指定（dev / staging / prod 等の環境切替）
anneal run --file tests.yaml --profile staging

# タグフィルター（AND / OR / NOT / 括弧に対応）
anneal run --file tests.yaml --tags "api AND !slow"

# 定義ファイルの検証のみ（dry-run）
anneal dry-run --file tests.yaml

# ファイル変更監視 → 自動再実行
anneal watch --file tests.yaml --dir src/

# デフォルト設定ファイル(anneal.yaml/toml/json)を自動検出して実行
anneal run-all
```

### 単発テスト

```bash
anneal web --url https://example.com
anneal native --executable ./my-app.exe
anneal api --base-url https://api.example.com
anneal static --pattern "src/**/*.rs"
```

### テスト定義ファイルの自動生成

ソースコード、OpenAPI 仕様、Tauri 設定、HTML、設計書からテスト定義を自動生成できます。

```bash
# プロジェクトを走査して自動検出
anneal generate --auto --output-file tests.yaml

# Rust ソースから（axum/actix-web/rocket のルート抽出）
anneal generate --source ./src --output-file tests.yaml

# OpenAPI 仕様から
anneal generate --openapi ./openapi.json --output-file tests.yaml

# 設計書(Markdown)から
anneal generate --doc ./docs/design.md --output-file tests.yaml
```

### 操作レコーディング（GUIアプリ向け）

ターゲットアプリを起動し、ユーザーの実操作（キー入力、マウス操作）をグローバルフックで監視してテスト定義に変換します。

```bash
anneal record --executable ./target/release/my-app.exe \
              --output-file tests/recorded.yaml \
              --name "新規テスト"
```

録画中のホットキー:
- **F12** — スクリーンショットマーカー挿入
- **Ctrl+Alt+Q** — 録画停止 + YAML 保存

## テスト定義ファイル

YAML / TOML / JSON の3形式に対応（拡張子で自動判別）。サンプルは [examples/](examples/) を参照。

### 主な機能

| 機能 | 説明 |
|------|------|
| リトライ | テスト毎またはグローバルに最大試行回数・バックオフ設定 |
| 並列実行 | `parallel: true` でWeb/Native/APIグループを並列実行 |
| 環境プロファイル | `profiles` で dev/staging/prod のURL・変数を切替 |
| 変数展開 | `${var}`, `${env.VAR}`, `${extract.name}` を URL・ヘッダー・ボディ内で展開 |
| APIチェーン | レスポンスから値抽出 → 後続テストで自動参照 |
| ベースライン比較 | スクリーンショットの差分検出（閾値設定可） |
| データプロバイダー | CSV/JSON からパラメータ化テスト |
| フック | before_all / after_all / before_each / after_each (Shell / HTTP / Wait / Log) |
| タグフィルター | `"(api OR web) AND !slow"` 形式の論理式 |
| レポート | JSON / HTML / JUnit XML / カスタムプラグイン |
| ネイティブ操作 | キー入力 / マウスクリック / ドラッグ / ホイール / ウィンドウリサイズ等 |

### ネイティブアプリ向けアクション

| アクション | 用途 |
|-----------|------|
| `key_press` / `key_down` / `key_up` | 単一キー入力 |
| `type_text` | 文字列入力（キーボードレイアウト非依存） |
| `hotkey` | 修飾キー付きショートカット (`ctrl+shift+p`) |
| `click` / `right_click` / `double_click` | マウスクリック |
| `mouse_move` / `drag` / `scroll` | マウス移動・ドラッグ・ホイール |
| `screenshot_window` / `screenshot_full` | スクリーンショット |
| `resize_window` / `move_window` / `maximize_window` 等 | ウィンドウ制御 |
| `focus_window` / `close_window` | ウィンドウ操作 |
| `shell` / `wait` / `wait_ms` / `log` | ユーティリティ |

## プロジェクト構造

```
crates/
  anneal-core/      コア（型定義、ランナー、レポーター、リトライ、フック、テンプレート、タグフィルター、ベースライン管理）
  anneal-e2e/       E2Eテスト（web: chromiumoxide、native: xcap + OS別入力API）
  anneal-api/       WebAPIテスト（reqwest、チェーン対応）
  anneal-static/    Rust静的解析（syn）
  anneal-generate/  テスト定義ファイル自動生成
  anneal-recorder/  操作レコーダー（rdev によるグローバルフック）
  anneal-cli/       CLIバイナリ（clap）
examples/           テスト定義ファイルのサンプル
design/             設計書 / ユーザマニュアル
```

## プラットフォーム対応

| OS | 入力シミュレーション | ウィンドウ操作 | 録画 | 必要な追加ツール |
|----|------------------|--------------|------|----------------|
| Windows | SendInput API 直接呼び出し | PowerShell + user32.dll | rdev (Win32 hooks) | なし |
| Linux | xdotool | xdotool | rdev (X11) | xdotool |
| macOS | osascript / cliclick | osascript | rdev (Quartz) | cliclick (任意) |

## 開発

```bash
cargo build                  # ビルド
cargo test                   # 全テスト実行
cargo test -p anneal-core    # コアクレートのみ
cargo build --release        # リリースビルド（実行ファイルにアイコン埋込）
```

## 変更履歴

バージョンごとの主な変更は [CHANGELOG.md](CHANGELOG.md) を参照してください。

## ライセンス

Copyright (c) 2026 yumewaka

本ソフトウェアは以下のいずれかのライセンスを選択して利用できます（デュアルライセンス）。

- Apache License, Version 2.0（[LICENSE-APACHE](LICENSE-APACHE)）
- MIT License（[LICENSE-MIT](LICENSE-MIT)）

アイコン（`anneal.ico`）も本体と同じライセンスで提供されます。

### 第三者ライセンス

依存クレートのライセンス表記は [THIRD-PARTY-LICENSES.html](THIRD-PARTY-LICENSES.html) にまとめています。実行ファイルを配布する際はこのファイルを同梱してください。

依存クレートを追加・更新した場合は、依存の検査と表記の再生成を行います（`cargo deny check` は CI でも実行しています）。

```bash
cargo install --locked cargo-deny
cargo install --locked cargo-about --features cli

cargo deny check                                                  # 脆弱性・ライセンス・取得元を検査（deny.toml）
cargo about generate about.hbs -o THIRD-PARTY-LICENSES.html       # 表記を再生成（about.toml）
```

なお、実行時に外部コマンドとして呼び出す Chromium / Chrome、xdotool、cliclick は同梱しておらず、本ソフトウェアのライセンスには含まれません。

### コントリビューション

明示的な別段の意思表示がない限り、本プロジェクトへ意図的に提出されたコントリビューションは、Apache-2.0 ライセンスの定義に従い、追加の条項や条件なしに上記のデュアルライセンスで提供されたものとみなします。
