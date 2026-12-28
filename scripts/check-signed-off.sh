#!/usr/bin/env bash
# Is every commit since BASE signed off by a person? See CONTRIBUTING.md. check-signed-off.sh BASE
set -euo pipefail
bad=0
for commit in $(git rev-list --no-merges "$1..HEAD"); do
  if ! git log -1 --format='%(trailers:key=Signed-off-by,valueonly)' "$commit" | grep -q '.\+ <.\+@.\+>'; then
    echo "not signed off: $(git log -1 --format='%h %s' "$commit")"
    bad=1
  fi
done
[[ $bad == 0 ]] || { echo "Add it with: git rebase --signoff $1"; exit 1; }
echo "ok: all signed off"
