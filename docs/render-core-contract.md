# LiteGlow 描画コア契約（render-core contract）

- Status: Accepted（Issue #4 実装PR）
- 比較元（旧実装）: `LiteGlow.cpp@a0a4d89`（Issue #4 記載の調査時点 master）
- 抽出元: `LiteGlow.cpp` / `LiteGlow.h` / `LiteGlowPiPL.r` / `LiteGlow_Strings.cpp` /
  `Win/LiteGlow.vcxproj` / 旧 Mac Xcode プロジェクト
- 機械可読な抽出記録: `crates/render-core/tests/support/contract.json`（`crates/render-core/tests/contract.rs`
  が `crates/render-core/src/params.rs` と突合し、変更を検出する）

## 1. 登録契約（PiPL・PluginDataEntryFunction2）

| 項目 | 値 | 変更可否 |
|---|---|---|
| 登録名 | `LiteGlow` | 固定 |
| Match name | `361do LiteGlow` | 固定（既存AEPの参照識別子） |
| Category | `361do_plugins` | 固定 |
| Entry point | `EffectMain` | 固定 |
| Support URL | `https://github.com/rebuildup/Ae_LiteGlow` | 固定 |
| PiPL resource | 16000 | 固定 |
| Effect version | 557057 = `PF_VERSION(1,1,0,PF_Stage_DEVELOP,1)`（1.1.0。旧1.0.0=524289からrelease PRでbump） | version番号はrelease毎に更新。PiPL登録名・match name・パラメータ不変 |
| Global OutFlags | `0x02000400` | 固定 |
| Global OutFlags2 | `0x0A001400` | 固定 |

## 2. パラメータ契約（ParamsSetup・保存値）

パラメータ順序・disk ID・型・既定値・範囲はすべて固定。disk ID は既存AEPの
保存データのキーであり、絶対に変更しない。

| # | 内部名 | UI名 | 型 | 範囲/選択肢 | 既定 | disk ID |
|---|---|---|---|---|---|---|
| 0 | LITEGLOW_INPUT | (入力レイヤ) | layer | — | — | — |
| 1 | LITEGLOW_STRENGTH | Strength | float slider (INTEGER) | 0..2000 | 800 | 1 |
| 2 | LITEGLOW_RADIUS | Radius | float slider (INTEGER) | 1..50 | 10 | 2 |
| 3 | LITEGLOW_THRESHOLD | Threshold | float slider (INTEGER) | 0..255 | 80 | 3 |
| 4 | LITEGLOW_QUALITY | Quality | popup | Low/Medium/High | Medium(2) | 4 |
| 5 | LITEGLOW_BLOOM_INTENSITY | Bloom Intensity | float slider (INTEGER) | 0..400 | 150 | 5 |
| 6 | LITEGLOW_KNEE | Threshold Softness | float slider (INTEGER) | 0..100 | 10 | 6 |
| 7 | LITEGLOW_BLEND_MODE | Blend Mode | popup | Screen/Add/Normal | Screen(1) | 7 |
| 8 | LITEGLOW_TINT_COLOR | Tint Color | color | PF_ADD_COLOR 0..255域 | (255,255,255) | 8 |

## 3. 深度対応

| 深度 | PF_PixelFormat | core上の表現 |
|---|---|---|
| 8bpp | `PF_PixelFormat_ARGB32` | u8x4 |
| 16bpp | `PF_PixelFormat_ARGB64` | u16x4（0..32768 = PF_MAX_CHAN16） |
| 32bpp | `PF_PixelFormat_ARGB128` | f32x4（1.0=白） |

チャネルは「論理4ch premultiplied」。物理メモリ順は AE ネイティブ
（`PF_Pixel` = {alpha, red, green, blue} = ARGB byte順）をそのまま渡す。
FFI境界でスウィズル・変換・コピーは行わない（zero-copy・bit互換）。
（ SUPERVISION初版の「BGRA」表記は廃止。本実装は最初からAEネイティブ順
パススルーであり、swizzle前提の箇所はない。）

## 4. 描画経路

- **CPU経路**（本IssueでRust化）: `Render` / `SmartRender(CPU)` →
  `ProcessWorlds` → `liteglow_render_frame`（Rust core）。
  パイプライン: BrightPass（soft knee）→ 4-pass box blur（H,V,H,V）→
  Screen blend（tint付き）。旧カーネルコードは `LiteGlow.cpp` から削除済みで、
  生産実装はRust側に一元化。旧実装は `ref/` に verbatim で保存
  （`make -C ref check-extract` が baseline との一致を検証）。
- **GPU経路**（変更なし）: `SmartRenderGPU` → DirectX 12 HLSL
  （`LiteGlow{BrightPass,BlurH,BlurV,Blend}Kernel.hlsl`）。
  GPU経路は本Issueの対象外。CPU実行をGPU合格に数えない。
- **経路記録**: coreは `AcTrace`（downsample/radius/early-out等）を返し、
  ホストは `LiteGlow_GetLastRenderPath()`（1=classic CPU, 2=smart CPU,
  3=smart GPU）をエクスポートする。テスト・ae-a8n手順で使用。

## 5. 継承する既知の旧挙動（**修正しない**。期待値変更は別Issue）

これらは golden（`verify/golden/`）と contract.json の
`known_legacy_behaviors_preserved` で固定されている。

1. Quality popup は 1 基点（1=Low, 2=Medium, 3=High）だが、添字を
   0..2 に clamp して `kQualityToDownsample` {4,2,1} を引くため、
   **Low(popup1)→ds=2、Medium(popup2)→ds=1**。
   High(popup3) は下記2によりカーネルに到達しない。popup値 0 は検証を
   通過し table[0]=4 を選ぶ（UIからは到達不能。quality_zero goldenケースで固定）。
2. `ValidateSettings` は `quality >= 3` を拒否するため、**Quality=High は
   描画エラー（PF_Err_UNRECOGNIZED_PARAM_TYPE=514）となり何も描画しない**。
3. ds==1（Medium のみ。High は2項により描画されない）では BrightPass の
   iterate source が出力world（クリア済み）自体のため glow が全面黒になり、
   出力は実質入力のコピー（float往復の丸めで±1）。
4. CPUの Blend は `blendMode` を無視し常に Screen。Add/Normal 選択時も
   Screen の出力になる。
5. `BlendScreen8/16` の `(A_u_char)/(A_u_short)` への cast は結果が型範囲を
   超えると UB（x86-64では下位byteに wrap）。Rust core は同一挙動を再現
   （`cast_u8/cast_u16`）。wrap反例: goldenケース `wrap_cast`（広面積明部
   +strength 2000 +bloom 400）で d8 の wrap（例: 入力232→出力22、
   明部4173チャネル wrap）と d32 のハードクリップ（1.0に4608チャネル）を
   固定。**d16のwrapは本パイプラインでは構成上到達不能**（glow≤1.0・
   strength項≤2.0 で screen≤2.0、wrapには screen≥2.0 かつ ir==0 が必要だが
   暗点のblurは必ず1.0未満になるため）。`wrap_cast_pins_legacy_cast_wrap`
   テストがこの不変条件を固定する。
6. フィールド描画時は垂直半径を半分、PAR（0.1<par<10）は水平半径を補正。

## 6. C ABI（`LiteGlowRenderFFI.h` = `crates/render-core/src/abi.rs`）

```
AcStatus liteglow_render_frame(const AcParams*, const AcBuffer*,
                               AcBuffer*, AcStatus* err);
```

- `AcStatus`: Ok=0, NullArgument=1, InvalidGeometry=2, BufferTooSmall=3,
  UnsupportedDepth=4, Misaligned=5, Aliased=6, Overflow=7, Panic=8, Internal=9。
- `AcBuffer`: `{ptr, {width, height, row_bytes}, depth}`。検査:
  null / 幅高さ0 / `row_bytes < width*px` / 総サイズのoverflow /
  ptr・行stride の深度別アライメント（8bpp:1, 16bpp:2, 32bpp:4）/ 入出力同一
  （別名）検出 / 入出力深度一致。
- panic は FFI 境界で `catch_unwind` により捕捉され `AcStatus_Panic`
  （unwind させない・abort しない）。
- グローバル可変状態・フレーム間状態共有なし。並行実行は
  `crates/render-core/tests/concurrency.rs` が検証。
- `AcParams` は旧 kernel が消費した生値（`LiteGlowSettings` 相当）。
  単位変換（tint 0..65535→0..1）はホスト側。`strength/2000` 等の
  kernel内正規化は core 内部で旧実装と同一順序で実施。
- `AcParams.trace`（null可）に `AcTrace`（選択経路の記録）を返す。
  共通骨格に対する製品固有拡張であり、根拠は ADR-0004。
- 未知の PF_PixelFormat は旧実装と同じく「出力に触れず成功」。

### ホストブリッジの無害な逸脱（記録）

旧 `ProcessWorlds` は cleanup で `pica_basicP->ReleaseSuite(kPFWorldSuite, ...)`
を明示的に呼んでいたが、`AEFX_SuiteScoper` のデストラクタも同じ suite を
解放するため、旧実装は実際には **二重 ReleaseSuite** していた。新しい
ホストブリッジは scoper にのみ解放させている（単一解放）。suite の
参照カウンタの二重減算は AE ホストで無害（idempotent）であり、描画出力に
影響しない。この逸脱を意図的に維持する（旧挙動の再現対象外・修正は不要）。

## 7. 等価性検証（`verify/golden/`）

- 固定入力: 上記固有条件（暗部・閾値前後・孤立輝点・半透明・HDR+NaN/Inf・
  大半径・非正方画素・フィールド・最大strength・blendMode quirk・
  stride余白・原点オフセット・tiny frame・early copy）× 深度 8/16/32、
  計60エントリ。raw dump + sha256。
- 旧実装は verbatim extract（`ref/liteglow_kernel_extracted.inc`）を
  g++ -O2 **-ffp-contract=off 固定**（非縮約を参照契約とする。GCCの既定の
  縮約挙動はプラットフォームで異なるため。sep_color のCI実証で旧カーネル
  自身の32bpp出力がFMA縮約で変化することが確認済み）でコンパイルした
  reference harness が生成。反復ばらつき 0。
  **プラットフォーム横断のbit一致は旧実装の性質として保証外**
  （FMA縮約の有無で旧カーネル自身の32bpp出力が変わり得るため、
  goldenのbit一致は同一ビルド設定の参照harnessに対する保証である）。
- 判定: 8/16bpp 完全一致。32bpp は有限値が事前定義許容差
  max_abs_err ≤ 1e-6（相対）かつビット一致（実測 0）。
  NaN の payload（符号bitを含む）は IEEE で規定されずコンパイラ依存のため
  比較対象外（出現数は一致を検証）。実測: hdr.d32 の1画素のみ NaN 符号の
  み相違（数値としては双方 NaN）。
