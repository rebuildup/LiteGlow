# verify/ — 検証入口

Issue #4 で中身を実装済み。検証方針・NOT_RUN基準は
`docs/adr/ADR-0003-verification-plan.md` を、契約は
`docs/render-core-contract.md` を参照。

## レイアウト

| ディレクトリ | 用途 | 実装Issue | 現在の状態 |
|---|---|---|---|
| `golden/` | 固定入力と期待値（ref harness生成の raw dump + manifest.json、60 case-depth エントリ・sha256固定・反復ばらつき0） | #4 | **実装済み**。Rust側等価試験は `mise run test:core`、再現性は `make -C ref check` / CI core.yml |
| `aexlo/` | 旧SHA版と候補版の .aex/.plugin をホスト外ロード・描画比較するドライバ（render/compare + 失敗分類） | #4 | **実装済み・実行 NOT_RUN**（SDK token失効で実バイナリ作成不可。実行は verify.yml workflow_dispatch の win/mac matrix） |
| `ae-a8n/` | 実AE検証手順スクリプト（旧プロジェクトコピー・値読戻し・描画確認・経路記録確認） | #4 | **手順docs実装済み・実行 NOT_RUN**（AE入りホストが必要） |
| `bench/` | criterion 系 bench（kernel: Rust FFI vs 旧実装ref FFI）と実測結果（`results_<date>.json`） | #4 | **実装済み**（`crates/render-ffi/benches/kernel.rs`）。重量benchは verify.yml workflow_dispatch のみ |

## 運用ルール

- 期待値生成は ref harness のリリースビルドで行い、manifestにSHA・深度・条件・生成コマンドを記録する。
- 判定は raw dump 主義（PNGのみで高深度を判定しない）。
- 失敗分類（未実装suite / stub / timeout）を区別して報告する。
- NOT_RUN は成功扱いしない。入口のpath・実行不可の理由・実行可能になる条件を証跡に残す。
