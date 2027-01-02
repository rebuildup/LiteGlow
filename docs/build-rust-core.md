# Rust 描画コアのビルド・リンク手順（Win / Mac）

- Status: Accepted（Issue #4）
- 重要: 本環境（Linux x86_64・AE SDK無し）では **実SDKでのC++ compile検証は実施
  できない**。本ドキュメントと Win/Mac ビルド定義の変更は **「レビュー済み・
  未compile検証」** とする（ADR-0003 §NOT_RUN）。token更新後のCI compile検証で
  確定させる。
- Rust側（`crates/` workspace）は SDK 不要で `cargo fmt/clippy/test` 全greenを
  本ブランチで実施済み（PR本文の証跡参照）。

## 構成

| 層 | 場所 | 内容 |
|---|---|---|
| 純粋コア | `crates/render-core` | BrightPass/Blur/Blend カーネル。AE型に非依存 |
| C ABI | `crates/render-ffi` | `liteglow_render_frame`。staticlib `render_ffi`。バッファ検査・catch_unwind・AcStatus |
| 参照harness | `ref/` + `crates/ref-ffi` | 旧カーネルのverbatim抽出（cc -ffp-contract=off -O2）。bench・golden用で製品にはリンクしない |
| ホスト層 | `LiteGlow.cpp` + `LiteGlowRenderFFI.h` | SDK呼出・world寿命・パラメータ単位変換・深度マップを残し、描画をFFIへ委譲 |

## Windows（`Win/LiteGlow.vcxproj`）

1. **PreBuildEvent**（全構成に追加済み）:
   ```
   cargo build --release --manifest-path ..\crates\Cargo.toml
   ```
   → `crates\target\release\render_ffi.lib` を生成。
2. **Link**: `AdditionalDependencies` に `render_ffi.lib`、
   `AdditionalLibraryDirectories` に `..\crates\target\release` を追加済み。
3. 手動ビルド:
   ```powershell
   cargo build --release --manifest-path crates\Cargo.toml
   msbuild Win\LiteGlow.sln /p:Configuration=Release /p:Platform=x64
   ```
4. リンク時に未解決シンボル（`__std_*` 等の CRT 関数）が出た場合は
   `cargo build --release -p render-ffi -- --print native-static-libs` の出力に
   従って追加のシステムlibを `AdditionalDependencies` に足すこと
   （実compile検証時に確定させる項目として記録）。

### Windows ARM64（手順の明記。本PRでは PiPL/構成は変更しない）

現行PiPLは `CodeWin64X86` のみを登録しており、本PRは既存契約を変更しない。
ARM64 対応を追加する場合は次の手順で行う（別IssueでPiPL変更とセットにする）:

1. `rustup target add aarch64-pc-windows-msvc`
2. `cargo build --release -p render-ffi --target aarch64-pc-windows-msvc`
   → `crates\target\aarch64-pc-windows-msvc\release\render_ffi.lib`
3. vcxproj に `ARM64` プラットフォーム構成を追加し、
   `AdditionalLibraryDirectories` を `..\crates\target\aarch64-pc-windows-msvc\release`
   に向ける（構成ごとの lib パス分離）。
4. PiPL に ARM64 用 code resource（`CodeWin64ARM64` 相当）を追加する。

## macOS（`.config/xcodegen.json` / XcodeGen）

旧プロジェクトは universal（`ARCHS: "arm64 x86_64"`）のため、Rust staticlib も
双arch をビルドして `lipo` で universal 化する:

1. **preBuildScripts**（`LiteGlow` target、`.config/xcodegen.json`）は
   `scripts/build_rust_core.sh` を呼ぶ。同スクリプトが
   `aarch64-apple-darwin` / `x86_64-apple-darwin` の両 target を build し、
   `lipo` で `crates/target/universal/release/librender_ffi.a` に統合する。
2. **OTHER_LDFLAGS** に `$(SRCROOT)/crates/target/universal/release/librender_ffi.a`
   を指定済み。
3. 要件: `rustup target add aarch64-apple-darwin x86_64-apple-darwin`。
4. 生成物 `crates/target/` は `.gitignore` 済み。
5. XcodeGen spec は `.config/xcodegen.json` が source of truth。変更したら
   `scripts/ae-macos.sh generate`（xcodegen）で `.xcodeproj` を再生成すること。
   旧 `Mac/LiteGlow.xcodeproj` は tracked 対象から外した（CI は SDK
   `Template/` 側のプロジェクトを使う。Ae_MultiSlicer と同じ構成）。

## CI（build.yml）での扱い

- 既存 `build.yml` の SDK ビルドジョブは `AE_SDK_DOWNLOAD_TOKEN` 失効中のため
  現在 NOT_RUN（ADR-0003）。token 更新後に、SDK ダウンロード step の前に
  Rust ビルド step（上記）を追加する。本PRでは定義ファイル側にのみ組み込み済み。

## 検証（SDK 不要・ローカル）

```sh
mise run test:core   # fmt / clippy -D warnings / cargo test (debug/release)
mise run test:golden  # ref harness verbatim 抽出検証 + golden 再現性
```
