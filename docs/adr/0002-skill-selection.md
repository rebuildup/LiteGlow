# ADR-0002: 導入Skillの選定（能力→担当・見送り理由）

- Status: Accepted
- Date: 2025-01（Issue #1 基盤PR）
- 関連: ADR-0001（採用tag/SHA）, AGENTS.md（担当表）, skills-lock.json

## 決定

aude-skills v0.21.0（commit `1f0a4c5a33ad1a9d7294b98f1b15afc1de375df2`）から
次の10 skill、外部から `writing-discipline` の計11 skill を導入する。
選定は7製品横断共通（SUPERVISION §3）に従う。

## 能力 → 担当表

| 能力（使う場面） | 担当Skill | 手動起動 |
|---|---|---|
| 命名・構造規約（コード変更前） | code-naming | `.agents/skills/code-naming/SKILL.md` |
| 設計品質への影響評価 | system-quality | `.agents/skills/system-quality/SKILL.md` |
| Issue/PR/CI手順 | github-delivery | `.agents/skills/github-delivery/SKILL.md` |
| 判断返し・分岐の記録 | engineering-decisions | `.agents/skills/engineering-decisions/SKILL.md` |
| 検証計画・受立案 | correctness-assurance | `.agents/skills/correctness-assurance/SKILL.md` |
| PR land条件確認 | quality-gate | `.agents/skills/quality-gate/SKILL.md` |
| 中断・失敗からの復旧 | agent-recovery | `.agents/skills/agent-recovery/SKILL.md` |
| 実行失敗の切り分け | debug-execution | `.agents/skills/debug-execution/SKILL.md` |
| repo最初の説明 | onboarding | `.agents/skills/onboarding/SKILL.md` |
| aude-skills版確認・更新 | skill-selection | `.agents/skills/skill-selection/SKILL.md` |
| 文章執筆の規律（文書作成前） | writing-discipline | `.agents/skills/writing-discipline/SKILL.md` |

導入手順（skills-lock.json pin の再現）:

```sh
bunx skills add rebuildup/aude-skills --skill code-naming system-quality github-delivery engineering-decisions correctness-assurance quality-gate agent-recovery debug-execution onboarding skill-selection --gitignore -y
bunx skills add rebuildup/writing-skills --skill writing-discipline --gitignore -y
```

## 見送りskillと理由

v0.21.0 に存在するが導入しないもの（7製品横断で見送り統一）:

- `design-refinement`, `idea-discovery`, `interaction-discipline`, `policy-evaluation`:
  本repoは正本Issue駆動で要件が確定しており、発散・対話プロセスskillの常設効果が小さい。
- `agent-delivery-estimation`: 見積もり精度より証跡完備が求められる運用（監督による集約）。
- `herdr-runtime`, `sandbox-runtime`, `worktree-workflow`, `non-interference-execution`,
  `supervisor-boundary`, `parallel-orchestration`: 本repoの作業は単一サブエージェント完結で
  並列編成・runtime固有の規約が不要。
- `secrets-management`, `security-audit`, `security-maintenance`: AE plugin単独repoで
  秘密はCI secret（`AE_SDK_DOWNLOAD_TOKEN`）のみ。運用は ADR-0003 に記載し、
  token失効時のuser操作を別経路（Issue #1 証跡）として分離。

旧project-init lockに残っていた unpinned エントリ（前記と同じ理由で v0.21.0 移行時に除去）:
agent-delivery-estimation, design-refinement, herdr-runtime, interaction-discipline,
linear-release-control, parallel-orchestration, policy-evaluation, sandbox-runtime,
secrets-management, security-audit, security-maintenance, worktree-workflow。

## 更新時の手順

版確認・更新は skill-selection に routing（AGENTS.md）。更新で候補skillの増減を
行う場合は本ADRを更新し、見送り理由を再評価する。
