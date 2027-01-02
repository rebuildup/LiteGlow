# verify/ae-a8n — 実AE検証手順（Issue #4 受入2）

[ae-a8n](https://github.com/ido-bata/ae-a8n) による実AE検証の手順と期待結果。
**現在 NOT_RUN**: 本環境に AE 入り macOS/Windows ホストが存在しないため
（ADR-0003）。凍結候補（候補版ビルド）が得られた後に AE 入りホストで実施する。

## 前提

- AE 入り macOS または Windows ホスト。
- 比較元: baseline SHA（Issue #4 記載 `a0a4d89`）のビルド产物（旧バイナリ）。
- 候補: 本PRのビルド产物（Rust core 組込済み）。
- 検証で **利用者の既存プロジェクトを変更しない**（必ずコピーで行う）。

## 手順（スクリプト: run.sh の引数）

1. **旧版でプロジェクト作成**: 旧バイナリをインストール（ユーザーのプラグイン
   フォルダには入れず、ae-a8n の隔離環境を利用）。コンポジション
   1920x1080・8/16/32bpc を作成し、LiteGlow を適用、
   次のパラメータを設定して保存（`old_project.aep`）:
   - control: Strength=800, Radius=10, Threshold=80, Quality=Low,
     Bloom Intensity=150, Threshold Softness=10, Blend Mode=Screen,
     Tint Color=白
   - hdr: 32bpc で輝度1.0超のレイヤー
   - large_radius: Radius=50
   - max_strength: Strength=2000
2. **候補で読み戻し**: 候補バイナリに差し替え、`old_project.aep` の
   **コピー** を開く。全パラメータの読戻し値が保存値と一致すること
   （パラメータ順序・disk ID・match name 互換の確認）。
3. **描画比較**: 同一フレームを PNG 連番（または EXR）で旧版・候補双方から
   出力し、`verify/golden` のポリシ（8/16bpp 完全一致相当、32bpp は1e-6相対）
   で比較。行単位の raw 比較ができない場合は ae-a8n の出力機能で
   16bit/32bit は OpenEXR を用いる（PNGのみで高深度を判定しない）。
4. **固有条件確認**（Issue #4 固有仕様）:
   - 暗部（Threshold以下）でグローが出ないこと
   - 閾値前後で段差がないこと（Soft knee）
   - 孤立輝点のハロー幅・ピークが旧版と一致
   - 半透明レイヤーで縁の破綻がない
   - HDR（32bpc, >1.0）で白飛び・負値が出ない（ハードクリップ挙動は旧版と同一）
   - 大半径（50）でハロー形状が旧版と一致
   - 非正方画素（PAR 10/11 コンポ）でハローが旧版と同一楕円率
   - **Quality=High は旧版と同様にエラー（描画失敗）になること**（既知の
     既存バグ。修正は別Issue。CPU実行をGPU合格に数えない）
5. **経路記録の確認**: 候補版の `LiteGlow_GetLastRenderPath()` エクスポートを
   ae-a8n のスクリプトから呼び（または lldb/dllexport で確認）、
   CPU描画時=1/2、GPU描画時=3 が記録されること。エフェクト名の
   GPUバッジ（`docs/glow_quality.md`）で実際に選択された経路を確認し、
   CPU実行をGPU合格に数えない。

## 期待結果

- 全パラメータ読戻し: 保存値と一致。
- 描画出力: 上記ポリシで差分 0（32bpp は有限値で差分 0）。
- 既知の継承バグ（修正せず維持）: Quality=High の描画エラー、
  Quality=Medium でグローが実質無効（ds=1 の黒glow quirk）、
  CPUの Blend Mode=Add/Normal が Screen 挙動。
