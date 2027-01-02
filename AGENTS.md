# AGENTS.md — LiteGlow dispatcher

## 目的と境界

- AE effect plugin「LiteGlow」（glow 描画）。対象: Win + Mac、AE SDK **25.6**。
  （SDK 26.5 は許諾済み入手経路に存在しないため不使用。詳細は `docs/adr/ADR-0003-verification-plan.md`）
- この文書は短い dispatcher。判断の詳細は constitution・profile・ADR へ。

## 正本

- 正本は GitHub。released state = 既定ブランチ `master`。
- active release branch: `release-1-1-0`（現行 PiPL version MAJOR=1 MINOR=0 → 次minor 1.1.0。根拠: `docs/adr/ADR-0001-aude-skills-adoption.md`）。
- Issue = durable scope / acceptance / dependency state。PR = review / integration evidence。

## bootstrap

```sh
mise install
mise run skills-bootstrap   # bunx skills install --frozen-lockfile（skills-lock.json から復元）
mise run test:core           # Rust コア試験 (fmt/clippy/test debug+release, Issue #4 で実装済み)
mise run test:golden         # ref harness verbatim 抽出検証 + golden 再現性
```

## 作業開始の流れ

1. Issue番号のみの branch（`1`, `4`, `6`...）を作成
2. meaningful commit（`<prefix>: <title>` 英語）→ push → PR（向き先: release branch）
3. 証跡（SHA・コマンド・結果・NOT_RUN理由）を PR本文と Issue コメントへ
4. 一時出力は `.tmp/` 配下のみ。text search は `rg`。（SUPERVISION §3 house rule の転記）

## 検証の境界

- 実AE検証は ae-a8n 経由のみ認定。未認定経路・fallback は禁止。NOT_RUN は成功扱いしない。
- 本環境は Linux x86_64（AE/win/mac ホストなし）。実SDK compile は CI または macOS ホストのみ。
- aexlo は CI (win/mac) で実行。入口は `verify/`。

## Skill routing

- aude-skills 版確認・更新 → `skill-selection`
- 判断返し（判断の依頼先に迷う）→ `engineering-decisions`
- 文章を残す前に → `writing-discipline`
- コード変更前に → `code-naming` + `system-quality`

## 能力別担当表

| Skill | 使う場面 | 手動起動 |
|---|---|---|
| code-naming | naming・構造変更前の規約確認 | `.agents/skills/code-naming/SKILL.md` |
| system-quality | 設計変更の品質影響評価 | `.agents/skills/system-quality/SKILL.md` |
| github-delivery | Issue/PR/CI の手順 | `.agents/skills/github-delivery/SKILL.md` |
| engineering-decisions | 監督への判断返し・分岐の記録 | `.agents/skills/engineering-decisions/SKILL.md` |
| correctness-assurance | 検証計画・受入の立案 | `.agents/skills/correctness-assurance/SKILL.md` |
| quality-gate | PR land 条件の確認 | `.agents/skills/quality-gate/SKILL.md` |
| agent-recovery | 中断・失敗からの復旧 | `.agents/skills/agent-recovery/SKILL.md` |
| debug-execution | 実行失敗の切り分け | `.agents/skills/debug-execution/SKILL.md` |
| onboarding | このrepoの最初の説明 | `.agents/skills/onboarding/SKILL.md` |
| skill-selection | aude-skills の版確認・更新 | `.agents/skills/skill-selection/SKILL.md` |
| writing-discipline | Issue/PR/ADR 等の執筆前 | `.agents/skills/writing-discipline/SKILL.md` |
