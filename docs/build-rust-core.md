# Rust 描画コアのビルド・リンク手順（Win / Mac）

- Status: Accepted（Issue #4）
- 重要: 本環境（Linux x86_64・AE SDK無し）では **実SDKでのC++ compile検証は実施
  できない**。本ドキュメントと Win/Mac ビルド定義の変更は **「レビュー済み・
  未compile検証」** とする（ADR-0003 §NOT_RUN）。token更新後のCI compile検証で
  確定させる。
- Rust側（`core/` workspace）は SDK 不要で `cargo fmt/clippy/test` 全greenを
  本ブランチで実施済み（PR本文の証跡参照）。

## 構成

| 層 | 場所 | 内容 |
|---|---|---|
| 純粋コア | `core/render-core` | BrightPass/Blur/Blend カーネル。AE型に非依存 |
| C ABI | `core/render-ffi` | `liteglow_render_frame`。staticlib `render_ffi`。バッファ検査・catch_unwind・AcStatus |
| 参照harness | `ref/` + `core/ref-ffi` | 旧カーネルのverbatim抽出（cc -ffp-contract=off -O2）。bench・golden用で製品にはリンクしない |
| ホスト層 | `LiteGlow.cpp` + `LiteGlowRenderFFI.h` | SDK呼出・world寿命・パラメータ単位変換・深度マップを残し、描画をFFIへ委譲 |

## Windows（`Win/LiteGlow.vcxproj`）

1. **PreBuildEvent**（全構成に追加済み）:
   ```
   cargo build --release --manifest-path ..\core\Cargo.toml
   ```
   → `core\target\release\render_ffi.lib` を生成。
2. **Link**: `AdditionalDependencies` に `render_ffi.lib`、
   `AdditionalLibraryDirectories` に `..\core\target\release` を追加済み。
3. 手動ビルド:
   ```powershell
   cargo build --release --manifest-path core\Cargo.toml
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
   → `core\target\aarch64-pc-windows-msvc\release\render_ffi.lib`
3. vcxproj に `ARM64` プラットフォーム構成を追加し、
   `AdditionalLibraryDirectories` を `..\core\target\aarch64-pc-windows-msvc\release`
   に向ける（構成ごとの lib パス分離）。
4. PiPL に ARM64 用 code resource（`CodeWin64ARM64` 相当）を追加する。

## macOS（`project.yml` / XcodeGen、レガシー `Mac/LiteGlow.xcodeproj` は鏡像）

旧プロジェクトは universal（`ARCHS: "arm64 x86_64"`）のため、Rust staticlib も
双arch をビルドして `lipo` で universal 化する:

1. **preBuildScripts**（`LiteGlow` target に追加済み）:
   ```sh
   set -e
   cd "$SRCROOT/core"
   cargo build --release -p render-ffi --target aarch64-apple-darwin
   cargo build --release -p render-ffi --target x86_64-apple-darwin
   mkdir -p build/core
   lipo -create \
     target/aarch64-apple-darwin/release/librender_ffi.a \
     target/x86_64-apple-darwin/release/librender_ffi.a \
     -output build/core/librender_ffi.a
   ```
2. **OTHER_LDFLAGS** に `$(SRCROOT)/core/build/core/librender_ffi.a` を追加済み。
3. 要件: `rustup target add aarch64-apple-darwin x86_64-apple-darwin`。
4. 生成物 `core/build/`・`core/target/` は `.gitignore` 済み。
5. XcodeGen 出力は source of truth ではない。`project.yml` を変更したら
   `scripts/ae-macos.sh generate`（xcodegen）で `.xcodeproj` を再生成すること。
   レガシー `Mac/LiteGlow.xcodeproj` にも同じ内容の build phase / OTHER_LDFLAGS
   を鏡像として反映済み（本PRでは mac 上での再生成ができないため手編集。
   compile検証時に xcodegen 再生成との差分を確認すること）。

## CI（build.yml）での扱い

- 既存 `build.yml` の SDK ビルドジョブは `AE_SDK_DOWNLOAD_TOKEN` 失効中のため
  現在 NOT_RUN（ADR-0003）。token 更新後に、SDK ダウンロード step の前に
  Rust ビルド step（上記）を追加する。本PRでは定義ファイル側にのみ組み込み済み。

## 検証（SDK 不要・ローカル）

```sh
mise run test:core   # fmt / clippy -D warnings / cargo test (debug/release)
mise run test:golden  # ref harness verbatim 抽出検証 + golden 再現性
```
