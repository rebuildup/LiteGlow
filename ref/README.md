# ref/ — 旧実装参照ハーネス（Issue #4）

旧 CPU カーネル（`LiteGlow.cpp@a0a4d89`）を **verbatim** で保存し、AE ホスト
なしで golden 期待値の生成・性能比較（bench）に使う参照実装。

## 構成

| ファイル | 役割 |
|---|---|
| `extract_kernel.sh` | `git show a0a4d89:LiteGlow.cpp` からカーネル部を**行範囲でそのまま**抽出して `liteglow_kernel_extracted.inc` を（再）生成する |
| `liteglow_kernel_extracted.inc` | 生成物（コミット済み）。**手編集禁止**。`make -C ref check-extract` が baseline との一致を検証 |
| `sdk_types.h` | AE SDK 型・suite の最小 stub（後述の代替箇所一覧） |
| `harness.cpp` | golden 生成 main。固定入力 60 case-depth エントリ → raw dump + `verify/golden/manifest.json`。反復決定論性（ばらつき0）もここで確認 |
| `legacy_entry.cpp` | `ref_liteglow_render_frame`（Rust core と同一 C ABI）— criterion bench 用。製品にはリンクしない |
| `sha256.h` | manifest 用の SHA-256 実装（外部依存なし） |
| `Makefile` | `all` / `golden` / `check` / `check-extract` / `check-headers` / `determinism` / `clean` |

## AE stub による suite 代替箇所（網羅リスト）

`sdk_types.h` 内の各定義に `SUBSTITUTION:` コメントもある。旧実装が AE ホスト
に期待した機能と stub の実装の対応:

| 旧実装の依存 | 実AEの挙動 | stub の実装 | 影響 |
|---|---|---|---|
| `AEGP_SuiteHandler`（AcquireSuite 経由の suite 取得） | pica 経由で suite ポインタを取得 | 静的インスタンス `*Suite2::Stub()` を返す | 取得経路のみ差。関数の中身は下記 |
| `Iterate{8,16,Float}Suite2::iterate` | src/dst world の共通領域を順序不定で走査し `pix_fn(refcon, x, y, inP, outP)` を呼ぶ。`area==NULL` なら全共通画素。2/3番目の引数は progress 表示用 | 行優先で共通領域を走査する同一シグネチャのループ（`AE_STUB_ITERATE` マクロ）。progress 引数は無視 | 順序依存の書き込みがないため結果は等価（旧コードは per-pixel 完結） |
| `PF_WorldSuite2::PF_NewWorld(ref, w, h, clear, fmt, world)` | ホストが world を確保し `clear=TRUE` でゼロクリア | `calloc`（rowbytes は `width * px` の tight 行） | **重要**: `clear` は ds==1（Medium）経路の黒glow quirk の前提。tight 行である点は、カーネルが width 内しか読み書きしないため結果に影響しない |
| `PF_WorldSuite2::PF_DisposeWorld` | ホストが world を解放 | `free` | 等価 |
| `PF_WorldSuite2::PF_GetPixelFormat` | world の format を返す | stub `PF_EffectWorld.pix_fmt` フィールド（stub 専用追加） | 等価 |
| `AEFX_SuiteScoper<T>` | suite を Acquire しデストラクタで Release | 静的 suite を返す。Acquire/Release は no-op | 取得経路のみ差 |
| `SPBasicSuite::ReleaseSuite` | suite 参照を解放 | no-op | 旧実装はscoper加算で二重Releaseしていた（無害。spec 参照） |
| `ERR` / `ERR2` マクロ | `AEFX_SuiteHelper.h` の定義 | 同一制御フローになる「常に代入」版を定義 | 旧マクロは `err` 未設定時のみ代入だが、全呼び出し直後に `if (err)` を評価するため制御フローは同一 |
| `PF_COPY(src, dst, ...)` | ホストのコピーコマンド（PF_Cmd_COPY）で world 内容を複製 | 行毎 `memcpy`（`min(in_rb, out_rb)` を `min(in_h, out_h)` 行） | golden の early_passthrough ケースは stride 一致で運用しており余白解釈の差は出ない |
| `MIN` / `MAX` マクロ | SDK の比較マクロ | 同一セマンティクス（NaN は false 経路で伝播）を定義 | 等価 |
| `PF_Err` / `PF_Field` / `PF_Pixel*` / `PF_EffectWorld` / `A_long` 等の型定義 | SDK ヘッダ | 実SDKと同一の値（PF_Err_NONE=0, INTERNAL=512, UNRECOGNIZED=514, PF_Field_FRAME/UPPER/LOWER=0/1/2, PF_MAX_CHAN16=32768 など）を定義。`A_long` は Windows と同じ 32bit | 型幅・enum 値が同一のため数値挙動は等価 |
| `LiteGlow.h` のパラメータ範囲マクロ（`STRENGTH_MIN` 等） | 実ヘッダ | 同一値を stub 内に定義。`make -C ref check-headers` が baseline の `LiteGlow.h` と値の一致を検証 | 抽出物が参照する定数の drift を恒常検証 |

## 使い方

```sh
make -C ref               # harness ビルド (-O2 -ffp-contract=off)
make -C ref golden        # verify/golden/ を再生成
make -C ref check         # 再生成がコミット済み golden とバイト一致するか
make -C ref check-extract # 抽出物が baseline と verbatim 一致するか
make -C ref check-headers # stub の定数が baseline LiteGlow.h と一致するか
```

`-ffp-contract=off` は参照契約（横断裁定: GCC 既定の縮約はプラットフォームで
異なり、旧カーネル自身の 32bpp 出力を変え得る。プラットフォーム横断の
bit一致は旧実装の性質として保証外 — docs/render-core-contract.md §7）。
