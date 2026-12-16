#!/usr/bin/env bash
set -euo pipefail

CHALIE_HOME="$HOME/.chalie"
CHALIE_RUNTIME_BIN="$HOME/.local/bin"
CHALIE_REPO="chalie-ai/chalie"
GITHUB_API="https://api.github.com/repos/$CHALIE_REPO/releases/latest"

_BRANCH=""
_TAG=""

_reset="\033[0m"
_bold="\033[1m"
_pink="\033[38;5;205m"
_green="\033[38;5;85m"
_yellow="\033[38;5;221m"
_red="\033[38;5;203m"

_info()    { printf "  ${_pink}→${_reset}  %s\n" "$*"; }
_ok()      { printf "  ${_green}✓${_reset}  %s\n" "$*"; }
_warn()    { printf "  ${_yellow}⚠${_reset}  %s\n" "$*"; }
_error()   { printf "  ${_red}✗${_reset}  %s\n" "$*" >&2; }
_section() { printf "\n${_bold}${_pink}%s${_reset}\n" "$*"; }
_banner() {
  printf "\n"
  printf "${_pink}  ┌─────────────────────────────────────────────┐${_reset}\n"
  printf "${_pink}  │${_reset}    ${_bold}Chalie Installer${_reset}                         ${_pink}│${_reset}\n"
  printf "${_pink}  │${_reset}    Built for day 300.                       ${_pink}│${_reset}\n"
  printf "${_pink}  └─────────────────────────────────────────────┘${_reset}\n"
  printf "\n"
}

_parse_args() {
  while [[ $# -gt 0 ]]; do
    local arg="$1"
    case "$arg" in
      --branch=*)              _BRANCH="${arg#--branch=}"; shift ;;
      --branch)                _BRANCH="$2"; shift 2 ;;
      --tag=*)                 _TAG="${arg#--tag=}"; shift ;;
      --tag)                   _TAG="$2"; shift 2 ;;
      --disable-default-tools) shift ;;
      *) shift ;;
    esac
  done
}

_detect_os() {
  case "$OSTYPE" in
    darwin*)  echo "darwin" ;;
    linux*)   echo "linux" ;;
    *)
      _error "Unsupported OS: $OSTYPE"
      _error "Chalie supports macOS (Apple Silicon) and Linux (amd64/arm64)."
      exit 1
      ;;
  esac
}

_detect_arch() {
  local machine
  machine="$(uname -m)"
  case "$machine" in
    x86_64)           echo "amd64" ;;
    arm64|aarch64)    echo "arm64" ;;
    *)
      _error "Unsupported architecture: $machine"
      exit 1
      ;;
  esac
}

_detect_linux_distro() {
  if [[ -f /etc/os-release ]]; then
    # shellcheck disable=SC1091
    . /etc/os-release
    echo "${ID_LIKE:-$ID}"
  else
    echo "unknown"
  fi
}

_cli_bin_dir() {
  if [[ "$(_detect_os)" == "linux" ]]; then
    echo "/usr/local/bin"
  else
    echo "$HOME/.local/bin"
  fi
}

PYTHON=""
_MANAGED_PYTHON="3.12"

_python_version_ok() {
  local py="${1:-python3}"
  if ! command -v "$py" >/dev/null 2>&1; then
    return 1
  fi
  local ver
  ver="$("$py" --version 2>&1 | grep -oE '[0-9]+\.[0-9]+')"
  local major minor
  major="$(echo "$ver" | cut -d. -f1)"
  minor="$(echo "$ver" | cut -d. -f2)"
  [[ "$major" -gt 3 ]] || { [[ "$major" -eq 3 ]] && [[ "$minor" -ge 11 ]]; }
}

_needs_sudo() {
  if [[ "$(id -u)" -eq 0 ]]; then
    return 1
  fi
  if ! command -v sudo >/dev/null 2>&1; then
    _error "This step requires root privileges but 'sudo' is not available."
    _error "Either run the installer as root or install sudo first."
    exit 1
  fi
  return 0
}

_run_privileged() {
  if _needs_sudo; then
    sudo "$@"
  else
    "$@"
  fi
}

_install_build_deps() {
  local os
  os="$(_detect_os)"
  [[ "$os" != "linux" ]] && return 0

  _section "System Build Dependencies"
  local distro
  distro="$(_detect_linux_distro)"
  case "$distro" in
    *debian*|*ubuntu*)
      _run_privileged apt-get update -qq
      local -a browser_pkgs=()
      local pkg
      for pkg in libasound2 libatk-bridge2.0-0 libatk1.0-0 libatspi2.0-0 libcairo2 \
                 libcups2 libdbus-1-3 libdrm2 libgbm1 libglib2.0-0 libnspr4 libnss3 \
                 libpango-1.0-0 libx11-6 libxcb1 libxcomposite1 libxdamage1 libxext6 \
                 libxfixes3 libxkbcommon0 libxrandr2 libfontconfig1 libfreetype6 \
                 fonts-liberation fonts-noto-color-emoji fonts-unifont fonts-ipafont-gothic \
                 fonts-wqy-zenhei fonts-tlwg-loma-otf fonts-freefont-ttf; do
        if apt-cache show "${pkg}t64" >/dev/null 2>&1; then
          browser_pkgs+=("${pkg}t64")
        else
          browser_pkgs+=("$pkg")
        fi
      done
      _run_privileged apt-get install -y --no-install-recommends \
        build-essential libffi-dev libsqlite3-dev gettext-base curl unzip \
        python3-venv libgl1 "${browser_pkgs[@]}"
      ;;
    *fedora*|*rhel*|*centos*)
      _run_privileged dnf install -y gcc gcc-c++ make libffi-devel sqlite-devel \
        gettext curl unzip mesa-libGL \
        nss nspr atk at-spi2-atk at-spi2-core cups-libs libdrm libxkbcommon \
        libXcomposite libXdamage libXrandr libXext libXfixes libX11 libxcb \
        mesa-libgbm pango cairo alsa-lib \
        liberation-sans-fonts liberation-serif-fonts liberation-mono-fonts \
        google-noto-sans-cjk-ttc-fonts google-noto-sans-thai-fonts \
        google-noto-emoji-color-fonts
      ;;
    *)
      _error "Unsupported Linux distribution: '$distro'"
      _error ""
      _error "Chalie supports Debian/Ubuntu (apt) and Fedora/RHEL/CentOS (dnf)."
      _error "Installing here would leave the browser unable to start, so the"
      _error "installer stops instead of producing a half-working instance."
      _error ""
      _error "Docker works on any distribution: https://chalie.ai/guide/installation"
      exit 1
      ;;
  esac
  _ok "Build dependencies ready"
}

_choose_python() {
  _section "Python"
  if _python_version_ok python3; then
    _ok "Found $(python3 --version 2>&1)"
    PYTHON="$(command -v python3)"
    return 0
  fi
  _info "No Python 3.11+ found; installing a managed Python $_MANAGED_PYTHON with uv"
  _ensure_uv || true
  _install_managed_python
}

_fetch_latest_tag() {
  local tag
  tag="$(curl -fsSL "$GITHUB_API" 2>/dev/null | grep '"tag_name"' | head -1 | cut -d'"' -f4)"
  if [[ -z "$tag" ]]; then
    _error "Could not fetch latest release tag from GitHub."
    _error "Check your internet connection and try again."
    exit 1
  fi
  echo "$tag"
}

_download_release() {
  local is_upgrade=false
  local current_version="unknown"
  if [[ -d "$CHALIE_HOME/app" ]]; then
    is_upgrade=true
    current_version="$(cat "$CHALIE_HOME/app/VERSION" 2>/dev/null || echo unknown)"
  fi

  if [[ "$is_upgrade" == true ]]; then
    _section "Upgrading Chalie"
    _info "Installed version: $current_version"
  else
    _section "Downloading Chalie"
  fi

  local ref tarball_url
  if [[ -n "$_TAG" ]]; then
    ref="$_TAG"
    _info "Tag: $ref"
    tarball_url="https://github.com/$CHALIE_REPO/archive/refs/tags/$ref.tar.gz"
  elif [[ -n "$_BRANCH" ]]; then
    ref="$_BRANCH"
    _info "Branch: $ref"
    tarball_url="https://github.com/$CHALIE_REPO/archive/refs/heads/$ref.tar.gz"
  else
    ref="$(_fetch_latest_tag)"
    _info "Latest release: $ref"
    tarball_url="https://github.com/$CHALIE_REPO/archive/refs/tags/$ref.tar.gz"
  fi

  local ref_version="${ref#v}"

  local tmp_dir
  tmp_dir="$(mktemp -d)"
  local tarball="$tmp_dir/chalie.tar.gz"

  _info "Downloading source archive…"
  local http_code
  http_code="$(curl -fSL -w '%{http_code}' --progress-bar "$tarball_url" -o "$tarball" 2>/dev/null)" || true

  if [[ ! -f "$tarball" ]] || [[ "$(stat -c%s "$tarball" 2>/dev/null || stat -f%z "$tarball" 2>/dev/null)" -lt 1024 ]]; then
    _error "Download failed (HTTP $http_code). The release archive could not be fetched."
    _error "URL: $tarball_url"
    _error "This usually means the ref '$ref' does not have a matching archive."
    rm -rf "$tmp_dir"
    exit 1
  fi

  if [[ "$is_upgrade" == true ]]; then
    _info "Removing old source…"
    rm -rf "$CHALIE_HOME/app/backend" \
           "$CHALIE_HOME/app/frontend" \
           "$CHALIE_HOME/app/resources" \
           "$CHALIE_HOME/app/installer" \
           "$CHALIE_HOME/app/docs" \
           "$CHALIE_HOME/app/scripts" \
           "$CHALIE_HOME/app/utils"
  fi

  _info "Extracting to $CHALIE_HOME/app/…"
  mkdir -p "$CHALIE_HOME/app"
  if ! tar -xzf "$tarball" --strip-components=1 -C "$CHALIE_HOME/app"; then
    _error "Extraction failed — downloaded file may be corrupt."
    _error "URL: $tarball_url"
    rm -rf "$tmp_dir"
    exit 1
  fi

  rm -rf "$tmp_dir"
  if [[ "$is_upgrade" == true ]]; then
    _ok "Upgraded: $current_version → $ref_version"
  else
    _ok "Source extracted ($ref)"
  fi
}

_ensure_uv() {
  if command -v uv >/dev/null 2>&1; then
    _ok "uv already installed"
    return
  fi
  _info "Installing uv (fast Python package manager)…"
  if ! curl --proto "=https" --proto-redir "=https" -LsSf https://astral.sh/uv/install.sh | sh; then
    _error "uv could not be installed — its installer from astral.sh failed to download or run."
    return 1
  fi
  export PATH="$HOME/.local/bin:$PATH"
  if ! command -v uv >/dev/null 2>&1; then
    _error "uv installation failed."
    return 1
  fi
  _ok "uv installed"
}

_managed_python_unavailable() {
  _error "$1"
  _error "Python 3.11+ is required. Please install it and re-run the installer."
  _error ""
  _error "Install options:"
  _error "  • macOS:         brew install python@3.12"
  _error "  • Debian/Ubuntu: sudo apt-get install python3 python3-pip python3-venv"
  _error "  • Fedora/RHEL:   sudo dnf install python3 python3-pip"
  _error "  • Download:      https://www.python.org/downloads/"
  exit 1
}

_install_managed_python() {
  if ! command -v uv >/dev/null 2>&1; then
    _managed_python_unavailable "uv is unavailable, so a managed Python could not be installed."
  fi
  _info "Downloading Python $_MANAGED_PYTHON…"
  if ! uv python install "$_MANAGED_PYTHON"; then
    _managed_python_unavailable "uv could not download a managed Python $_MANAGED_PYTHON (an outdated uv on PATH is one cause: upgrade it with 'uv self update')."
  fi
  PYTHON="$(uv python find --managed-python "$_MANAGED_PYTHON" 2>/dev/null \
            || uv python find --python-preference only-managed "$_MANAGED_PYTHON" 2>/dev/null || true)"
  if [[ -z "$PYTHON" ]] || [[ ! -x "$PYTHON" ]]; then
    _managed_python_unavailable "uv installed Python $_MANAGED_PYTHON but reported no usable interpreter for it."
  fi
  _ok "Managed Python $_MANAGED_PYTHON ready ($PYTHON)"
}

_setup_venv() {
  _section "Python Environment"
  local venv="$CHALIE_HOME/venv"
  local use_uv=true

  _ensure_uv || use_uv=false

  if [[ ! -d "$venv" ]]; then
    _info "Creating virtual environment…"
    if [[ "$use_uv" == "true" ]]; then
      uv venv "$venv" --python "$PYTHON"
    else
      [[ -n "$PYTHON" ]] || _managed_python_unavailable "uv is unavailable and the host has no Python 3.11+."
      "$PYTHON" -m venv "$venv"
    fi
  else
    _info "Reusing existing virtual environment"
  fi

  _info "Installing core dependencies (this may take a few minutes)…"
  if [[ "$use_uv" == "true" ]]; then
    uv pip install --exact --python "$venv/bin/python" -c "$CHALIE_HOME/app/backend/requirements.lock" -e "$CHALIE_HOME/app/backend"
  else
    "$venv/bin/pip" install --upgrade pip
    "$venv/bin/pip" install -c "$CHALIE_HOME/app/backend/requirements.lock" -e "$CHALIE_HOME/app/backend"
  fi

  _ok "Python environment ready"
  _info "Note: The embedding model (~400 MB) downloads on first 'chalie start', not now"
}

_BROWSER_VERSION="157.0.8103.38"

_install_browser() {
  _section "Headless Browser"
  local platform
  case "$(_detect_os)/$(_detect_arch)" in
    darwin/arm64) platform="mac-arm64" ;;
    linux/amd64)  platform="linux64" ;;
    linux/arm64)  platform="linux-arm64" ;;
  esac
  local url="https://storage.googleapis.com/chrome-for-testing-public/$_BROWSER_VERSION/$platform/chrome-headless-shell-$platform.zip"
  local dest="$CHALIE_HOME/app/resources/browser"
  local tmpdir
  tmpdir="$(mktemp -d)"
  _info "Downloading the headless browser ($_BROWSER_VERSION, $platform)…"
  curl --proto "=https" --proto-redir "=https" -fL --progress-bar -o "$tmpdir/browser.zip" "$url"
  unzip -q "$tmpdir/browser.zip" -d "$tmpdir"
  rm -rf "$dest"
  mkdir -p "$(dirname "$dest")"
  mv "$tmpdir/chrome-headless-shell-$platform" "$dest"
  rm -rf "$tmpdir"
  _ok "Headless browser ready ($dest)"
}

_download_voice_models() {
  _section "Voice Models"
  local k="https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0"
  local m="https://huggingface.co/UsefulSensors/moonshine/resolve/main/onnx/merged/base/float"
  local s="https://raw.githubusercontent.com/snakers4/silero-vad/v6.2.1/src/silero_vad/data"
  local d="$CHALIE_HOME/app/resources/voice-models"
  mkdir -p "$d/kokoro" "$d/moonshine/base"
  local pairs=(
    "$k/kokoro-v1.0.onnx|$d/kokoro/kokoro-v1.0.onnx"
    "$k/voices-v1.0.bin|$d/kokoro/voices-v1.0.bin"
    "$m/encoder_model.onnx|$d/moonshine/base/encoder_model.onnx"
    "$m/decoder_model_merged.onnx|$d/moonshine/base/decoder_model_merged.onnx"
    "$s/silero_vad.onnx|$d/silero_vad.onnx"
  )
  for p in "${pairs[@]}"; do
    local dest="${p#*|}"
    if [[ ! -f "$dest" ]]; then
      curl -fL -o "$dest.tmp" "${p%%|*}"
      mv "$dest.tmp" "$dest"
    fi
  done
  _ok "Voice models ready"
}

_install_deno() {
  _section "Deno Sandbox Runtime"
  local deno_bin="$CHALIE_RUNTIME_BIN/deno"
  if [[ -x "$deno_bin" ]] && "$deno_bin" --version >/dev/null 2>&1; then
    _ok "Deno already installed ($("$deno_bin" --version | head -1))"
    return 0
  fi

  local os arch tmpdir archive url
  os="$(_detect_os)"
  arch="$(_detect_arch)"
  case "$os/$arch" in
    darwin/amd64)  archive="deno-x86_64-apple-darwin.zip" ;;
    darwin/arm64)  archive="deno-aarch64-apple-darwin.zip" ;;
    linux/amd64)   archive="deno-x86_64-unknown-linux-gnu.zip" ;;
    linux/arm64)   archive="deno-aarch64-unknown-linux-gnu.zip" ;;
    *)
      _warn "No Deno build for $os/$arch — the code_agent sandbox will be unavailable"
      return 0
      ;;
  esac
  url="https://github.com/denoland/deno/releases/latest/download/$archive"

  mkdir -p "$CHALIE_RUNTIME_BIN"
  tmpdir="$(mktemp -d)"
  _info "Downloading Deno ($os/$arch)…"
  if ! curl -fsSL "$url" -o "$tmpdir/deno.zip"; then
    _warn "Deno download failed — the code_agent sandbox will be unavailable"
    rm -rf "$tmpdir"
    return 0
  fi
  if command -v unzip >/dev/null 2>&1; then
    unzip -o -q "$tmpdir/deno.zip" -d "$tmpdir"
  else
    _warn "unzip not found — cannot extract Deno; the code_agent sandbox will be unavailable"
    rm -rf "$tmpdir"
    return 0
  fi
  mv -f "$tmpdir/deno" "$deno_bin"
  chmod +x "$deno_bin"
  rm -rf "$tmpdir"
  _ok "Deno installed ($("$deno_bin" --version | head -1))"
}

_install_cli() {
  _section "CLI Wrapper"
  local cli_dir tmp_cli
  cli_dir="$(_cli_bin_dir)"
  tmp_cli="$(mktemp)"

  cat > "$tmp_cli" <<'CHALIE_CLI'
#!/usr/bin/env bash
CHALIE_HOME="${CHALIE_HOME:-$HOME/.chalie}"
PID_FILE="$CHALIE_HOME/chalie.pid"
LOG_FILE="$CHALIE_HOME/chalie.log"
DATA_DIR="$CHALIE_HOME/app/data"

_is_running() {
  [[ -f "$PID_FILE" ]] && kill -0 "$(cat "$PID_FILE")" 2>/dev/null
}

_port="31025"
_host="0.0.0.0"
_cmd=""
_args=()
while [[ $# -gt 0 ]]; do
  _arg="$1"
  case "$_arg" in
    --port=*) _port="${_arg#--port=}"; shift ;;
    --port)   _port="$2"; shift 2 ;;
    --host=*) _host="${_arg#--host=}"; shift ;;
    --host)   _host="$2"; shift 2 ;;
    --version|-V) _cmd="version"; shift ;;
    stop|restart|update|status|logs|help|version) _cmd="$_arg"; shift ;;
    *) _args+=("$_arg"); shift ;;
  esac
done
_cmd="${_cmd:-start}"

case "$_cmd" in
  start)
    _is_running && echo "Chalie is already running (PID $(cat "$PID_FILE"))" && exit 0
    mkdir -p "$DATA_DIR"
    rm -f "$PID_FILE"
    CHALIE_VENV="$CHALIE_HOME/venv" CHALIE_PID_FILE="$PID_FILE" \
      bash "$CHALIE_HOME/app/run.sh" --port="$_port" --host="$_host" \
      >> "$LOG_FILE" 2>&1 &
    _waited=0
    while [[ ! -s "$PID_FILE" ]] && [[ "$_waited" -lt 300 ]]; do
      sleep 0.1
      _waited=$((_waited + 1))
    done
    if [[ ! -s "$PID_FILE" ]]; then
      echo "Chalie failed to start — see $LOG_FILE" >&2
      exit 1
    fi
    echo "Chalie started → http://localhost:$_port"
    ;;
  stop)
    _is_running || { rm -f "$PID_FILE"; echo "Chalie is not running"; exit 0; }
    _pid="$(cat "$PID_FILE")"
    kill -INT "$_pid" 2>/dev/null || true
    _waited=0
    while kill -0 "$_pid" 2>/dev/null && [[ "$_waited" -lt 300 ]]; do
      sleep 0.1
      _waited=$((_waited + 1))
    done
    if kill -0 "$_pid" 2>/dev/null; then
      echo "Chalie (PID $_pid) did not stop within 30s — still running" >&2
      exit 1
    fi
    rm -f "$PID_FILE"
    echo "Chalie stopped"
    ;;
  restart)
    "$0" stop || exit 1
    "$0" --port="$_port" --host="$_host"
    ;;
  update)
    "$0" stop || exit 1
    curl -fsSL https://chalie.ai/install | bash
    "$0" --port="$_port" --host="$_host"
    ;;
  status)
    _is_running && echo "Running (PID $(cat "$PID_FILE"))" || echo "Not running"
    ;;
  logs)
    if [[ ! -f "$LOG_FILE" ]]; then
      echo "No log file found at $LOG_FILE" >&2
      exit 1
    fi
    if [[ -t 1 ]]; then
      tail -f "$LOG_FILE"
    else
      tail -n 50 "$LOG_FILE"
    fi
    ;;
  version)
    _ver=""
    for _vf in "$CHALIE_HOME/app/VERSION" "$CHALIE_HOME/app/backend/consumer.py"; do
      if [[ -f "$_vf" ]]; then
        if [[ "$_vf" == *.py ]]; then
          _ver=$(grep -oE 'APP_VERSION\s*=\s*"[^"]+"' "$_vf" 2>/dev/null | grep -oE '"[^"]+"' | tr -d '"')
        else
          _ver=$(cat "$_vf" | tr -d '[:space:]')
        fi
        [[ -n "$_ver" ]] && break
      fi
    done
    echo "chalie ${_ver:-unknown}"
    ;;
  help|*)
    echo "Usage: chalie [--port=N] [--host=H] [stop|restart|update|status|logs|version]"
    echo ""
    echo "  chalie                   Start on port 31025 (default)"
    echo "  chalie --port=9000       Start on a custom port"
    echo "  chalie --host=127.0.0.1  Bind to specific address"
    echo "  chalie stop              Stop Chalie"
    echo "  chalie restart           Restart Chalie"
    echo "  chalie update            Update to the latest release"
    echo "  chalie status            Check if Chalie is running"
    echo "  chalie logs              Follow the log"
    ;;
esac
CHALIE_CLI

  if [[ "$(_detect_os)" == "linux" ]]; then
    _run_privileged install -D -m 0755 "$tmp_cli" "$cli_dir/chalie"
  else
    mkdir -p "$cli_dir"
    install -m 0755 "$tmp_cli" "$cli_dir/chalie"
  fi
  rm -f "$tmp_cli"
  _ok "CLI installed at $cli_dir/chalie"

  if [[ "$cli_dir" != "$CHALIE_RUNTIME_BIN" && -f "$CHALIE_RUNTIME_BIN/chalie" ]]; then
    rm -f "$CHALIE_RUNTIME_BIN/chalie"
    _info "Removed the superseded CLI at $CHALIE_RUNTIME_BIN/chalie"
  fi

  _ensure_cli_on_path
}

_ensure_cli_on_path() {
  [[ "$(_detect_os)" == "linux" ]] && return 0

  local rc
  case "$(basename "${SHELL:-/bin/zsh}")" in
    zsh)  rc="$HOME/.zshrc" ;;
    bash) rc="$HOME/.bash_profile" ;;
    *)
      _warn "Add $(_cli_bin_dir) to PATH in your shell profile to use the chalie command"
      return 0
      ;;
  esac

  if ! grep -qF '.local/bin' "$rc" 2>/dev/null; then
    printf '\n# Added by Chalie installer\nexport PATH="$HOME/.local/bin:$PATH"\n' >> "$rc"
    _info "Added ~/.local/bin to PATH in $rc"
    _warn "Open a new terminal (or run 'source $rc') to use the chalie command"
  fi
}

_print_success() {
  printf "\n"
  printf "${_green}${_bold}  ┌─────────────────────────────────────────────┐${_reset}\n"
  printf "${_green}${_bold}  │${_reset}  ${_bold}Chalie is installed!${_reset}                        ${_green}${_bold}│${_reset}\n"
  printf "${_green}${_bold}  │${_reset}                                             ${_green}${_bold}│${_reset}\n"
  printf "${_green}${_bold}  │${_reset}    ${_pink}chalie${_reset}              Start on port 31025${_green}${_bold}│${_reset}\n"
  printf "${_green}${_bold}  │${_reset}    ${_pink}chalie --port=9000${_reset}  Custom port           ${_green}${_bold}│${_reset}\n"
  printf "${_green}${_bold}  │${_reset}    ${_pink}chalie stop${_reset}         Stop                  ${_green}${_bold}│${_reset}\n"
  printf "${_green}${_bold}  │${_reset}    ${_pink}chalie update${_reset}       Update to latest      ${_green}${_bold}│${_reset}\n"
  printf "${_green}${_bold}  │${_reset}    ${_pink}chalie logs${_reset}         Follow logs           ${_green}${_bold}│${_reset}\n"
  printf "${_green}${_bold}  └─────────────────────────────────────────────┘${_reset}\n"
  printf "\n"
}

main() {
  _parse_args "$@"

  local os arch
  os="$(_detect_os)"
  arch="$(_detect_arch)"

  if [[ "$os/$arch" == "darwin/amd64" ]]; then
    _error "Intel Macs are no longer supported."
    _error "onnxruntime no longer publishes wheels for Intel Macs."
    _error "An Apple Silicon Mac or Linux is required."
    exit 1
  fi

  _banner
  printf "  Platform: %s / %s\n\n" "$os" "$arch"

  _install_build_deps
  _choose_python
  _download_release
  _setup_venv
  _install_browser
  _download_voice_models
  _install_deno
  _install_cli
  _print_success

  if [[ -t 0 ]]; then
    printf "\n"
    read -r -p "  Start Chalie now? [Y/n] " _start_reply
    printf "\n"
    if [[ "${_start_reply,,}" != "n" ]]; then
      "$(_cli_bin_dir)/chalie" start
    fi
  fi
}

main "$@"
