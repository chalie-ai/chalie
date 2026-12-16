#!/usr/bin/env bash
set -uo pipefail

BRANCH="${CHALIE_BRANCH:?CHALIE_BRANCH required}"
NAME="${ROW_NAME:-unknown}"
STOCK_PYTHON="${ROW_STOCK_PYTHON:-stock}"
MANAGED_SERIES="3.12"
INSTALLER="${INSTALLER_PATH:-/verify/install.sh}"
PORT="31025"

say()    { printf '\n=== %s ===\n' "$*"; }
result() { printf 'RESULT %s\n' "$*"; }

_chalie_cli() { command -v chalie 2>/dev/null || echo "$HOME/.local/bin/chalie"; }

_ensure_stock_python() {
  if command -v python3 >/dev/null 2>&1; then
    echo "stock python3 already present: $(python3 --version 2>&1)"
    return 0
  fi
  echo "installing distro stock python3 (prerequisite the installer does not provide)…"
  if   command -v apt-get >/dev/null 2>&1; then apt-get update -qq && apt-get install -y python3
  elif command -v dnf     >/dev/null 2>&1; then dnf install -y python3
  fi
  if command -v python3 >/dev/null 2>&1; then
    echo "stock python3 now: $(python3 --version 2>&1)"
    return 0
  fi
  echo "stock python3 STILL-ABSENT after install attempt (package manager could not run here)"
  return 1
}

say "environment ($NAME)"
# shellcheck disable=SC1091
. /etc/os-release 2>/dev/null || true
echo "distro-id=${ID:-?} version=${VERSION_ID:-?} id-like=${ID_LIKE:-}"
echo "arch=$(uname -m)"

say "prerequisite: distro stock python3 ($STOCK_PYTHON)"
if [[ "$STOCK_PYTHON" = "none" ]]; then
  echo "SKIPPED by matrix — this row runs the installer on a host with NO python3"
elif ! _ensure_stock_python; then
  result "reason=stock-python-prereq-unavailable"
  echo "VERDICT=FAIL $NAME"
  exit 0
fi
if command -v python3 >/dev/null 2>&1; then py_ver="$(python3 --version 2>&1)"; else py_ver="none"; fi
echo "python3=$py_ver  bash=$(command -v bash || echo ABSENT)  curl=$(command -v curl || echo ABSENT)"
result "python=$py_ver"
if [[ "$STOCK_PYTHON" = "none" ]] && [[ "$py_ver" != "none" ]]; then
  result "reason=nopython-row-but-python3-present($py_ver)"
  echo "VERDICT=FAIL $NAME"
  exit 0
fi

say "installer (--branch=$BRANCH)"
inst_log="/tmp/install.log"
TO=""; command -v timeout >/dev/null 2>&1 && TO="timeout 1800"
$TO bash "$INSTALLER" --branch="$BRANCH" 2>&1 | tee "$inst_log"
inst_rc="${PIPESTATUS[0]}"
result "installer_rc=$inst_rc"

say "expectation: venv built from a uv-managed CPython $MANAGED_SERIES"
managed_ok=0
uv_root="${XDG_DATA_HOME:-$HOME/.local/share}/uv/python"
venv_py="$(readlink -f "$HOME/.chalie/venv/bin/python" 2>/dev/null || echo none)"
venv_ver="$("$HOME/.chalie/venv/bin/python" -c \
  'import sys; print("%d.%d.%d" % sys.version_info[:3])' 2>/dev/null || echo none)"
echo "uv-python-root=$uv_root"
echo "venv-interpreter=$venv_py"
echo "venv-version=$venv_ver"
if [[ "$venv_py" == "$uv_root/"* ]]; then
  case "$venv_ver" in
    "$MANAGED_SERIES".*) managed_ok=1 ;;
    *) ;;
  esac
fi
result "managed_python=$([[ "$managed_ok" = "1" ]] && echo ok || echo fail)"

VENV="$HOME/.chalie/venv"
APP="$HOME/.chalie/app"
ort_ok=0
ready=0
if [[ -x "$VENV/bin/python" ]]; then
  say "dependency audit — python imports"
  "$VENV/bin/python" - <<'PY'
import sys
hard_ok = True
try:
    import onnxruntime as ort
    if "CPUExecutionProvider" not in ort.get_available_providers():
        print("ONNXRUNTIME-NO-CPU-PROVIDER"); hard_ok = False
    print("onnxruntime", ort.__version__, "CPUExecutionProvider")
except Exception as e:
    print("ONNXRUNTIME-IMPORT-FAIL:", repr(e)); hard_ok = False
for m in ("numpy", "tokenizers", "soundfile", "kokoro_onnx", "moonshine_onnx"):
    try:
        __import__(m); print("import-ok", m)
    except Exception as e:
        print("import-FAIL", m, repr(e)); hard_ok = False
sys.exit(0 if hard_ok else 3)
PY
  audit_rc=$?
  [[ "$audit_rc" -eq 0 ]] && ort_ok=1
  result "dep_audit_rc=$audit_rc"

  say "dependency audit — installer-managed artifacts on disk"
  vm="$APP/resources/voice-models"
  for f in kokoro/kokoro-v1.0.onnx kokoro/voices-v1.0.bin \
           moonshine/base/encoder_model.onnx moonshine/base/decoder_model_merged.onnx \
           silero_vad.onnx; do
    if [[ -s "$vm/$f" ]]; then
      echo "voice-model-ok   $f ($(stat -c%s "$vm/$f" 2>/dev/null || stat -f%z "$vm/$f" 2>/dev/null) bytes)"
    else
      echo "voice-model-MISS $f"
    fi
  done
  deno_v="$("$HOME/.local/bin/deno" --version 2>/dev/null | head -1 || echo ABSENT)"
  echo "deno=$deno_v"
  browser="$APP/resources/browser/chrome-headless-shell"
  [[ -x "$browser" ]] && echo "browser-ok   $browser" || echo "browser-MISS $browser"
  cli_path="$(_chalie_cli)"
  cli_v="$("$cli_path" version 2>/dev/null || echo ABSENT)"
  echo "chalie-cli=$cli_v (resolved: $cli_path)"

  say "installed footprint on disk"
  du -sh "$HOME/.chalie" "$HOME/.local/bin" 2>/dev/null
  du -sc "$HOME/.chalie" "$HOME/.local/bin" 2>/dev/null | tail -1
else
  say "dependency audit — SKIPPED (no venv; installer did not reach it)"
  result "dep_audit_rc=skipped"
fi

web_ok=0; chromium_ok=0; voice_ok=0; deno_ok=0

if [[ "$ort_ok" = "1" ]]; then
  say "boot"
  "$(_chalie_cli)" start

  for i in $(seq 1 60); do
    body="$(curl -s -w '\n%{http_code}' "http://localhost:$PORT/ready" 2>/dev/null)"
    code="$(printf '%s' "$body" | tail -n1)"
    [[ -n "$code" ]] || code="000"
    echo "poll $i: /ready -> $code"
    if [[ "$code" = "200" ]]; then
      ready=1
      echo "  components: $(printf '%s' "$body" | head -n1)"
      break
    fi
    sleep 8
  done
  result "ready_http=$([[ "$ready" = "1" ]] && echo 200 || echo timeout)"
  if [[ "$ready" != "1" ]]; then
    echo "--- last /ready body ---"; printf '%s\n' "$body" | head -n1
    echo "--- chalie.log (tail) ---"; tail -n 60 "$HOME/.chalie/chalie.log" 2>/dev/null
  fi
fi

if [[ "$ready" = "1" ]]; then
  say "probe: webserver"
  idx="$(curl -s -w '\n%{http_code}' "http://localhost:$PORT/" 2>/dev/null)"
  idx_code="$(printf '%s' "$idx" | tail -n1)"
  if [[ "$idx_code" = "200" ]] && printf '%s' "$idx" | grep -qi '<html'; then
    web_ok=1
  else
    echo "GET / -> $idx_code, body head:"; printf '%s' "$idx" | head -c 400
  fi
  result "webserver=$([[ "$web_ok" = "1" ]] && echo ok || echo fail)"

  say "probe: chromium"
  ( cd "$APP/backend" && "$VENV/bin/python" - "$PORT" <<'PY'
import sys
from tools.browser.session import run_verb

env = run_verb(1, "open", {"url": f"http://localhost:{sys.argv[1]}/"})
assert not env["error"], env["error"]
print("chromium navigated, title=%r" % env["page"]["title"])
PY
  )
  [[ $? -eq 0 ]] && chromium_ok=1
  result "chromium=$([[ "$chromium_ok" = "1" ]] && echo ok || echo fail)"

  say "probe: voice (Kokoro TTS → Moonshine STT round trip)"
  ( cd "$APP/backend" && "$VENV/bin/python" - <<'PY'
from services.voice_transcript_service import VoiceTranscriptService
from services.speech_to_text_service import get_service as stt_service

_, sample_rate, wav = VoiceTranscriptService.instance().synthesize(
    "The quick brown fox jumps over the lazy dog."
)
assert wav, "Kokoro produced no audio"
print("kokoro synthesized %d bytes at %d Hz" % (len(wav), sample_rate))

stt = stt_service()
assert stt.ensure_loaded(), "Moonshine failed to load (missing model files: %r)" % (
    stt.missing_model_files(),
)

text = stt.transcribe(wav)
assert text.strip(), "Moonshine returned empty text for synthesized speech"
print("moonshine transcribed: %r" % text)
PY
  )
  [[ $? -eq 0 ]] && voice_ok=1
  result "voice=$([[ "$voice_ok" = "1" ]] && echo ok || echo fail)"

  say "probe: deno"
  deno_script="$(mktemp -d)/probe.ts"
  echo 'console.log("deno-probe-ok");' > "$deno_script"
  if "$HOME/.local/bin/deno" run --no-config -A "$deno_script" 2>&1 | grep -q 'deno-probe-ok'; then
    deno_ok=1
  fi
  result "deno=$([[ "$deno_ok" = "1" ]] && echo ok || echo fail)"

  say "resident memory after all probes"
  rss_kb=0; rss_n=0
  if [[ -d /proc ]]; then
    for _p in /proc/[0-9]*; do
      tr '\0' ' ' < "$_p/cmdline" 2>/dev/null | grep -q "$HOME/.chalie" || continue
      _r="$(awk '/^VmRSS:/{print $2}' "$_p/status" 2>/dev/null)"
      [[ -n "$_r" ]] && { rss_kb=$((rss_kb + _r)); rss_n=$((rss_n + 1)); }
    done
  else
    _ps="$(ps -eo rss,args 2>/dev/null | grep "$HOME/.chalie" | grep -v grep)"
    rss_kb="$(printf '%s' "$_ps" | awk '{s+=$1} END {print s+0}')"
    rss_n="$(printf '%s\n' "$_ps" | grep -c .)"
  fi
  if [[ "$rss_n" -gt 0 ]]; then
    echo "chalie RSS total: $((rss_kb / 1024)) MB across $rss_n process(es)"
  else
    echo "chalie RSS UNAVAILABLE — no process matched $HOME/.chalie"
  fi
fi

say "verdict"
if [[ "$inst_rc" = "0" ]] && [[ "$ort_ok" = "1" ]] && [[ "$ready" = "1" ]] \
   && [[ "$web_ok" = "1" ]] && [[ "$chromium_ok" = "1" ]] \
   && [[ "$voice_ok" = "1" ]] && [[ "$deno_ok" = "1" ]] \
   && [[ "$managed_ok" = "1" ]]; then
  echo "VERDICT=PASS $NAME"
else
  echo "VERDICT=FAIL $NAME"
fi
