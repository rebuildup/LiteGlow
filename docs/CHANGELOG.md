# Changelog

本CHANGELOGはユーザー向けではなく開発・リリース管理向けの記録である。
All notable changes to LiteGlow are documented here.

## [1.1.0] - 2027-01-01（release PR・承認待ち）

1.1.0 release branch（`release-1-1-0`）に統合された ticket PR の内容。
Effect version を `PF_VERSION(1,0,0,PF_Stage_DEVELOP,1)` = 524289 (0x00080001)
から `PF_VERSION(1,1,0,PF_Stage_DEVELOP,1)` = 557057 (0x00088001) へ更新
（本release PR・PiPL登録名 / match name / パラメータ契約は不変）。

### 追加・基盤（PR #2, merge 9c7bb3d / Issue #1）

- aude-skills v0.21.0（commit `1f0a4c5a33ad1a9d7294b98f1b15afc1de375df2`）基盤への移行。
  constitution / profile / skills-lock.json / AGENTS.md / ADR-0001〜0003 / mise.toml 導入。
- 旧 project-init 0.3.0 PR #2 由来の静的資産（project.yml / ae-macos.sh / docs/macos-sdk.md 等）
  を折り込み。旧PR #3（macOS CPU fallback guard・PiPL version整合）は再現可能な修正のみ
  折り込み済み（superseded）。

### 描画コア刷新（PR #5, merge 85df099 / Issue #4）

- CPU 描画パイプライン（BrightPass / BlurH / BlurV / Blend）を Rust で再実装し
  `crates/render-core`（純粋アルゴリズム）+ `crates/render-ffi`（C ABI、catch_unwind 境界・
  バッファ検査・失敗ステータス）に一元化。C++ ホスト層は薄く残す
  （ADR-0004: Rust 採用・Blood 不採用）。
- 等価検証: ref harness（旧実装を AE stub で compile）による golden 試験 66 ケースを導入
  （深度 8/16/32・余白付き stride・異原点・透過・反例を含む。整数経路は完全一致）。
- 契約試験（PiPL 登録名・match name・パラメータ順序 / 範囲 / 既定値 / disk ID・深度対応の固定）、
  並行実行試験、失敗注入試験（null / 長さ不足 / stride 異常 / overflow）を追加。
- 検証入口（`verify/aexlo/`・`verify/ae-a8n/`）と `core.yml`（SDK不要の Rust CI）を整備。

### 性能是正（PR #9, merge c6026cc / Issue #6）

- 初回 CI 静穏 bench（run 53100354632）で主要負荷（heavy 4条件）が旧実装より
  -22.7〜-36.0% 劣化（改善未証明）と判定されたため是正。
- blur の per-tap bounds-checked アクセスを bulk-validated 専用パスへ置換し、
  paired A/B bench（同一プロセス交互測定、run 53173341008）で再計測。
- 最終確定（ADR-0005・`verify/bench/results_ci_53173341008.json`）: 全 11 ケースで
  rust/ref 比 < 1.0。主要負荷 4 条件は paired 比 0.2573〜0.6946
  （+31〜74% 短縮）で改善証明。

### 既知の問題

- Issue #7（open）: 継承バグ 4 件（Quality=High/Medium・blend 常時 Screen・cast wrap）の
  期待値定義と修正判断が未了。旧実装と同じ挙動として golden に固定済み（互換維持）。
- Issue #8（open）: SDK token 更新後の検証（実ビルド・aexlo 旧新比較・実 AE 検証）は
  NOT_RUN。token 更新は user 操作のみ。
