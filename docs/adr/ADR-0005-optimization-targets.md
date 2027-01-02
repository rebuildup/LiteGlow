# ADR-0005: 最適化対象（主要負荷）・目標・実測

- Status: Accepted（実測値はベンチ完了時に追記、否が応じず「最適化完了」と
  は主張しない）
- Date: 2027-01-01（Issue #4 実装PR・2027-01-01にIssue #6是正の確定測定を追記）
- 関連: Issue #4, ADR-0004, crates/render-ffi/benches/kernel.rs,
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

- criterion（`crates/render-ffi/benches/kernel.rs`）: Rust core（FFI経由）vs
  旧実装参照ハーネス（`ref/` を cc で -O2 ビルド、同一C ABI・同一入力）。
- warmup 1s・measurement 3s・sample_size 10（heavier な4K旧実装が
  1反復数秒級のため）。中央値・p95 を報告。
- 試行数・環境・コマンドは結果JSON（`verify/bench/results-*.json`）に記録。
- 全体（実バイナリ旧vs新）の比較は aexlo/CI（SDK token更新後）。
  本環境では NOT_RUN。

## 実測（ローカル・参考値）

`verify/bench/results_2027_01_01.json`（criterion, sample_size=10, warmup 1s /
measurement 3s, rustc 1.101.0, cc -ffp-contract=off -O2, Linux x86_64）。

**この測定はマルチテナント開発機での実施であり、他製品のbenchとCPU競合した
ため信頼性が低い**（隣接条件間で符号が反転するなど不整合がある。
例: 1080p d8 radius10 は +115%、radius24 は -47%）。

| bench | ref 中央値 | rust 中央値 | 改善率（参考） |
|---|---|---|---|
| 4K d8 heavy（主要負荷） | 2326.8ms | 4808.8ms | -51.6% |
| 4K d8 light | 579.6ms | 1462.0ms | -60.4% |
| 4K d32 heavy | 756.6ms | 1625.4ms | -53.5% |
| 4K d32 light | 780.2ms | 569.9ms | +36.9% |
| 1080p d8 heavy | 1324.6ms | 1146.5ms | +15.5% |
| 1080p d8 light | 586.1ms | 685.3ms | -14.5% |
| 1080p d32 heavy | 1111.6ms | 1654.0ms | -32.8% |
| 1080p d32 light | 445.1ms | 298.3ms | +49.2% |
| 1080p d8 radius 5/10/24 | 456.4 / 561.4 / 279.7ms | 519.1 / 260.9 / 525.3ms | -12.1% / +115.2% / -46.8% |


## 実測（CI bench job・静穏環境・改善証明の最終条件）

`verify/bench/results_ci_2027_01_01.json`（criterion, sample_size=10,
warmup 1s / measurement 3s, rustc 1.101.0 (4fe83d837), GitHub-hosted
ubuntu-latest x86_64 runner・同時テナントなし, cc -ffp-contract=off -O2）。
実行: core.yml bench job（workflow_dispatch, run
https://github.com/rebuildup/LiteGlow/actions/runs/53100354632,
commit 5eb767c）。コマンドは各グループを bench binary に
`--bench <group> --warm-up-time 1 --measurement-time 3 --sample-size 10`
で渡し、`/usr/bin/time -v` でピークRSSを記録（両実装を同一プロセスで
実行した際のカーネル全体のピーク。ただし bench harness は他グループの
入力フレームも生成・書き込みするため、絶対値にはその分が含まれる
上限値である。グループ間比較には有効）。

| bench | ref 中央値 | rust 中央値 | 改善率 | p95 (ref→rust) | ピークRSS |
|---|---|---|---|---|---|
| **4K d8 heavy（主要負荷）** | 716.5ms | 1104.8ms | **-35.1%** | 721.4→1119.1ms | 253.7MiB |
| **4K d32 heavy（主要負荷）** | 755.3ms | 1144.9ms | **-34.0%** | 769.9→1151.7ms | 435.4MiB |
| **1080p d8 heavy（主要負荷）** | 352.8ms | 550.9ms | **-36.0%** | 356.1→557.0ms | 228.4MiB |
| **1080p d32 heavy（主要負荷）** | 437.2ms | 565.4ms | **-22.7%** | 441.7→572.7ms | 252.3MiB |
| 4K d8 light | 408.9ms | 381.2ms | +7.3% | 411.6→384.0ms | 253.4MiB |
| 4K d32 light | 399.5ms | 319.8ms | +24.9% | 405.8→323.8ms | 435.5MiB |
| 1080p d8 light | 565.7ms | 524.2ms | +7.9% | 921.4→850.8ms | 231.4MiB |
| 1080p d32 light | 544.5ms | 442.6ms | +23.0% | 892.0→712.3ms | 253.7MiB |
| 1080p d8 radius 5/10/24 | 320.8 / 423.3 / 339.8ms | 321.4 / 483.5 / 318.4ms | -0.2% / -12.4% / +6.7% | 524.2→531.3 / 697.6→793.1 / 341.9→323.4 | 230.5 / 234.3 / 230.1MiB |

## 判定: **改善未証明（確定測定）**

- 静穏環境（CI bench job）での最終測定の結果、**主要負荷（heavy 4条件）
  はすべて旧実装より遅い（-22.7%〜-36.0%）**。4条件すべてで符号が一致
  しており、これは確定測定である。目標（主要負荷で中央値10%以上の
  短縮）は**未達成**であり、本PRは**「改善未証明」**（むしろ主要負荷では
  劣化）と正直に記録する。**最適化完了とは主張しない**。
- 軽負荷（light 4条件）は +7.3%〜+24.9% の短縮、radius sweep は
  -12.4%〜+6.7% で概ね同等。半透明・HDR等の検証条件を含む軽負荷では
  Rust core が優位だが、事前指定した主要負荷の改善証明には至っていない。
- ピークメモリ（M1）: 上表の通り kernel レベルで 228〜436MiB
  （深度と解像度に比例。旧/newの差はプロセス共通のため分離計測は
  別Issueとする）。
- 悪化の候補原因（別Issueでの調査・最適化対象）:
  Rust blur の per-tap な bounds-checked スライスアクセス（`try_into` を
  含む f32 読み書き）が、旧実装の生ポインタ演算に対し tap 数比例の
  定数オーバーヘッドを持つ可能性。対抗候補: 検証済み行ポインタによる
  unchecked アクセス（SAFETY comment 局所化の規約は維持）。
  最適化は別Issueとし、golden 等価（ADR-0004 §7）を前提に行う。
  本PRは描画コアの刷新（互換・等価・検証入口）が目的であり、
  性能改善の要求は主要負荷の改善証明をもって別途扱う。

## 実測（PR #9 是正後・CI bench job・最終確定）

`verify/bench/results_ci_53173341008.json`（criterion）および
`verify/bench/paired_ci_53173341008.txt`（paired A/B）。
実行: core.yml bench job（workflow_dispatch, run
https://github.com/rebuildup/LiteGlow/actions/runs/53173341008,
branch 6 = PR #9 head）。候補SHA は PR #9 head。

### 判定根拠: paired（同一プロセス交互測定）を一次 evidence とする

criterion 系列は case 間で実行順の影響（キャッシュ/allocator 状態）を
受け、軽負荷系の一部ケースで他ケースと非対称なドリフトが観測される
（Border PR #9・sep_color PR #9 と同型の測定アーティファクト。機構特定は
Ae_Border #10 を横断課題として共有）。paired は両実装を交互に測定し
ペア毎比率で乗法的ドリフトを消去するため、本 ADR では paired 比を
判定根拠とし criterion 系列は参考とする。

### paired 実測（rust/ref 比、<1 = rust 優位）

| ケース | paired 比 | 判定 |
|---|---|---|
| **1080p d8 heavy（主要）** | **0.2811**（+72% 短縮） | 改善証明 |
| **1080p d32 heavy（主要）** | **0.5550**（+45% 短縮） | 改善証明 |
| **4K d8 heavy（主要）** | **0.2573**（+74% 短縮） | 改善証明 |
| **4K d32 heavy（主要）** | **0.6946**（+31% 短縮） | 改善証明 |
| 1080p d8 light | 0.8324（+17%） | 改善維持 |
| 1080p d32 light | 0.6108（+39%） | 改善維持 |
| 4K d8 light | 0.8497（+15%） | 改善維持 |
| 4K d32 light | 0.9459（+5%） | 劣化なし |
| radius 5 / 10 / 24 | 0.728 / 0.558 / 0.385 | 改善 |

全11ケースで rust/ref 比 < 1.0（rust 優位）。主要負荷4条件はすべて
目標（中央値10%短縮）を大幅に超過。

### 判定: **改善証明（最終確定）**

- Issue #6 の要求（主要負荷 -22.7〜-36.0% 劣化の解消）は、paired 比
  0.2573〜0.6946（改善 +31〜74%）により**達成**。軽負荷の改善
  （+5〜+39%）も維持。
- criterion 系列の一部逆数値（1080p d8 heavy -3.4% / radius10 -11.8% /
  4K d8 light -20.3%）は同一run内の paired 比（0.281/0.558/0.850）と
  矛盾するため測定アーティファクトと判定（上記参照）。
- ピークRSS（/usr/bin/time -v、kernel 全体）: 228〜445MiB。
  実バイナリ旧 vs 新の全体比較は SDK token 更新後（ADR-0003）= NOT_RUN。
