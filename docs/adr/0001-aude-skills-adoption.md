# ADR-0001: aude-skills v0.21.0 採用（project-init 0.3.0 からの移行）

- Status: Accepted
- Date: 2027-01-01（Issue #1 基盤PR / branch `1`）
- 関連: PR #2（本ADRを含む移行PR）, PR #3（旧chore/macos-aesdk-template, superseded）, ADR-0002, ADR-0003

## 決定

開発基盤の skill/config 供給源を **rebuildup/aude-skills tag `v0.21.0`**（commit
`1f0a4c5a33ad1a9d7294b98f1b15afc1de375df2`）に移行する。

**旧称 project-init は同一 repository の移行記録**: `rebuildup/project-init` は
`rebuildup/aude-skills` への rename・継続開発（v0.21.0 の constitution 冒頭に
「aude-skills（旧称 project-init）」と明記）。したがって旧 PR #2 の
project-init 0.3.0 導入は「別基盤の廃棄」ではなく同一repoの版更新として扱い、
旧差分（constitution/profile/mise/skills-lock/AGENTS.md）は内容比較の上で
v0.21.0 版に置き換えた。旧コミットは PR 履歴に残る（差分保全）。

## 採用の固定（推移依存）

| 要素 | 固定内容 |
|---|---|
| skills-lock.json | 10 skills を commit `1f0a4c5` に pin、`writing-discipline` を rebuildup/writing-skills commit `15b4c08344be401ef06472fea839079db13c0586` に pin |
| constitution/CONSTITUTION.md | v0.21.0 の verbatim copy（冒頭に出典コメント。ローカル修正禁止） |
| organization/profiles/release-driven-solo.md | 同上 |
| AGENTS.md | dispatcher。版確認・更新は skill-selection へ routing |
| 復元 | fresh clone → `bunx skills install --frozen-lockfile`（検証結果は Issue #1 コメント） |
| 更新経路 | `mise run skills-update` 実行前に skill-selection で版を解決（正本: GitHub Releases の latest 正式版） |

版の解決は着手・再開時に行い、採用 tag/SHA を証跡として PR/Issue に残す。

`docs/spec/render-core-contract.md` は Issue #4（コアPR）で作成する。
基盤PRでは作成しない。

## 見送り: 旧project-init由来のskills-lock残存エントリ

`skills add` はマージ動作のため旧project-init 13 skill の unpinned エントリが
lockに残った。これらは v0.21.0 移行の対象外（ADR-0002）のため `skills remove`
で除去した。旧エントリの実体は PR #2 の旧コミットで参照可能。

## リリースブランチ命名: release-1-1-0

- 根拠: 現行 PiPL code は `PF_VERSION(1, 0, 0, PF_Stage_DEVELOP, 1)`
  （LiteGlow.h）→ MAJOR=1 / MINOR=0。CHANGELOG は存在しないため PiPL version を
  現行版とする。
- ticket version は次の minor `1.1.0` → release branch 名 `release-1-1-0`
  （ハイフン区切り、 SUPERVISION §2 規約）。
- ticket PR（branch `1`）の向き先は `release-1-1-0`。version bump は ticket PR
  では行わない（PiPL version 変更は別契約、ADR-0003 / 旧PR #3 の PiPL 修正参照）。

## 旧PR #3 の macOS 静的資産の折込み

旧PR #3（branch `chore/macos-aesdk-template`, SDK 26.5 前提）のうち、
macOS ビルド基盤の静的資産（`project.yml` / `scripts/ae-macos.sh` /
`docs/macos-sdk.md` / macOS 用 mise tasks・`[env]`・xcodegen pin）は
**本基盤PRに独立コミットとして折り込む**（監督裁定。他repoと同一の資産構成）。
SDK 26.5 は入手不可のため 25.6 表記に整えてある。実行検証（generate/build/verify）
は本環境に macOS ホストが無いため **NOT_RUN**（`bash -n` の構文検証のみ実施）。
PR #3 は superseded として残す（close は統合時）。

## 影響

- 既定ブランチ `master` は本移行の影響を受けない（PRは `release-1-1-0` 向け）。
- 旧 PR #2 の5コミットはそのまま残り、その後ろに移行コミットを追加した
  （force-push 禁止・旧コミット保全）。
