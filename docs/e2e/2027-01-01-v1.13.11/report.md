# SupportOS+ v1.13.11 — release-gate pass with the sync-cadence defect found and fixed (2027-01-01)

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

## Verdict

One more real defect found by reading the evidence honestly, fixed with a
regression test, and proven fixed at the HTTP boundary. The suite is now
strictly stronger than the one that produced the v1.13.9 report: it enforces
zero application errors, verifies the first-run experience, and verifies
that an idle account stops syncing.
