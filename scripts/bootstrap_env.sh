#!/usr/bin/env bash
# Rebuild the sandbox toolchain after a recycle. Git-tracked so it always
# survives. No credentials inside: pass the GitHub token via GH_TOKEN env.
#
#   GH_TOKEN=ghp_xxx scripts/bootstrap_env.sh
#
# Idempotent: safe to re-run; each step skips if already present.
set -euo pipefail

export CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0

log() { echo "[bootstrap] $*"; }

# --- 1. Credentials (token from environment; nothing stored in the repo) -----
if [ -n "${GH_TOKEN:-}" ]; then
  if ! grep -q github.com "$HOME/.git-credentials" 2>/dev/null; then
    log "writing git credentials from GH_TOKEN"
    printf 'https://kimpearce888:%s@github.com\n' "$GH_TOKEN" > "$HOME/.git-credentials"
    chmod 600 "$HOME/.git-credentials"
    git config --global credential.helper store
  fi
  mkdir -p "$HOME/.config/gh"
  cat > "$HOME/.config/gh/hosts.yml" <<EOF
github.com:
  oauth_token: $GH_TOKEN
  user: kimpearce888
  git_protocol: https
EOF
  chmod 600 "$HOME/.config/gh/hosts.yml"
else
  log "GH_TOKEN not set; skipping credential setup (public git ops still work)"
fi

# --- 2. Rust toolchain pinned by rust-toolchain.toml (1.99.1) ----------------
if ! command -v cargo >/dev/null 2>&1; then
  log "installing rustup + pinned toolchain"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --default-toolchain none --profile minimal
fi
export PATH="$HOME/.cargo/bin:$PATH"
if ! cargo --version >/dev/null 2>&1; then
  rustup toolchain install 1.99.1 --component rustfmt,clippy,rust-analyzer
fi
rustup default 1.99.1 || true

# --- 3. gh CLI ----------------------------------------------------------------
mkdir -p "$HOME/.local/bin"
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH";; esac
if ! command -v gh >/dev/null 2>&1; then
  log "installing gh CLI"
  GH_VER=2.76.2
  curl -sL "https://github.com/cli/cli/releases/download/v${GH_VER}/gh_${GH_VER}_linux_amd64.tar.gz" -o /tmp/gh.tgz
  tar -xzf /tmp/gh.tgz -C /tmp
  install -m755 "/tmp/gh_${GH_VER}_linux_amd64/bin/gh" "$HOME/.local/bin/gh"
  rm -rf /tmp/gh.tgz "/tmp/gh_${GH_VER}_linux_amd64"
fi

MESA_DIR="$HOME/my-project/.toolchain/mesa"

# --- 4. Vulkan software driver (lavapipe) for wgpu/kittest rendering ----------
# No root available: extract Debian trixie mesa-vulkan-drivers into
# $MESA_DIR (inside the repo dir, git-ignored) so it survives sandbox
# recycles. /tmp is volatile and once wiped mid-session, breaking e2e.
# Pin 25.0.7-2+deb13u1: it links libLLVM.so.19.1 which is already on the system
# image; sid builds (26.x) need libLLVM.so.22.1 + glibc 2.44 and do NOT work.
MESA_DIR="$HOME/my-project/.toolchain/mesa"
ICD="$MESA_DIR/root/usr/share/vulkan/icd.d/lvp_icd.json"
if [ ! -e "$ICD" ] && ! ls /usr/share/vulkan/icd.d/lvp_icd*.json >/dev/null 2>&1; then
  log "extracting lavapipe from Debian debs into $MESA_DIR"
  mkdir -p "$MESA_DIR" && cd "$MESA_DIR"
  curl -sL "http://deb.debian.org/debian/pool/main/m/mesa/mesa-vulkan-drivers_25.0.7-2+deb13u1_amd64.deb" -o mvd.deb
  dpkg-deb -x mvd.deb root && rm mvd.deb
  cd - >/dev/null
  MESA_ROOT="$MESA_DIR/root" python3 - <<'PY'
import json, os
root = os.environ["MESA_ROOT"]
p = root + "/usr/share/vulkan/icd.d/lvp_icd.json"
d = json.load(open(p))
d["ICD"]["library_path"] = root + "/usr/lib/x86_64-linux-gnu/libvulkan_lvp.so"
json.dump(d, open(p, "w"), indent=2)
PY
fi
if ls /usr/share/vulkan/icd.d/lvp_icd*.json >/dev/null 2>&1; then
  export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd*.json
  export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd*.json
elif [ -e "$ICD" ]; then
  export VK_DRIVER_FILES="$ICD"
  export VK_ICD_FILENAMES="$ICD"
  export LD_LIBRARY_PATH="$MESA_DIR/root/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
else
  log "WARNING: no lavapipe found — kittest suites will fail; re-run this script"
fi
export WGPU_BACKEND=vulkan
log "vulkan icd: ${VK_DRIVER_FILES:-system}"

# --- 5. cargo-deny -------------------------------------------------------------
if ! command -v cargo-deny >/dev/null 2>&1; then
  log "installing cargo-deny 0.22.3 (deny.toml needs the 0.22 schema)"
  cargo install cargo-deny --locked --version 0.22.3 -q 2>/dev/null \
    || cargo install cargo-deny --locked -q
fi

log "done"
