#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LOCK="$SCRIPT_DIR/backend/requirements.lock"

export PATH="$HOME/.local/bin:$PATH"

_PORT=31025
_HOST="0.0.0.0"

while [[ $# -gt 0 ]]; do
  _arg="$1"
  case "$_arg" in
    --port=*)   _PORT="${_arg#--port=}"; shift ;;
    --port)     _PORT="$2"; shift 2 ;;
    --host=*)   _HOST="${_arg#--host=}"; shift ;;
    --host)     _HOST="$2"; shift 2 ;;
    *) shift ;;
  esac
done

if [[ -n "${VIRTUAL_ENV:-}" ]]; then
  PYTHON="$VIRTUAL_ENV/bin/python"
elif [[ -n "${CHALIE_VENV:-}" ]] && [[ -d "$CHALIE_VENV" ]]; then
  PYTHON="$CHALIE_VENV/bin/python"
elif [[ -d "$HOME/.chalie/venv" ]]; then
  PYTHON="$HOME/.chalie/venv/bin/python"
else
  PYTHON="$(command -v python3)"
fi

if command -v uv >/dev/null 2>&1; then
  _install() { uv pip install --python "$PYTHON" "$@"; }
else
  _install() { "$PYTHON" -m pip install --user "$@"; }
fi

_install -c "$LOCK" -e "$SCRIPT_DIR/backend"

_PY_PID=""
_forward_signal() {
  if [[ -n "$_PY_PID" ]]; then
    kill -INT "$_PY_PID" 2>/dev/null || true
  fi
}
trap _forward_signal INT TERM

while true; do
  "$PYTHON" "$SCRIPT_DIR/backend/run.py" --port="$_PORT" --host="$_HOST" &
  _PY_PID=$!
  if [[ -n "${CHALIE_PID_FILE:-}" ]]; then
    printf '%s\n' "$_PY_PID" > "$CHALIE_PID_FILE"
  fi
  _EXIT=0
  wait "$_PY_PID" || _EXIT=$?
  while kill -0 "$_PY_PID" 2>/dev/null; do
    _EXIT=0
    wait "$_PY_PID" || _EXIT=$?
  done
  if [[ "$_EXIT" -ne 42 ]]; then
    exit $_EXIT
  fi
  echo "→ Restart requested (exit 42). Re-syncing deps and relaunching..."
  _install -c "$LOCK" -e "$SCRIPT_DIR/backend"
done
