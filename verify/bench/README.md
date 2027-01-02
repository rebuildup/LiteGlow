# verify/bench — カーネル性能測定（Issue #4 受入3）

criterion によるカーネルレベルの新旧比較（`crates/render-ffi/benches/kernel.rs`）。
Rust core（`liteglow_render_frame`）と旧実装参照ハーネス（`ref/` を
cc -O2 ビルドした `ref_liteglow_render_frame`）を **同一C ABI・同一入力** で
呼び、中央値/p95 を比較する。主要負荷の定義と目標は
`docs/adr/ADR-0005-optimization-targets.md`。

## 実行

```sh
cd crates && cargo bench -p render-ffi --bench kernel
```

## 結果の保存規則

- 実測結果は `results_<date>.json`（例: `results_2026_01_01.json`）に
  「環境・コマンド・試行数・中央値・p95・改善率」込みでコミットする。
- CI（`verify.yml` bench job）の結果は artifact（`results_ci.json`）で
  受け取る（CIの数字はノイズが大きいため、PR判定は同一機のローカル
  実測を正とする）。

## 結果ファイル

- `results_2026_01_01.json` — 本環境（Linux x86_64、rustc 1.101.0、
  cc/g++ 14.2 -O2 相当）での実測。
