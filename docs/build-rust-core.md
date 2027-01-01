# Rust 描画コアのビルド・リンク手順（Issue #4）

LiteGlow の CPU 描画パイプライン（BrightPass → 4-pass Blur → Blend）は
Rust 実装（`core/`）に移行済み。ホスト層（`LiteGlow.cpp`）は C ABI
（`LiteGlowRenderFFI.h`）経由で `liteglow_render_frame` を呼び出す。
本環境（Linux x86_64・AE SDK なし）では実SDK compile ができないため、
本ドキュメントとビルド定義の変更は **「レビュー済み・未compile検証」**。
compile検証は SDK token 更新後の `build.yml` CI（win/mac）で行う。

## 前提

- `cargo`（Rust stable）が PATH 上にあること。
- ワークスペース: `core/Cargo.toml`（members: render-core / render-ffi / ref-ffi）。
- 出力物: `core/target/release/` の staticlib
  - Windows: `render_ffi.lib`（`cargo build --release` が `render-ffi` の
    `crate-type = ["cdylib","staticlib","rlib"]` から生成）
  - macOS: `librender_ffi.a`

## 共通のビルド

```sh
cargo build --release --manifest-path core/Cargo.toml
```

深度（8/16/32bpp）は単一バイナリで処理するため、設定によらず1回のビルドでよい。

## Windows（Win/LiteGlow.vcxproj）

- `PreBuildEvent` で `cargo build --release --manifest-path ..\core\Cargo.toml`
  を実行（プロジェクトからの相対パス。MSBuildはプロジェクト格納フォルダ基準）。
- リンカ入力: `AdditionalDependencies` に `render_ffi.lib` を追加。
- ライブラリ検索パス: `AdditionalLibraryDirectories` に `..\core\target\release`
  を追加。
- 手動ビルドする場合:
  ```powershell
  cargo build --release --manifest-path core\Cargo.toml
  msbuild Win\LiteGlow.sln /p:Configuration=Release /p:Platform=x64
  ```

## macOS（Mac/LiteGlow.xcodeproj/project.pbxproj）

- ターゲット `LiteGlow` の先頭に shell script build phase
  `Build Rust Render Core`（`cargo build --release --manifest-path
  "$(PROJECT_DIR)/../core/Cargo.toml"`）を追加。
- Debug/Release 両設定の `OTHER_LDFLAGS` に
  `$(PROJECT_DIR)/../core/target/release/librender_ffi.a` を追加。
- 手動ビルドする場合:
  ```sh
  cargo build --release --manifest-path core/Cargo.toml
  xcodebuild -project Mac/LiteGlow.xcodeproj -target LiteGlow -configuration Release build
  ```
- 注意: Rust staticlib は libc++ と共存可能だが、`DEAD_CODE_STRIPPING=YES`
  の影響でシンボルが落とされないよう、必要に応じて
  `-Wl,-force_load,.../librender_ffi.a` への切り替えを検討する
  （未compile検証のため、最初のCIビルドで確認する）。

## CI（build.yml）での扱い

- 既存 `build.yml` の SDK ビルドジョブは `AE_SDK_DOWNLOAD_TOKEN` 失効中のため
  現在 NOT_RUN（ADR-0003）。token 更新後に、SDK ダウンロード step の前に
  Rust ビルド step（上記 `cargo build --release`）を追加する必要がある。
  本PRでは Win/Mac の定義ファイル側にのみ組み込み済み。

## 検証（SDK 不要・ローカル）

```sh
mise run test:core   # fmt / clippy -D warnings / cargo test (debug/release)
make -C ref golden   # golden 再生成（verify/golden/ とバイト一致確認は make -C ref check）
```
