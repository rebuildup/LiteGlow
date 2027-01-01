#!/bin/sh
# ae-a8n 実行スクリプト骨格 (Issue #4). 現在 NOT_RUN:
# 本環境に AE 入り macOS/Windows ホストが存在しない (ADR-0003)。
# 手順と期待結果は README.md を参照。ae-a8n リポジトリのツール構成に
# 合わせて各ステップを実装すること (隔離環境でのプラグイン差し替えと
# AEP コピーが前提)。
set -eu

: "${OLD_AEX:?path to baseline build (.aex/.plugin)}"
: "${NEW_AEX:?path to candidate build (.aex/.plugin)}"
: "${WORKDIR:?scratch dir}"

echo "NOT_RUN scaffold: implement the README.md steps on an AE host."
echo "  old:  $OLD_AEX"
echo "  new:  $NEW_AEX"
exit 78  # EX_CONFIG: configuration is missing for this environment
