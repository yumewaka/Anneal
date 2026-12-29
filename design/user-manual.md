---
title: "Anneal ユーザマニュアル"
subtitle: "アプリケーション自動テストフレームワーク"
date: "2026年12月29日"
version: "1.3.1"
lang: ja
toc: true
toc-depth: 3
geometry: "margin=2.5cm"
documentclass: article
fontsize: 11pt
mainfont: "Yu Gothic"
monofont: "Consolas"
header-includes:
  - \usepackage{fancyhdr}
  - \pagestyle{fancy}
  - \fancyhead[L]{Anneal ユーザマニュアル}
  - \fancyhead[R]{v1.3.1}
  - \fancyfoot[C]{\thepage}
---

\newpage

# 1. はじめに

## 1.1 本書について

本書は Anneal（アプリケーション自動テストフレームワーク）の導入から運用までを解説するユーザマニュアルです。

## 1.2 対象読者

- テスト自動化を担当するQAエンジニア
- CI/CDパイプラインにテストを組み込む開発者
- Rust製アプリケーションの品質管理担当者

## 1.3 本フレームワークでできること

| テスト種別 | 内容 |
|-----------|------|
| Web E2E テスト | ヘッドレスブラウザでページ操作・スクリーンショット・検証 |
| ネイティブアプリ E2E テスト | デスクトップアプリの起動・キー/マウス操作・ウィンドウ制御・キャプチャ |
| WebAPI テスト | HTTPリクエスト/レスポンス検証・リクエストチェーン |
| Rust 静的解析 | ソースコードの品質チェック（unwrap, unsafe, TODO等） |
| テスト自動生成 | ソースコード/設計書からテスト定義ファイルを自動生成 |
| 操作レコーディング | ターゲットアプリでの実操作を録画して YAML 化 |

\newpage

# 2. インストール

## 2.1 前提条件

- Rust ツールチェーン（rustup 経由で導入済みであること）
- Chrome または Chromium（Web E2Eテスト利用時）。自動で見つからない場合は、環境変数 `CHROME` に実行ファイルのパスを設定する。Microsoft Edge は自動検出しないため、使う場合も `CHROME` で指定する

## 2.2 ビルド手順

```
git clone <リポジトリURL>
cd Anneal
cargo build --release
```

ビルド完了後、`target/release/anneal` （Windows では `anneal.exe`）が生成されます。

## 2.3 動作確認

```
anneal --version
anneal --help
```

\newpage

# 3. クイックスタート

## 3.1 テスト定義ファイルの作成

`anneal.yaml` をプロジェクトルートに作成します。

```yaml
name: "初めてのテスト"

settings:
  output_dir: "./test-output"
  report_formats: [json, html]

api_tests:
  - name: "ヘルスチェック"
    base_url: "https://httpbin.org"
    request:
      method: GET
      path: "/get"
    expected:
      status: 200
```

## 3.2 テストの実行

```
anneal run --file anneal.yaml
```

実行結果が表示され、`test-output/` ディレクトリにレポートが生成されます。

## 3.3 レポートの確認

- `test-output/report.html` — ブラウザで開いて視覚的に確認
- `test-output/report.json` — プログラムからの参照用

\newpage

# 4. テスト定義ファイルの書き方

## 4.1 ファイル形式

YAML / TOML / JSON の3形式に対応しています。拡張子で自動判別されます。

| 拡張子 | 形式 |
|-------|------|
| `.yaml`, `.yml` | YAML |
| `.toml` | TOML |
| `.json` | JSON |

## 4.2 基本構造

```yaml
name: "テストスイート名"
description: "説明"

settings:
  output_dir: "./test-output"
  capture_screenshots: true
  default_timeout_secs: 30
  report_formats: [json, html, junit-xml]

web_tests: [...]
native_tests: [...]
api_tests: [...]
static_analysis: {...}
```

## 4.3 グローバル設定

| フィールド | 型 | デフォルト値 | 説明 |
|-----------|------|------------|------|
| `output_dir` | string | `./test-output` | 出力ディレクトリ |
| `capture_screenshots` | bool | `true` | スクリーンショット撮影 |
| `default_timeout_secs` | int | `30` | デフォルトタイムアウト(秒) |
| `parallel` | bool | `false` | テストの並列実行 |
| `max_concurrency` | int | `0`(無制限) | 最大同時実行数 |
| `stop_chain_on_failure` | bool | `false` | APIチェーン失敗時に中断 |
| `browser_args` | list | `[]` | ブラウザの追加の起動引数 |
| `report_formats` | list | `[json, html]` | レポート形式 |
| `variables` | map | `{}` | テスト内で使える変数 |
| `env_vars` | map | `{}` | 環境変数 |

`browser_args` には、Web E2E でブラウザに渡す起動引数をコマンドラインと同じ形で書きます（例: Docker コンテナ内で root として実行するときの `["--no-sandbox"]`）。

`capture_screenshots: true` のとき、スクリーンショットが撮れなかった場合の扱いは以下のとおりです。

| 撮影の種類 | 撮れなかった場合 |
|-----------|----------------|
| `screenshot` / `screenshot_window` / `screenshot_full` アクション | テストを FAIL にする |
| テスト開始時の自動撮影（ベースライン比較あり） | 比較できないため、テストを FAIL にする |
| テスト開始時の自動撮影（ベースライン比較なし） | 警告ログを出力してテストを続行する |

## 4.4 リトライ設定

テスト毎またはグローバルに設定可能です。

```yaml
settings:
  retry:
    max_attempts: 3       # 最大試行回数（1 = リトライなし）
    delay_ms: 1000        # リトライ間隔（ミリ秒）
    backoff_multiplier: 2.0  # バックオフ倍率
```

`max_attempts` に 0 を指定した場合は 1（リトライなし）として扱い、テストは必ず 1 回実行されます。

## 4.5 変数展開

テスト定義ファイル内で `${...}` 形式の変数を使用できます。

| 記法 | 解決先 | 例 |
|------|-------|-----|
| `${変数名}` | settings.variables | `${api_host}` |
| `${env.変数名}` | 環境変数 | `${env.API_KEY}` |
| `${extract.名前}` | APIレスポンスから抽出した値 | `${extract.token}` |

## 4.6 環境プロファイル

```yaml
profiles:
  staging:
    base_url: "https://staging-api.example.com"
    variables:
      api_host: "https://staging-api.example.com"
    env_vars:
      APP_ENV: staging
```

使用時: `anneal run --file tests.yaml --profile staging`

## 4.7 タグフィルター

各テストにタグを付与し、実行時にフィルタリングできます。

```yaml
api_tests:
  - name: "テスト1"
    tags: [api, smoke]
```

```
anneal run --file tests.yaml --tags "api AND !slow"
anneal run --file tests.yaml --tags "(web OR native) AND smoke"
```

対応演算子: `AND`, `OR`, `NOT`（`!`）、括弧

\newpage

# 5. Web E2E テスト

## 5.1 基本定義

```yaml
web_tests:
  - name: "トップページ確認"
    url: "https://example.com"
    headless: true
    wait_secs: 3
    tags: [web, smoke]
```

`headless: false` にすると、ブラウザの画面を表示して実行します（画面のない環境では起動に失敗します）。

`url` のページを開けない場合（接続できないなど）や、ブラウザを起動できない場合、そのテストは ERROR になります。実行全体は止まらず、ほかのテストは続けて実行されます。

## 5.2 アクション

テスト内で実行する操作を `actions` に記述します。

```yaml
    actions:
      - type: navigate
        url: "https://example.com/login"
      - type: type
        selector: "#username"
        text: "testuser"
      - type: type
        selector: "#password"
        text: "password123"
      - type: screenshot
        label: "form_filled"
      - type: click
        selector: "#login-btn"
      - type: wait
        secs: 2
      - type: execute
        script: "console.log('test')"
```

## 5.3 アサーション

ページの状態を検証する条件を `assertions` に記述します。

```yaml
    assertions:
      - type: title_contains
        expected: "Dashboard"
      - type: element_exists
        selector: ".welcome-message"
      - type: url_contains
        expected: "/dashboard"
```

\newpage

# 6. ネイティブアプリ E2E テスト

## 6.1 基本定義

```yaml
native_tests:
  - name: "アプリ起動確認"
    executable: "./target/release/my-app.exe"
    args: ["--test-mode"]
    launch_wait_secs: 5
    tags: [native, smoke]
```

`executable` のパスは定義ファイルからの相対パスとして自動解決されます。`${exe_path}` のような変数展開も可能です。

## 6.2 キーボード操作

```yaml
    actions:
      - type: type_text
        text: "Hello, world!"        # 文字列入力（レイアウト非依存）
      - type: key_press
        key: enter                   # 単一キー
      - type: hotkey
        keys: "ctrl+shift+p"         # 修飾キー付きショートカット
      - type: key_down
        key: shift                   # キー押下のみ
      - type: key_up
        key: shift                   # キーリリース
```

対応するキー名: `enter`, `tab`, `escape`, `backspace`, `delete`, `space`, `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown`, `f1`-`f12`, `ctrl`, `alt`, `shift`, `meta`/`win`, または1文字（`a`-`z`, `0`-`9`, 記号）。

## 6.3 マウス操作

```yaml
    actions:
      - type: click
        x: 100
        y: 200                       # ボタン省略時は左クリック
      - type: click
        x: 300
        y: 400
        button: right
      - type: double_click
        x: 100
        y: 200
      - type: drag
        from_x: 100
        from_y: 100
        to_x: 300
        to_y: 300
      - type: scroll
        delta: -3                    # 正=上、負=下
      - type: mouse_move
        x: 500
        y: 500
```

## 6.4 ウィンドウ操作

```yaml
    actions:
      - type: focus_window           # 対象ウィンドウにフォーカス
      - type: resize_window
        width: 1280
        height: 720
      - type: move_window
        x: 100
        y: 100
      - type: maximize_window
      - type: minimize_window
      - type: restore_window
      - type: close_window
```

## 6.5 スクリーンショット

```yaml
    actions:
      - type: screenshot_window
        label: "main_window"         # アプリウィンドウのみ
      - type: screenshot_full
        label: "full_screen"         # 画面全体
```

## 6.6 ユーティリティ

```yaml
    actions:
      - type: wait
        secs: 2                      # 秒単位の待機
      - type: wait_ms
        ms: 500                      # ミリ秒単位の待機
      - type: shell
        command: "echo hello"        # 外部コマンド実行
      - type: log
        message: "ステップ完了"        # ログ出力
```

## 6.7 自動フォーカス

キー入力やマウス操作を含むアクションは、実行前に対象ウィンドウへ自動的にフォーカスを移動します。Windows では `AttachThreadInput` + `SetForegroundWindow` を組み合わせ、フォアグラウンドロックを解除してから確実にフォーカスを取得します。

\newpage

# 7. WebAPI テスト

## 7.1 基本定義

```yaml
api_tests:
  - name: "ユーザー一覧取得"
    base_url: "https://api.example.com"
    tags: [api]
    request:
      method: GET
      path: "/api/v1/users"
      headers:
        Authorization: "Bearer ${extract.token}"
    expected:
      status: 200
      content_type: "application/json"
```

## 7.2 レスポンス検証

```yaml
    expected:
      status: 200                          # ステータスコード
      content_type: "application/json"     # Content-Type（部分一致）
      headers:                             # ヘッダー（完全一致）
        x-request-id: "abc"
      json_fields:                         # JSONフィールド（JSON Pointer指定）
        "/data/0/name": "テスト太郎"
      body: { "status": "ok" }             # ボディ全体一致
```

## 7.3 リクエストチェーン（値抽出）

前のテストのレスポンスから値を取り出し、後続テストで使用できます。

```yaml
api_tests:
  # Step 1: ログイン
  - name: "ログイン"
    request:
      method: POST
      path: "/auth/login"
      body: { username: "admin", password: "pass" }
    expected:
      status: 200
    extract:
      token: "/data/access_token"    # JSON Pointer で指定
      user_id: "/data/user_id"

  # Step 2: トークンを使ってリクエスト
  - name: "プロフィール取得"
    request:
      method: GET
      path: "/api/users/${extract.user_id}"
      headers:
        Authorization: "Bearer ${extract.token}"
    expected:
      status: 200
```

`stop_chain_on_failure: true` を設定すると、Step 1 が失敗した場合に Step 2 以降を自動的にスキップします。

## 7.4 データプロバイダー（パラメータ化テスト）

CSV/JSON ファイルからテストデータを読み込み、行ごとにテストを繰り返します。

```yaml
  - name: "エンドポイント疎通確認"
    data_provider:
      source: csv
      path: "./test-data/endpoints.csv"
    request:
      method: "${data.method}"
      path: "${data.path}"
    expected:
      status: 200
```

`endpoints.csv` の例:
```
method,path
GET,/api/users
GET,/api/items
POST,/api/orders
```

\newpage

# 8. 静的解析

## 8.1 基本定義

```yaml
static_analysis:
  patterns:
    - "src/**/*.rs"
    - "crates/*/src/**/*.rs"
  rules:
    - no-unwrap
    - todo-comments
    - unsafe-usage
```

## 8.2 組み込みルール

| ルール名 | 検出内容 | 重要度 |
|---------|---------|--------|
| `no-unwrap` | `.unwrap()` の使用 | Warning |
| `todo-comments` | TODO / FIXME コメント | Info |
| `unsafe-usage` | unsafe ブロック | Warning |

Error レベルの検出があるとテスト結果は Failed になります。

\newpage

# 9. フック

テストの前後に自動実行される処理を定義できます。

```yaml
hooks:
  before_all:           # スイート開始前に1回
    - type: shell
      command: "docker compose up -d"
    - type: log
      message: "テスト環境を起動しました"
  after_all:            # スイート終了後に1回
    - type: shell
      command: "docker compose down"
  before_each:          # 各テスト前に毎回
    - type: wait
      secs: 1
  after_each:           # 各テスト後に毎回
    - type: http_request
      method: POST
      url: "https://hooks.slack.com/services/xxx"
      body: { "text": "テスト完了" }
```

HTTPフックはレスポンスが非2xxの場合にエラーとなります。

\newpage

# 10. テスト定義の自動生成

## 10.1 概要

ソースコード、設計書、API仕様書からテスト定義ファイルを自動生成できます。

## 10.2 使い方

```
# 自動検出（プロジェクトを走査して最適な方法を選択）
anneal generate --auto --output-file tests.yaml

# Rustソースから（フレームワーク自動検出）
anneal generate --source ./src --output-file tests.yaml

# OpenAPI仕様から
anneal generate --openapi ./openapi.json --output-file tests.yaml

# Tauri設定から
anneal generate --tauri ./src-tauri --output-file tests.yaml

# HTMLから
anneal generate --html ./public --output-file tests.yaml

# 設計書から
anneal generate --doc ./docs/design.md --output-file tests.yaml

# 複数ソースの組み合わせ
anneal generate --source ./src --openapi ./openapi.json \
                 --doc ./docs/spec.md --output-file tests.yaml
```

## 10.3 自動検出モード

`--auto` フラグを指定すると、プロジェクトディレクトリを走査して以下を自動的に検出します。

1. `Cargo.toml` から Web フレームワーク（axum / actix-web / rocket）を検出
2. `openapi.json/yaml` を検索してエンドポイントを抽出
3. `tauri.conf.json` を検索してネイティブアプリテストを生成
4. `public/`, `templates/` 等のHTMLからフォーム/リンクを抽出
5. `docs/design.md` 等の設計書からテストシナリオを抽出

## 10.4 生成後のカスタマイズ

自動生成されたテスト定義は雛形です。以下を手動で調整してください:

- `base_url` を実際の環境に合わせる
- `expected` の検証条件を具体化する
- 認証情報（トークン、APIキー）を変数として設定する
- タグを整理してフィルタリングしやすくする

\newpage

# 11. 操作レコーディング

ターゲットアプリを起動し、実際のキー入力・マウス操作を OS グローバルフックで監視してテスト定義ファイル（YAML）に変換します。テスト定義をゼロから書く手間を削減できます。

## 11.1 使い方

```
# 基本（YAML 出力）
anneal record --executable ./target/release/my-app.exe \
              --output-file tests/recorded.yaml \
              --name "新規テスト"

# 起動引数付き
anneal record -e ./target/release/my-app.exe \
              --args "--mode test" \
              -o tests/recorded.yaml

# 拡張子で自動的に TOML / JSON 出力にも対応
anneal record -e ./app.exe -o recorded.toml
anneal record -e ./app.exe -o recorded.json
```

## 11.2 録画中のホットキー

| キー | 動作 |
|------|------|
| **F12** | スクリーンショットマーカー（`screenshot_window`）を挿入 |
| **Ctrl+Alt+Q** | 録画停止 + YAML 保存 |

## 11.3 自動変換のヒューリスティクス

| 入力パターン | 出力アクション |
|-------------|--------------|
| 連続する印字可能文字（500ms以内） | `type_text` に集約 |
| Ctrl/Alt/Meta + 任意キー | `hotkey`（例: `ctrl+shift+p`） |
| 単一の特殊キー（Enter, Tab, Esc等） | `key_press` |
| マウス左/右/中ボタン | `click` / `right_click` |
| ホイール上下 | `scroll` |
| 800ms以上の操作なし | `wait` または `wait_ms` を自動挿入 |

## 11.4 出力例

操作: アプリ起動 → Ctrl+Shift+P → "toggle theme" 入力 → Enter → F12

```yaml
name: Recorded Test
description: Auto-recorded by anneal recorder at 2026-04-30 12:34:56
settings:
  output_dir: ./test-output
  ...
native_tests:
  - name: Recorded Test - recorded
    executable: ./target/release/my-app.exe
    args: []
    launch_wait_secs: 5
    tags: [recorded]
    actions:
      - type: hotkey
        keys: ctrl+shift+p
      - type: type_text
        text: toggle theme
      - type: key_press
        key: enter
      - type: screenshot_window
        label: step_1
```

## 11.5 制約

- **アプリ内部の状態は取得不可** — 「設定タブが開いた」「テーマが変わった」等の意味的変化は記録されません。アサーション（検証条件）は手動で追記してください。
- **マウス座標は絶対座標** — ウィンドウサイズ・位置が変わると再現できません。可能な限りキーボードショートカット中心に操作することを推奨します。
- **macOS では権限が必要** — 「アクセシビリティ」「入力監視」を許可してください。
- **Linux は X11 のみ** — Wayland 環境では動作しません。

\newpage

# 12. CI/CD 連携

テストを実行するコマンド（`run` / `run-all` / `web` / `native` / `api` / `static`）は、FAIL または ERROR のテストが1件でもあると、レポートを出力したうえで終了コード 1 で終了します。全テストが成功（またはスキップ）なら終了コードは 0 です。CI ではこの終了コードでジョブの成否が決まります。

## 12.1 JUnit XML レポート

CI/CD パイプラインでテスト結果を認識させるには、JUnit XML 形式で出力します。

```yaml
settings:
  report_formats: [junit-xml]
```

## 12.2 GitLab CI 設定例

```yaml
test:
  stage: test
  script:
    - cargo build --release -p anneal-cli
    - ./target/release/anneal run --file tests.yaml
  artifacts:
    when: always
    reports:
      junit: test-output/report.xml
    paths:
      - test-output/
```

## 12.3 GitHub Actions 設定例

```yaml
- name: Run tests
  run: |
    cargo build --release -p anneal-cli
    ./target/release/anneal run --file tests.yaml

- name: Upload test report
  if: always()
  uses: actions/upload-artifact@v4
  with:
    name: test-report
    path: test-output/
```

\newpage

# 13. コマンドリファレンス

## 13.1 全サブコマンド一覧

| コマンド | 説明 |
|---------|------|
| `anneal run` | テスト定義ファイルからテストを実行 |
| `anneal dry-run` | テスト定義ファイルの検証のみ（実行しない） |
| `anneal watch` | ファイル変更を監視して自動再実行 |
| `anneal generate` | テスト定義ファイルを自動生成 |
| `anneal record` | アプリ操作を録画してテスト定義ファイルを生成 |
| `anneal run-all` | デフォルト設定ファイルを自動検出して実行 |
| `anneal web` | Web E2E テストを単発実行 |
| `anneal native` | ネイティブアプリテストを単発実行 |
| `anneal api` | WebAPI テストを単発実行 |
| `anneal static` | 静的解析を単発実行 |

## 13.2 グローバルオプション

| オプション | デフォルト | 説明 |
|-----------|----------|------|
| `-o, --output` | `./test-output` | 出力ディレクトリ |
| `-l, --log-level` | `info` | ログレベル (trace, debug, info, warn, error) |

## 13.3 run サブコマンド

```
anneal run --file <テスト定義ファイル> [オプション]
```

| オプション | 説明 |
|-----------|------|
| `-f, --file` | テスト定義ファイルパス（必須） |
| `-t, --tags` | タグフィルター式 |
| `-p, --profile` | 環境プロファイル名 |

## 13.4 generate サブコマンド

```
anneal generate [ソース指定] --output-file <出力ファイル>
```

| オプション | 説明 |
|-----------|------|
| `--source` | Rustソースディレクトリ |
| `--framework` | フレームワーク名 (axum, actix-web, rocket) |
| `--openapi` | OpenAPI/Swagger仕様ファイル |
| `--tauri` | Tauriプロジェクトディレクトリ |
| `--html` | HTMLディレクトリ |
| `--doc` | 設計書(Markdown)パス |
| `--auto` | 自動検出モード |
| `--base-url` | APIテストのベースURL（デフォルト: http://localhost:3000） |
| `--output-file` | 出力ファイルパス（デフォルト: generated-tests.yaml） |

## 13.5 record サブコマンド

```
anneal record --executable <実行ファイル> [オプション]
```

| オプション | デフォルト | 説明 |
|-----------|----------|------|
| `-e, --executable` | （必須） | テスト対象実行ファイル |
| `--args` | （空） | アプリ起動引数 |
| `-o, --output-file` | `recorded.yaml` | 出力ファイル（拡張子で形式自動判別） |
| `-n, --name` | `Recorded Test` | テスト名（YAML 内の `name` フィールド） |
| `--launch-wait` | `5` | 起動後の待機秒数（録画開始まで） |

\newpage

# 14. プラットフォーム対応

| OS | ネイティブ入力 | ウィンドウ操作 | 録画 | 必要な追加ツール |
|----|------------|--------------|------|----------------|
| Windows | SendInput API 直接呼出 | PowerShell + user32.dll | rdev (Win32 hooks) | なし |
| Linux | xdotool | xdotool | rdev (X11) | xdotool（要 `apt install xdotool`） |
| macOS | osascript / cliclick | osascript | rdev (Quartz) | cliclick（`brew install cliclick`、マウス操作用） |

テスト定義ファイル（YAML）は OS 間で変更不要で、同じファイルがそのまま動作します。

\newpage

# 15. トラブルシューティング

## 15.1 Web E2E テストが起動しない

**原因**: Chrome / Chromium が見つからない、またはコンテナ内で root として実行している

**対処**:
- Chrome をインストールするか、環境変数 `CHROME` に実行ファイルのパスを設定してください（Edge も `CHROME` で指定すれば使えます）
- Docker コンテナ内など root で実行する場合は、`settings.browser_args` に `--no-sandbox` を指定してください

## 15.2 スクリーンショットが真っ黒になる

**原因**: ヘッドレスモードでGPUレンダリングが無効

**対処**: `wait_secs` を増やしてページの描画完了を待つか、`headless: false` で確認してください。

## 15.3 APIテストで接続エラーが出る

**原因**: base_url が正しくない、またはサーバーが起動していない

**対処**: `before_all` フックでサーバー起動コマンドを実行し、`wait` で待機してから実行してください。

## 15.4 タグフィルターが効かない

**原因**: テスト定義にタグが設定されていない（空の tags リスト）

**対処**: タグ未設定のテストはフィルターにマッチしません。`tags: [api, smoke]` のように設定してください。

## 15.5 ベースライン比較で常に FAIL になる

**原因**: フォントレンダリングやタイムスタンプ表示等の微小差分

**対処**: `threshold` を適切に調整してください（例: `0.05` = 5% まで許容）。

## 15.6 ネイティブアプリにキー入力が届かない

**原因**: ターゲットアプリにフォーカスが当たっていない、またはアプリ側がキーボードショートカットを無視している

**対処**:
- アクション実行前に `focus_window` を明示的に挿入してみてください（自動フォーカスが働かない場合）
- アプリ側のキーバインド設定を確認してください
- メモ帳など他のアプリで `anneal record` 後の YAML を実行し、ツール側の動作確認を行ってください

## 15.7 実行ファイルが見つからない

**原因**: テスト定義ファイル内の `executable` が相対パスで、解決に失敗している

**対処**:
- `executable` は定義ファイルからの相対パスとして解決されます
- 絶対パスで指定する、または `${exe_path}` のように `settings.variables` で定義した変数を使用してください

## 15.8 macOS で録画が動作しない

**原因**: 「アクセシビリティ」「入力監視」の権限が許可されていない

**対処**: システム設定 → プライバシーとセキュリティ → アクセシビリティ / 入力監視 で `anneal` を許可してください。

\newpage

# 16. ライセンス

## 16.1 本ソフトウェアのライセンス

Copyright (c) 2026 yumewaka

Anneal は以下のいずれかのライセンスを選択して利用できます（デュアルライセンス）。

| ライセンス | 全文 |
|-----------|------|
| Apache License, Version 2.0 | リポジトリ直下の `LICENSE-APACHE` |
| MIT License | リポジトリ直下の `LICENSE-MIT` |

アイコン（`anneal.ico`）も本体と同じライセンスで提供されます。

## 16.2 第三者ライセンス

Anneal が利用している依存クレートのライセンス表記は、リポジトリ直下の `THIRD-PARTY-LICENSES.html` にまとめています。`anneal` 実行ファイルを他者へ配布する場合は、このファイルを同梱してください。

依存クレートを追加・更新した場合は、以下の手順で依存の検査と表記の再生成を行ってください。

```
cargo install --locked cargo-deny
cargo install --locked cargo-about --features cli

cargo deny check
cargo about generate about.hbs -o THIRD-PARTY-LICENSES.html
```

| コマンド | 内容 |
|---------|------|
| `cargo deny check` | `deny.toml` に従い、依存クレートの既知の脆弱性・許可リストにないライセンス・crates.io 以外からの取得を検出 |
| `cargo about generate` | `about.toml` の設定に従い第三者ライセンス表記を生成 |

## 16.3 外部ツール

以下は実行時に外部コマンド・外部プロセスとして利用するもので、Anneal には同梱されていません。各ツールのライセンスに従って別途導入してください。

| ツール | 用途 |
|-------|------|
| Chrome / Chromium | Web E2E テスト |
| xdotool | Linux でのネイティブ入力・ウィンドウ操作 |
| cliclick | macOS でのマウス操作 |
