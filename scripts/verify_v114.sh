#!/usr/bin/env bash
# Full verification pipeline for v1.14.0 after the workspace rebuild.
set -u
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
export VK_DRIVER_FILES=/home/z/my-project/.toolchain/mesa/root/usr/share/vulkan/icd.d/lvp_icd.json
export VK_ICD_FILENAMES=/home/z/my-project/.toolchain/mesa/root/usr/share/vulkan/icd.d/lvp_icd.json
export WGPU_BACKEND=vulkan
export LD_LIBRARY_PATH=/home/z/my-project/.toolchain/mesa/root/usr/lib/x86_64-linux-gnu
export CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0
cd /home/z/my-project
LOG=/tmp/verify.log
: > "$LOG"
step() { echo "=== $1 $(date +%H:%M:%S) ===" >> "$LOG"; }

step "lock refresh"
cargo check -q -p supportos-plus-core >> "$LOG" 2>&1 || { echo "CHECK FAILED" >> "$LOG"; exit 1; }
find target/debug/deps -maxdepth 1 -type f -name 'supportos_plus_core-*' -size +20M -delete 2>/dev/null

step "fmt"
cargo fmt --all -- --check >> "$LOG" 2>&1 && echo "fmt: clean" >> "$LOG" || echo "fmt: FAIL" >> "$LOG"

step "clippy workspace"
cargo clippy --locked --workspace --all-targets -- -D warnings >> "$LOG" 2>&1 \
  && echo "clippy: clean" >> "$LOG" || echo "clippy: FAIL" >> "$LOG"
find target/debug/deps -maxdepth 1 -type f -size +40M -name 'supportos*' -delete 2>/dev/null

step "xtask gates"
for g in gate unwrap-policy budgets verify-icons "strip-comments --check"; do
  cargo run --locked -q -p supportos-plus-xtask -- $g >> "$LOG" 2>&1 \
    && echo "gate $g: ok" >> "$LOG" || echo "gate $g: FAIL" >> "$LOG"
done

step "core tests"
cargo test --locked -q -p supportos-plus-core > /tmp/core2.log 2>&1
grep -aE 'test result' /tmp/core2.log | tail -2 >> "$LOG"
find target/debug/deps -maxdepth 1 -type f -name 'supportos_plus_core-*' -size +20M -delete 2>/dev/null

step "shell lib tests"
cargo test --locked -q -p supportos-plus-app-shell --lib > /tmp/shell_lib2.log 2>&1
grep -aE 'test result' /tmp/shell_lib2.log | tail -1 >> "$LOG"
find target/debug/deps -maxdepth 1 -type f -name 'supportos_plus_app_shell-*' -size +20M -delete 2>/dev/null

step "END $(df -h / | tail -1 | awk '{print $4}') free"
grep -aE '^===|: ok|: clean|: FAIL|test result' "$LOG"
