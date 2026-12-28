#!/usr/bin/env bash
# Fails when a workflow that starts on its own (push, pull request, schedule)
# names a macOS runner. macOS runs only by hand, in macos.yml.
set -euo pipefail

failed=0
for file in "${1:-.github/workflows}"/*.yml "${1:-.github/workflows}"/*.yaml; do
  [ -f "$file" ] || continue
  body=$(grep -vE '^[[:space:]]*#' "$file")
  auto='^[[:space:]]+(push|pull_request|pull_request_target|schedule):|^on:.*(push|pull_request|schedule)'
  if grep -qE "$auto" <<<"$body" && grep -qi 'macos' <<<"$body"; then
    echo "error: $file starts on its own and names macOS; move that job to macos.yml"
    failed=1
  fi
done

if [ "$failed" -eq 0 ]; then
  echo "ok: no automatic workflow uses macOS"
fi
exit "$failed"
