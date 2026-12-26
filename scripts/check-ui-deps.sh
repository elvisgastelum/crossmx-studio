#!/usr/bin/env bash
# Fails when a workspace crate other than studio-design and studio-app
# depends on gpui or the gpui kit, directly or through another crate.
set -euo pipefail

allowed=" studio-design studio-app "
ui_crates='^(gpui|gpui_[a-z_]+|gpui-[a-z-]+) v'

members=$(cargo metadata --format-version 1 --no-deps --locked |
  python3 -c 'import json,sys; print("\n".join(p["name"] for p in json.load(sys.stdin)["packages"]))')

failed=0
for crate in $members; do
  case "$allowed" in *" $crate "*) continue ;; esac
  # Separate step so set -e stops the script when cargo tree itself fails.
  tree=$(cargo tree --locked -p "$crate" -e normal,build,dev --target all --all-features --prefix none)
  found=$(printf '%s\n' "$tree" | grep -E "$ui_crates" | sort -u || true)
  if [ -n "$found" ]; then
    echo "error: $crate depends on UI crates (only studio-design and studio-app may):"
    echo "$found" | sed 's/^/  /'
    failed=1
  fi
done

if [ "$failed" -eq 0 ]; then
  echo "ok: no crate outside studio-design and studio-app depends on gpui or the kit"
fi
exit "$failed"
