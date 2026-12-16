#!/usr/bin/env bash
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
INSTALLER="$REPO/installer/install.sh"
MATRIX="$HERE/matrix.tsv"

BRANCH="rc-1.2.0"
RESULTS="$HERE/results"
rows=()
while [ $# -gt 0 ]; do
  case "$1" in
    --branch)  BRANCH="$2"; shift 2 ;;
    --results) RESULTS="$2"; shift 2 ;;
    -*)        echo "unknown flag: $1" >&2; exit 2 ;;
    *)         rows+=("$1"); shift ;;
  esac
done
mkdir -p "$RESULTS"

[ -f "$INSTALLER" ] || { echo "installer not found: $INSTALLER" >&2; exit 1; }
command -v docker >/dev/null 2>&1 || { echo "docker not found" >&2; exit 1; }

run_row() {
  local name="$1" image="$2" plat="$3" stock="$4"
  local log="$RESULTS/$name.log"
  echo ">>> $name  ($image  $plat  python=$stock)"
  docker run --rm --platform "$plat" \
    -v "$INSTALLER:/verify/install.sh:ro" \
    -v "$HERE/verify-inside.sh:/verify/verify-inside.sh:ro" \
    -e CHALIE_BRANCH="$BRANCH" -e ROW_NAME="$name" \
    -e ROW_STOCK_PYTHON="$stock" \
    "$image" bash /verify/verify-inside.sh \
    >"$log" 2>&1
  local verdict
  verdict="$(grep -oE 'VERDICT=[A-Z-]+' "$log" | tail -1 | cut -d= -f2)"
  echo "${verdict:-NO-VERDICT}" >"$RESULTS/$name.verdict"
  echo "<<< $name  ->  ${verdict:-NO-VERDICT}"
}

selected() {
  [ ${#rows[@]} -eq 0 ] && return 0
  printf '%s\n' "${rows[@]}" | grep -qx "$1"
}

while IFS=$'\t' read -r name image plat stock; do
  case "$name" in ''|\#*) continue ;; esac
  selected "$name" || continue
  run_row "$name" "$image" "$plat" "${stock:-stock}"
done < "$MATRIX"

echo
echo "=== SUMMARY (branch $BRANCH) ==="
bad=0
while IFS= read -r v; do
  verdict="$(cat "$v")"
  printf '  %-22s %s\n' "$(basename "$v" .verdict)" "$verdict"
  case "$verdict" in PASS) ;; *) bad=1 ;; esac
done < <(find "$RESULTS" -maxdepth 1 -type f -name '*.verdict' -print | sort)
exit "$bad"
