#!/usr/bin/env bash
# macOS runners are only for hand-started runs: no workflow but macos.yml may
# name one, and macos.yml may only have the workflow_dispatch trigger.
set -euo pipefail

dir="${1:-$(dirname "$0")/../.github/workflows}"
failed=0
checked=0
for file in "$dir"/*.yml "$dir"/*.yaml; do
  [ -f "$file" ] || continue
  checked=$((checked + 1))
  body=$(grep -vE '^[[:space:]]*#' "$file")
  if [ "$(basename "$file")" != macos.yml ]; then
    if grep -qi 'macos' <<<"$body"; then
      echo "error: $file names macOS; only macos.yml may"
      failed=1
    fi
  else
    # The whole "on:" block on one line, without blank lines.
    triggers=$(awk '/^on:/ { on = 1; print; next } /^[^[:space:]]/ { on = 0 } on && NF' <<<"$body" | tr -d '[:space:]')
    if [ "$triggers" != "on:workflow_dispatch:" ]; then
      echo "error: $file may only be started by hand (on: workflow_dispatch)"
      failed=1
    fi
  fi
done

if [ "$checked" -eq 0 ]; then
  echo "error: no workflows found in $dir"
  exit 1
fi
if [ "$failed" -eq 0 ]; then
  echo "ok: macOS runs only by hand"
fi
exit "$failed"
