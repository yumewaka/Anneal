# Anneal

Rust製アプリケーション自動テストフレームワーク。

## ビルド・テスト

```bash
cargo build                   # ビルド
cargo test                    # 全テスト実行
cargo test -p anneal-core     # コアクレートのみ
cargo build --release         # リリースビルド（実行ファイルにアイコン埋込）
```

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
examples/           テスト定義ファイルのサンプル（YAML/TOML/JSON）
design/             設計書 / ユーザマニュアル
```

## CLIサブコマンド

- `anneal run --file tests.yaml` — 定義ファイルから実行
- `anneal run --file tests.yaml --profile staging --tags "api AND !slow"` — プロファイル+タグ付き
- `anneal dry-run --file tests.yaml` — 検証のみ
- `anneal watch --file tests.yaml --dir src/` — 変更監視+自動再実行
- `anneal run-all` — anneal.yaml/toml/json を自動検出して実行
- `anneal generate --auto --output-file tests.yaml` — ソース/設計書からテスト定義を自動生成
- `anneal record -e ./app.exe -o recorded.yaml` — 操作レコーディング（F12でスクショ、Ctrl+Alt+Qで停止）
- `anneal web/native/api/static` — 単発テスト

## 設定ファイルフォーマット

YAML / TOML / JSON の3形式に対応。拡張子で自動判別。

## プラットフォーム対応

ネイティブE2Eのキー/マウス入力は OS 別に実装を切替:
- Windows: `SendInput` API 直接呼び出し
- Linux: `xdotool`（要インストール）
- macOS: `osascript` / `cliclick`（要インストール）

操作レコーダーは全OSで `rdev` によるグローバルフック。

## 注意事項

- テスト定義の `tag_filter` は `String` 型（式: `"api AND !slow"`）
- API テストは定義順に逐次実行（`extract` による値チェーンのため）
- `parallel: true` は Web/Native/API のグループ間を並列化。グループ内は逐次
- ネイティブテストの `executable` パスは定義ファイルからの相対パスとして解決される
- ネイティブテストの `executable`、`args`、`url` は `${var}` 変数展開に対応
- キー入力アクション実行前に対象ウィンドウへ自動フォーカス
