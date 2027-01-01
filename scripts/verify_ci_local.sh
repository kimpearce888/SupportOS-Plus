#!/usr/bin/env bash
# Local replica of .github/workflows/ci.yml — run this instead of waiting
# for CI to learn whether main is green. Exits non-zero on the first red
# step. The kittest step needs a Vulkan rasterizer: VK_DRIVER_FILES,
# VK_ICD_FILENAMES, WGPU_BACKEND=vulkan are read from the environment
# (scripts/bootstrap_env.sh exports them).
set -uo pipefail

export CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0
export CARGO_TERM_COLOR=always

step() {
  local name="$1"; shift
  echo "=== [$name] $*"
  if "$@"; then
    echo "=== [$name] PASS"
  else
    echo "=== [$name] FAIL (exit $?)"
    exit 1
  fi
}

step gate           cargo run --locked -q -p supportos-plus-xtask -- gate
step unwrap-policy  cargo run --locked -q -p supportos-plus-xtask -- unwrap-policy
step budgets        cargo run --locked -q -p supportos-plus-xtask -- budgets
step fmt            cargo fmt --all --check
step verify-icons   cargo run --locked -q -p supportos-plus-xtask -- verify-icons
step strip-comments cargo run --locked -q -p supportos-plus-xtask -- strip-comments --check
step clippy         cargo clippy --locked --workspace --all-targets -- -D warnings
step test           cargo test --locked --workspace
step clippy-sandbox cargo clippy --locked -p supportos-plus-core --all-targets --features sandbox -- -D warnings
step test-sandbox   cargo test --locked -p supportos-plus-core --features sandbox
step deny           cargo deny --all-features check advisories licenses bans sources
step kittest        cargo test --locked --no-fail-fast -p supportos-plus-app-shell --features kittest-ui --

echo "CI replica: ALL GREEN"
