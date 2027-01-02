# ADR-0003: 検証計画（局所試験 / aexlo / ae-a8n）

- Status: Accepted
- Date: 2025-01（Issue #1 基盤PR）
- 関連: ADR-0001, Issue #1, Issue #4（verify/ 実装）, `.github/workflows/core.yml`, `verify/README.md`

## 前提となる環境上の確定事実

1. **SDK入手経路**: 許諾済みSDKは `rebuildup/my-ae-sdk-storage` release `sdk`
   （`AfterEffectsSDK_25.6_61_{win,mac}.zip`）のみ。**SDK 26.5 は入手経路に存在しない**。
   → CI・検証は全て **SDK 25.6 整合**とする（旧PR #3 の SDK 26.5 要求は
   入手不可のため 25.6 整合で解消）。
2. **CIのSDK取得失敗とcompile失敗の分離**: secret `AE_SDK_DOWNLOAD_TOKEN` は
   無効化されておりSDK取得stepが失敗する。証跡: Ae_Stretch run `53090647126`
   で「SDK入手失敗（download stepの失敗）」と「コンパイル失敗」を分離確認済み。
   リリース（`sdk`）自体は存在し、入手失敗の原因は **token失効**。
   token更新は user 操作のみ可能。すなわち現行CIのbuild失敗はSDK・コード側の
   問題ではなく **環境（secret stale）に起因する NOT_RUN** であり、成功扱いしない。
3. **実機**: 作業環境は Linux x86_64（AE・macOS・Windowsホストなし、wine無し）。
   実SDK compile・実AE起動は本環境では不可能。
4. SDK本体・資格情報は絶対にcommitしない。

## 検証の3層と入口

### (a) 局所試験（SDK不要）— 実行可能

- 入口: `.github/workflows/core.yml`（push/PRで常時実行）および `mise run test:core`。
- 対象（Issue #4で `crates/` 追加後に有効化）:
  `cargo fmt --check` / `cargo clippy -- -D warnings` /
  `cargo test --workspace`（+ `--release`）。golden等価・契約・並行・失敗注入を含む。
- `crates/` が無い間は job を skip し（`hashFiles('crates/Cargo.toml')` 条件）、
  workflow自体は green を保つ。重量benchとaexlo比較は `workflow_dispatch` のみ。
- 本PR時点では `crates/` が存在しないため **skip が正しい状態**（成功とは別扱い）。

### (b) aexlo（ホスト外ロード・描画比較）— 条件付き NOT_RUN

- 入口: `verify/aexlo/`（Issue #4 でドライバ実装）。
  旧SHA版と候補版の `.aex`/`.plugin` を別プロセスでロードし同一入力描画を比較。
- 対象: 8/16/32bpc・余白stride・異原点・透過の固定入力。差分はraw dump主義。
- 実行環境: CI（windows-latest / macos-26 arm64）のみ。`workflow_dispatch`。
- 失敗分類: 未実装suite / stub / timeout を区別して報告する。
- **現在は NOT_RUN**: 実バイナリビルドに SDK が必要で、token失効により
  CIでSDK取得不可（前提2）。token更新後にCI実施。本環境では実行不可。

### (c) ae-a8n（実AE駆動）— NOT_RUN

- 入口: `verify/ae-a8n/`（Issue #4 で手順スクリプト整備）。
  実AEで旧版プロジェクトコピーを開き、値読戻し・変更・描画・固有条件確認。
- ホスト要件: AE導入済み macOS/Windows ホスト。本環境には存在しない → **NOT_RUN**。

## NOT_RUN 基準

- 「検証コード・入口が整備され、実行環境だけが欠けている」状態を NOT_RUN と呼ぶ。
- NOT_RUN は成功扱いしない。証跡には必ず (1) 入口のpath (2) 実行不可の理由
  （環境/秘密/実機のいずれか）(3) 実行可能になる条件 を記載する。
- 例: 実バイナリビルド→token更新後。実AE検証→AE入りホスト確保後。
  C++変更のcompile検証→token更新後のCI（それまでは「レビュー済み・未compile検証」）。

## build.yml（既存SDKビルドCI）の扱い

- 既存 `.github/workflows/build.yml` は維持する。SDK取得は stale secret を
  前提に失敗するため、現状は前提2の NOT_RUN として記録する。
- token更新手順（user操作）: `AE_SDK_DOWNLOAD_TOKEN` に
  `my-ae-sdk-storage` release `sdk` への読み取りtokenを設定し直す。
  CIがSDK 25.6 を取得し、Win/Macビルドがcompile検証として有効化される。
  本作業（サブエージェント）はtokenを操作しない。

## 旧PR #3 のC++修正とcompile検証の関係

旧PR #3 のうち採用した修正（PiPL version整合・CPU fallback guard）は本環境で
compile検証不可のため、**「レビュー済み・未compile検証」**として独立コミットで
折り込み、このADRとPR本文に明記する。compile検証はtoken更新後のbuild.yml CIで行う。
## runner 移行記録（macos-14 → macos-26）

- GitHub Actions の `macos-14` runner label は **2026-11-02 に retire 済み**。
  `build.yml` は `macos-26`（arm64）+ Xcode **26.6** pin に移行済み
  （移行commit: `3c8925b8be1d6c24ac9e0b63ea829dc4a81009a7`）。
- 情報源（2027-01-01 確認）:
  - https://github.com/actions/runner-images/issues/13518
  - https://github.com/actions/runner-images/issues/15456
- 本ADR・AGENTS.md・verify/README.md の runner 表記も `macos-26` に統一した。
