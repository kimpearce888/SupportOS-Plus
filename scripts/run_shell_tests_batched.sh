#!/usr/bin/env bash
# Run app-shell test targets one at a time, deleting each large binary
# afterwards so the 10 GB sandbox disk survives the full suite.
set -u
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
export VK_DRIVER_FILES=/home/z/my-project/.toolchain/mesa/root/usr/share/vulkan/icd.d/lvp_icd.json
export VK_ICD_FILENAMES=/home/z/my-project/.toolchain/mesa/root/usr/share/vulkan/icd.d/lvp_icd.json
export WGPU_BACKEND=vulkan
export LD_LIBRARY_PATH=/home/z/my-project/.toolchain/mesa/root/usr/lib/x86_64-linux-gnu
export CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0
cd /home/z/my-project

SUMMARY=/tmp/shell_summary.txt
: > "$SUMMARY"

run_target() {
  local label="$1"
  local filter="$2"
  echo "=== $label ($(date +%H:%M:%S)) ===" >> "$SUMMARY"
  if [ -n "$filter" ]; then
    cargo test --locked --no-fail-fast -q -p supportos-plus-app-shell --features kittest-ui \
      --test "$label" -- "$filter" >> "$SUMMARY" 2>&1
  else
    cargo test --locked --no-fail-fast -q -p supportos-plus-app-shell --features kittest-ui \
      --test "$label" >> "$SUMMARY" 2>&1
  fi
  local status=$?
  echo "--- exit=$status" >> "$SUMMARY"
  # delete the built binary for this target to free disk
  find target/debug/deps -maxdepth 1 -type f -name "${label}-*" -size +20M -delete 2>/dev/null
  echo "disk: $(df -h / | tail -1 | awk '{print $4}') free" >> "$SUMMARY"
}

cargo test --locked --no-fail-fast -q -p supportos-plus-app-shell --lib > /tmp/shell_lib.log 2>&1
echo "=== lib unit tests exit=$? ===" >> "$SUMMARY"
grep -aE 'test result' /tmp/shell_lib.log | tail -2 >> "$SUMMARY"
find target/debug/deps -maxdepth 1 -type f -name 'supportos_plus-*' -size +20M -delete 2>/dev/null

for t in kittest_sample_workspace e2e_full_workflow style_lint kittest_list_pages \
         kittest_onboarding_page kittest_settings_page kittest_inbox_page \
         kittest_dashboard_page kittest_reports_page kittest_wide_displays \
         kittest_widgets kittest_ai_center_page kittest_automation_page kittest_clock_pin \
         kittest_composer_rich kittest_connectors_page kittest_custom_objects_page \
         kittest_diagnostics_page kittest_inbox_copilot kittest_incidents_page \
         kittest_issue_radar_page kittest_knowledge_page kittest_live_chats_page \
         kittest_notifications_page kittest_operations_page kittest_outreach_page \
         kittest_search_page kittest_support_graph_page kittest_sync_health_page; do
  run_target "$t" ""
done

echo "=== SUMMARY END ===" >> "$SUMMARY"
grep -aE '^===|exit=|test result|disk:' "$SUMMARY" | tail -60
