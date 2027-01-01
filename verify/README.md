# verify/ — 検証入口（雛形）

Issue #1 では入口の雛形のみ整備する。中身は Issue #4/#6 で実装する。
検証方針・NOT_RUN基準は `docs/adr/0003-verification-plan.md` を参照。

## レイアウト

| ディレクトリ | 用途 | 実装Issue | 現在の状態 |
|---|---|---|---|
| `golden/` | 固定入力と期待値（ref harness生成の raw dump + manifest.json） | #4 | 雛形（空） |
| `aexlo/` | 旧SHA版と候補版の .aex/.plugin をホスト外ロード・描画比較するドライバ | #6 | 雛形（空）。実行は CI (win/mac) のみ。現在 NOT_RUN（SDK token失効） |
| `ae-a8n/` | 実AE検証手順スクリプト（旧プロジェクトコピー・値読戻し・描画確認） | #6 | 雛形（空）。AE入りホストが必要なため本環境では NOT_RUN |
| `bench/` | criterion 系 bench と実測結果の保存（`bench/results-<date>.json`） | #4 | 雛形（空） |

## 運用ルール

- 期待値生成は ref harness のリリースビルドで行い、manifestにSHA・深度・条件・生成コマンドを記録する。
- 判定は raw dump 主義（PNGのみで高深度を判定しない）。
- 失敗分類（未実装suite / stub / timeout）を区別して報告する。
- NOT_RUN は成功扱いしない。入口のpath・実行不可の理由・実行可能になる条件を証跡に残す。
