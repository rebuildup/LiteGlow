# ADR-0004: 描画コアの実装言語に Rust を採用する

- Status: Accepted
- Date: 2026-01（Issue #4 実装PR）
- 関連: Issue #4, docs/render-core-contract.md, ADR-0003, ADR-0005,
  crates/（render-core / render-ffi / ref-ffi）, ref/, LiteGlowRenderFFI.h

## 決定

LiteGlow の CPU 描画パイプライン（BrightPass・BlurH/V・Blend）を
Rust ライブラリ（`crates/render-core`）として再実装し、C ABI
（`crates/render-ffi`、`liteglow_render_frame`）経由で C++ ホスト層から
呼び出す。旧カーネルコードは `LiteGlow.cpp` から削除し、生産実装を
一元化する（重複実装の防止）。

## 背景

- 旧実装は AE SDK 型に全面依存し、AE ホストなしでは描画主要処理を
  試験できなかった。品質ゲートとして「AEなしで試験できること」が必須。
- 描画処理はメモリ安全が本質的に難しい（raw バッファ・行stride・深度別
  レイアウト）。境界検査と overflow 対策を型で強制したい。
- Issue #4 は「Bloodへの置換は…未確認ならRustで進める」としており、
  代替実装の採用条件を満たした場合にのみ検討する建付けだった。

## 検討した選択肢

1. **C++ のまま局所試験可能にする**: AE stub で ref harness 的なものを
   作れば試験は可能。ただし所有権・解放後アクセス・panic/例外の境界越え
   の保証を型で強制できず、 SUPERVISION.md 5.2 の保証要件
   （catch_unwind境界・バッファ検査・失敗注入・並行実行）を満たす
   実装コストが高い。見送り。
2. **Blood（C/C++互換の代替ランタイム/言語）**: 同じカーネルでの
   所有権保証・FFI・対象OSでの再現ビルド・配布・出力と性能の比較が
   本環境で**未確認**（ドキュメント・実装ともに入手・検証に至らず、
   保証を弱めない採用理由を示せない）。Issue本文の条件を満たせないため
   **不採用**。採用判断は将来の別ADRに委ねる。
3. **Rust（採用）**: 上記2案の問題を解消。
   - FFI: `#[no_mangle] extern "C"` + `repr(C)` で C ABI を安定提供
     （Win/mac 双方の staticlib リンク手順を docs/build-rust-core.md に整備）。
   - 所有権: 借用検査で解放後アクセスを排除し、unsafe を FFI境界と
     バッファ検査に局所化（各所に SAFETY comment）。
   - panic 境界: `catch_unwind` で FFI を unwinding させない
     （`liteglow_render_frame_panic_probe` で試験）。
   - 出力互換: 旧実装を verbatim 参照ハーネス（`ref/`）として保存し、
     golden（60エントリ）でビット互換を固定（詳細は契約書§7）。
     参照harnessは -ffp-contract=off 固定（非縮約が参照契約。GCC既定の
     縮約はプラットフォーム依存で、旧カーネル自身の32bpp出力を変え得る
     ため、プラットフォーム横断のbit一致は旧実装の性質として保証外）。
     チャネルは論理4ch premultiplied・物理AEネイティブ順（PF_Pixel =
     ARGB byte順）のパススルー（swizzle禁止）。
   - 再現ビルド: cargo + rustup stable で win/mac/x64, arm64 を
     クロスビルド可能。配布は従来通り .aex/.plugin に staticlib リンク。

## 共通契約に対する製品固有拡張（根拠）

共通FFI骨格（SUPERVISION.md 5.2 / templates/render-ffi-skeleton.rs）に対し、
`AcParams.trace: *mut AcTrace`（null可の per-call 出力）を追加した。
根拠: Issue #4 固有指示「実際に選択された経路を記録する仕組み（ログ/テスト）を
残す」。経路（downsample/radius/early-out）は旧実装の品質マッピングの
既知バグ（契約§5）と密接で、テスト（golden の trace 検査）と ae-a8n 手順が
実測に依存するため、グローバル状態ではなく呼び出し毎の out-param として
実装した。ABI 積み上げ（offset静的検査: C 側 static_assert + Rust 側
contract test）で drift を検出する。

## 保守性の考慮

- 旧実装由来の既知バグ（High品質の描画エラー、Medium/High の黒glow、
  blendMode無視、cast wrap）は **意図的に維持** する。旧AEP互換・
  出力互換が最優先であり、修正は別Issueで期待値を定義する
  （契約§5に列挙）。
- Rust core は旧実装の演算順序・丸めを再現するため、将来の最適化は
  golden が崩れない範囲で行う（許容差は golden manifest に事前定義）。

## 結果

- AE なしで描画主要処理の全試験（等価・契約・property・失敗注入・並行）
  が可能になった（`mise run test:core` / core.yml）。
- C++ 側は SDK 呼び出しとリソース寿命のみの薄いホスト層になった。
- compile 検証（実SDKビルド）は token 更新後の CI が行う
  （本環境では「レビュー済み・未compile検証」。docs/build-rust-core.md）。
