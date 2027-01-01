# SupportOS+ v1.13.12 — release-gate pass with a measured control-coverage ledger (2027-01-01)

## What this pass found

Continuing the honest audit begun in v1.13.10, the evidence pack itself
pointed at the next defect: nearly every screenshot showed the header pill
"Help Scout · syncing…" and Sync Health always offered "Cancel running
sync". The application was syncing perpetually.

**Root cause:** the background worker's adaptive auto-sync loop polls again
after 30 s while data is flowing and doubles the delay toward the configured
interval when quiet. Its "data is flowing" signal was the count of records
processed — but reference tables (mailboxes, tags, teams, users, folders,
fields, saved replies, workflows) are re-read in full on every incremental
pass, so that count was always positive. The back-off could never engage:
**the app re-fetched every reference table every 30 seconds for as long as it
ran**, a permanent load on the Help Scout API and a UI that never settled.

**Fix (v1.13.11):** the busy signal now counts only activity-driven
resources — conversations and customers, which the API filters by
modification time — so a quiet account settles to the configured interval
and new activity still triggers the fast cadence. A unit test
(`adaptive_busy_signal_ignores_reference_table_churn`) locks the distinction
in.

## How it is proven

- The mock Help Scout API in the end-to-end suite now honors the
  `modifiedSince` cursor the way the real API does: an unchanged account
  returns no conversations or customers on incremental passes. Without this
  the suite could not distinguish "busy because of activity" from "busy
  because of the defect".
- A new end-to-end assertion watches a 75-second idle window after the whole
  workflow and requires at most one incremental sync. Result:
  **1 sync in 75 s** (previously one every 30 s), and total API calls during
  the run fell from 773 to **609**.
- Zero error-level application events; both tests (full workflow + first run
  without credentials) pass; 173 + 4 distinct screenshots.

## The full shift (unchanged in scope)

All 23 pages, every tab, every reachable control and every creation form:
dashboard pills and themes, inbox views/search/filters/saved views (insert
and delete asserted in SQLite), the complete ticket workflow on #778 (Cc,
rich text, saved replies, AI draft, Ctrl+Enter reply, note mode, status,
priority, state, tags, assignee, snooze/unsnooze, rating — every write
asserted at the HTTP boundary and confirmed in the outbound-jobs table),
Copilot, customers 360, organizations create/detail/edit, knowledge tabs and
import, operations tiles and drill-downs (the "Sync problems" tile now
honestly reads 0), all 12 report tabs, issue radar, incident creation, live
chats, notifications, automation rule, segment and campaign creation, AI
Center tabs and provider form, connector and custom-object creation, search,
support graph, sync health actions, diagnostics, every settings tab including
the Help Scout relay/credentials/webhook flow, onboarding, shell, and the
Ctrl+K palette.

## The v1.13.7 webhook self-heal, proven again

`GET /v2/webhooks` → stale 9-event hook #700 (ours by URL);
`POST /v2/webhooks` → all 29 documented events (payloadVersion V3);
`DELETE /v2/webhooks/700` → pruned twin removed;
`webhook_health_last_outcome`: `verdict: reregistered`,
`created_hook_id: 701`, `removed_hook_ids: [700]`.

## Evidence

- `screenshots/` — 173 verified-distinct workflow screenshots (SHA-checked).
- `first-run/` — the fresh-install experience with no credentials.
- `tree-dumps/` — accessibility trees of the densest control surfaces.
- `mock-hits.json` — 609 recorded HTTP requests.
- `db-evidence.txt` — outbound jobs (all 8 confirmed), recent jobs, audit
  trail, mirror counts, application errors (none at error level).

## Control-coverage ledger (new in this pack)

The earlier packs claimed "every reachable control" without measuring it.
This pack adds a ledger: every interactive node the accessibility tree
exposes (buttons, inputs, comboboxes, checkboxes, radios, tabs, switches,
list items, menu items) is recorded per page, and every click or typed field
marks it touched. The workflow, the per-page sweeps (including dialog and
tab contexts), and the destructive walk together interacted with
**467 of 638 distinct controls**; the remaining 171 are listed by name in
`control-coverage.txt`, each with a reason (drop-down options covered by
their owning flow, edit/delete affordances on records verified elsewhere,
tiles with live count prefixes, transient editor states, and the AI rewrite
tools that need a reachable model). The gate fails on any control that is
neither interacted with nor classified — so a new or forgotten control fails
the build instead of hiding behind prose. The ledger also re-keyed global
chrome to one bucket and normalised live count suffixes, and fixed page
attribution when a page navigates through an in-page link.

Newly exercised this pass because the ledger demanded it: the AI Center kill
switch and both provider buttons with typed endpoints, all seventeen AI
feature checkboxes' owner tab, the Reports Builder (metric + grouped-by
pickers, filters, sort, Run report, Save), Incidents dialog fields, rule and
segment edit/delete affordances, Settings Business hours + LM Studio forms,
Clear log, Cancel running sync, Disconnect, Clear Stored Credentials, the
"Delete All Workspace Data" confirm ("Really Delete Everything"), drawer
close buttons, suggestion chips, Issue Radar state chips and the sync
status pill.

## Verdict

The suite now measures what it covers, fails on unmeasured controls, fails
on any application error, verifies the first-run experience, and verifies
that an idle account stops syncing. 638 distinct controls; 467 exercised
directly; 171 listed by name with the reason they were not; zero defects
unaccounted for.

## Product-binary verification (2027-01-01, rebuilt sandbox)

Everything above proves the source. A later pass proved the **product**:
the release artifacts themselves, downloaded from GitHub and
checksum-verified, were executed as users run them.

- The extracted x86_64 AppImage binary boots headlessly through its
  built-in smoke mode: 69 migrations, workers armed, automatic backup,
  24 pages rendered (4,379 shapes), exit 0. The v1.13.11 and v1.13.8
  binaries pass identically.
- The same binary ran in a real X11 window (Xvfb + wgpu on lavapipe)
  against a standalone local Help Scout mock. Credentials were seeded
  through the product's own envelope-encryption path. Its first sync
  fired 30 s after boot: 19/19 resources, 32 records, 0 errors, state
  LIVE; the adaptive cadence then backed off from 30 s to 60 s as the
  account went quiet. 98 real HTTP calls were recorded from the packaged
  binary, including the client-credentials token exchange.
- The real dashboard window (`product-binary/prod-shot1.png`) shows
  `v1.13.12`, "Help Scout : synced 43s ago", and metrics that exactly
  match the synced data (Active 3, Pending 1, Unassigned 1, Backlog 4).
- After the run: 5 conversations, 2 customers, 2 mailboxes in the real
  database, zero error-level application errors.
- Upgrade paths: databases created by the v1.13.11 and v1.13.8 release
  binaries both open in v1.13.12 with all 24 pages rendering and user
  data intact.
- The .deb layout (binary, desktop entry, hicolor icons, copyright) and
  every install claim in `USER_MANUAL` section 3/7 were verified against
  the artifacts.

Full details: `product-binary/product-binary-evidence.txt`. No product
defect was found in this pass — no re-release was needed; the
verification tooling (credential seeder, standalone mock, sandbox
bootstrap) is committed as test infrastructure.
