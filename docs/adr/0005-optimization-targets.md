# ADR-0005: 最適化対象（主要負荷）・目標・実測

- Status: Accepted（実測値はベンチ完了時に追記、否が応じず「最適化完了」と
  は主張しない）
- Date: 2026-01（Issue #4 実装PR）
- 関連: Issue #4, ADR-0004, core/render-ffi/benches/kernel.rs,
  verify/bench/（結果JSON）, SUPERVISION.md 5.4

## 主要負荷の事前指定（Issue固有仕様からの選定）

旧実装の負荷特性（Issue本文: 「中間バッファ、メモリ転送、半径別の処理時間を
測る」）から、次を主要負荷（heavy）と軽負荷（light）に事前指定する。

| 種別 | 条件 | 根拠 |
|---|---|---|
| **heavy（主要負荷）** | 3840x2160(4K)・Quality popup=Low（CPUでglowが機能する唯一の品質）・Radius=50（ds_radius が 24 に clamped、blur tap 数最大）・8bpp/32bpp | 半径比例の tap 数と ds 空間の面積が同時に最大。旧実装のボトルネック（blur の per-pixel な tap ループ）を最も強く刺激する |
| light | 1920x1080・Quality=Low・Radius=1・8bpp/32bpp | blur tap 数最小（3 tap）。主要処理（bright/blend の全画素走査）のみを測る |
| radius sweep | 1080p・radius 5/10/24 | 半径別の処理時間の比例確認（中間バッファ・メモリ転送は ds 空間固定のためRadiusに依存しないことを確認） |

quality Medium/High は旧実装の既知バグ（ds=1 黑glow / Highは描画エラー）で
glowが機能しないため性能対象としない（契約§5）。

## 目標（根拠付き設定）

- **主要負荷（4K・radius50）で中央値 10% 以上の短縮**（SUPERVISION.md 5.4
  の改善目標）。理由: 旧実装の blur は per-pixel × per-tap の加算を
  行ごとに再計算し、かつ中間worldのPF_NewWorld確保・クリアを都度行う。
  Rust core は (a) 中間バッファを1回確保してピンポング、(b) 深度別に
  型付きアクセス、(c) 境界clampをタップループ内で保持しつつ型付き加算、
  を行い、同一アルゴリズムのまま冗長なメモリトラフィックを除去できる。
  ただし演算順序・丸め互換を優先し積和の再構成（FMA化・prefix sum化）は
  行わないため、tap ループ本体は旧実装と同型であり、短縮は主に
  (a)(b) 由来と予測する。
- **他条件（軽負荷・32bpp）で旧実装の反復ばらつき（相対中央値のばらつき）
  を超える悪化がないこと**。超える場合は「改善未証明」と記録し是正または
  判断待ちとする（最適化完了と主張しない）。

## 測定方法

- criterion（`core/render-ffi/benches/kernel.rs`）: Rust core（FFI経由）vs
  旧実装参照ハーネス（`ref/` を cc で -O2 ビルド、同一C ABI・同一入力）。
- warmup 1s・measurement 3s・sample_size 10（heavier な4K旧実装が
  1反復数秒級のため）。中央値・p95 を報告。
- 試行数・環境・コマンドは結果JSON（`verify/bench/results-*.json`）に記録。
- 全体（実バイナリ旧vs新）の比較は aexlo/CI（SDK token更新後）。
  本環境では NOT_RUN。

## 実測

（ベンチ完了後に `verify/bench/results-*.json` とともに追記する。）

## 判定

（追記: 主要負荷で改善証明されたか、「改善未証明」かを明記する。）
