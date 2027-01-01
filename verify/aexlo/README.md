# verify/aexlo — ホスト外ロード・描画比較ドライバ（Issue #4 受入2）

旧SHA版と候補版の `.aex`（Windows）/ `.plugin`（macOS）を
[aexlo](https://github.com/potistudio/aexlo) で **別プロセス** でロードし、
同一入力・同一パラメータで描画して出力を比較するドライバ。

## 現在の状態: **NOT_RUN**

- 実行環境: Windows x64 / macOS arm64（aexlo の要件）。本環境（Linux x86_64）では実行不可。
- 比較対象の実バイナル（旧版・候補版）は AE SDK ビルドが必要で、
  `AE_SDK_DOWNLOAD_TOKEN` 失効中のため現状ビルド不可（ADR-0003）。
- 実行可能になる条件: (1) token 更新後に build.yml で旧SHA版・候補版をビルド、
  (2) `.github/workflows/verify.yml`（workflow_dispatch）を win/mac matrix で起動。

## 使い方

```sh
# 旧版（比較元 = Issue #4 記載の baseline ビルド）
aexlo-verify render --plugin old/LiteGlow.aex --case control_mixed --depth 8 \
  --golden ../../verify/golden --out old.control_mixed.d8.bin
# 候補版
aexlo-verify render --plugin new/LiteGlow.aex --case control_mixed --depth 8 \
  --golden ../../verify/golden --out new.control_mixed.d8.bin
# 比較（ポリシは Rust golden test と同一: 8/16bpp 完全一致, 32bpp 有限値 1e-6 相対,
# NaN ペイロードは比較しない）
aexlo-verify compare --old old.control_mixed.d8.bin --new new.control_mixed.d8.bin \
  --case control_mixed --depth 8 --width 48 --height 32 --stride 192
```

対象ケース: `verify/golden/manifest.json` の全ケース（tight stride のもの）× 深度
8/16/32。stride 余白ケースは aexlo の Layer が tight のため Rust 側テスト
（core/render-core/tests/props.rs）で検証する。

## 失敗分類

| exit code | 分類 | 判定方法 |
|---|---|---|
| 2 | usage error | 引数不正 |
| 3 | LOAD_FAILURE | ロード/GlobalSetup/ParamsSetup 失敗（未実装 suite・stub で代替された command を含む。aexlo のエラー種別をメッセージ先頭に付す） |
| 4 | RENDER_FAILURE | render コマンドがエラーステータスを返した |
| 5 | TIMEOUT | 呼び出し側の watchdog（CI step の `timeout-minutes`）で検出 |
| 6 | MISMATCH | 出力差分がポリシ超過（`compare` のみ） |

未実装 suite と stub の区別は、aexlo が報告するエラー詳細
（`LOAD_FAILURE: ...` に続く aexlo のメッセージ）を CI ログから読み分ける。
timeout はドライバ内では判定せず、CI 側の step タイムアウトで分類する。

## 依存

- aexlo crate（`aexlo = "0.3"`; API は aexlo の開発中バージョンに追従する前提。
  verify.yml の初回実行時に API 差分を確認・修正すること）。
