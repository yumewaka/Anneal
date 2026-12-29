# 変更履歴

このプロジェクトの主な変更を記録します。形式は [Keep a Changelog](https://keepachangelog.com/ja/1.1.0/) に、バージョン番号は [セマンティック バージョニング](https://semver.org/lang/ja/) に従います。

## 未リリース

### 互換性に影響する変更

- Web E2E で `url` のページを開けない（接続できないなど）とき、テストを ERROR にするようにした。これまではブラウザのエラーページが開いた状態で続行し、検証（assertions）がなければ PASS になっていた。

### 修正

- Web E2E で、ページを開けないときやブラウザを起動できないとき、実行全体がエラーで止まり、レポートも出力されなかった。該当する Web テストを ERROR として記録し、ほかのテストは続けて実行するようにした。

### 変更

- reqwest を 0.12 から 0.13 に更新し、chromiumoxide が使う 0.13 と 1 つにまとめた。TLS の実装は従来どおり native-tls（Windows: SChannel、Linux: OpenSSL）。

## 0.2.0 - 2026-12-29

### 互換性に影響する変更

- テストを実行するコマンド（`run` / `run-all` / `web` / `native` / `api` / `static`）は、FAIL または ERROR のテストが 1 件でもあると終了コード 1 で終了するようになった。これまでは常に 0 で終了していたため、CI でテストが失敗してもジョブは成功していた。
- テスト定義の `headless: false`（と `anneal web --no-headless`）が指定どおり画面を表示して実行するようになった。これまでは指定にかかわらず常にヘッドレスで実行されていた。画面のない環境で `headless: false` のテストを実行すると、ブラウザの起動に失敗する。
- Web E2E で Microsoft Edge を自動検出しないようにした。Edge を使う場合は、環境変数 `CHROME` に実行ファイルのパスを指定する。
- `report.json` の `started_at` は引き続き RFC 3339 形式だが、秒の小数部の末尾の 0 を省くようになった（桁数が変わることがある）。

### 修正

- Web E2E の `type` アクションで、入力欄にフォーカスがないと文字が入力されなかった。
- Web E2E で、新しい Chrome の通知を解析できないと受信が止まり、以後のページ操作がすべて失敗していた。
- Web E2E で、Web テストを含む anneal を同時に実行すると、後から起動したブラウザがすぐ終了してテストを始められなかった。
- Web E2E で、テスト中にブラウザが異常終了するとテストが終わらなくなることがあった。
- スクリーンショットが撮れなかったとき、エラーにならず PASS になっていた。撮影アクションの失敗と、ベースライン比較時の撮影失敗は FAIL にし、それ以外は警告ログを出すようにした。
- リトライ設定の `max_attempts` に 0 を指定するとパニックしていた。0 は 1（リトライなし）として扱う。
- Linux 向けに、最新の Rust（1.100 以降）でビルドできなかった（依存クレート xcap の更新で解消）。
- ユーザマニュアルで、ブラウザを指定する環境変数名を `CHROME_PATH` と誤記していた（正しくは `CHROME`）。
- ユーザマニュアルの `anneal generate` の例で、出力ファイルの指定を `--output` と誤記していた（正しくは `--output-file`。そのままではエラーになっていた）。

### 追加

- `settings.browser_args`: Web E2E でブラウザに渡す追加の起動引数（例: Docker コンテナ内で root 実行するときの `--no-sandbox`）。
- ライセンス表記: MIT OR Apache-2.0 のデュアルライセンス（`LICENSE-MIT` / `LICENSE-APACHE`）と、依存クレートの第三者ライセンス表記（`THIRD-PARTY-LICENSES.html`）。
- GitLab CI: fmt / clippy / テスト（Web E2E は実ブラウザ）/ 依存クレートの検査（`cargo deny`）。
- テスト: 31 件から 67 件に増加（API・Web E2E・静的解析・レコーダー・CLI・リトライ）。
- Web E2E のブラウザ終了処理の所要時間を debug ログに出力（`RUST_LOG=anneal_e2e=debug`）。

### 変更

- 依存クレートを更新し、既知の脆弱性・不健全なコード（openssl、serde_json、h2、tokio など）を解消した。
- 主な依存の更新・置き換え: chromiumoxide 0.7 → 0.9、xcap 0.0.14 → 0.11、serde_yaml → serde_norway、chrono → jiff。
- 実行ファイルの著作権表記を `Copyright (c) 2026 yumewaka. Licensed under MIT OR Apache-2.0.` にした。

### 内部の整理

- clippy の指摘をすべて解消し、cargo fmt で全体を整形した。
- 本番コードの `unwrap` をなくした（固定パターンの正規表現を `LazyLock` の static にまとめた）。
- anneal-cli の `main.rs`（1,211 行）を役割ごとのモジュールに分割した。
- 使われていない依存（enigo、syn）を削除し、`Cargo.lock` をリポジトリで管理するようにした。

## 0.1.0

- 初期版。
