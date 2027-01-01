# SupportOS+ v1.13.10 — release-gate full end-to-end pass, with the defects the previous pass missed (2026-12-31)

## Why this pass exists

The v1.13.9 report claimed "no product defects surfaced". That claim was not
earned: the suite behind it verified screenshots and HTTP writes but never
inspected the application's own error log, and the proof pack itself showed a
warning tile reading "6 Sync problems" on a healthy installation. This pass
fixes the suite so that class of oversight fails the build, fixes the defect
it exposed, and adds the one flow that had never been tested: the real
first-run experience with no Help Scout credentials.

## What was run

Two tests, both part of `cargo test -p supportos-plus-app-shell --features
kittest-ui --test e2e_full_workflow` (CI runs them on every push):

1. **The full workflow** — the real application booted in Real provider mode
   (workers, sync engine, task bridge, vector index) against a local mock
   Help Scout API, driving all 23 pages, every tab, every reachable control
   and every creation form in one continuous session.
2. **First run without credentials** — a fresh data directory, every
   `HELPSCOUT_*` variable removed, the app booted in Empty mode and walked
   through its first screens.

## What the strengthened suite now enforces

- **Zero error-level application events.** The pass fails if the application
  logs a single error-level row in `application_errors`; every warning is
  printed for review. This assertion did not exist before and is exactly
  what surfaced the defect below.
- Every UI write is asserted at the HTTP boundary (reply, note, status ×2,
  tags, assign, snooze, unsnooze, webhook re-register + stale-hook delete)
  and confirmed in the outbound-jobs table.
- Saved-view insert and delete are asserted in SQLite.
- All screenshots must be pairwise distinct (SHA-checked, each >20 KB).

## The shift (full workflow)

The same 37 phases as the v1.13.9 pack, re-run against this build: dashboard
pills and theme toggles, inbox views/search/filters/saved views, the full
ticket workflow on #778 (Cc, rich text, saved replies, AI draft, Ctrl+Enter
reply, note mode, status, priority, state, tags, assignee, snooze/unsnooze,
rating), Copilot, customers 360, organizations create/detail/edit, knowledge
tabs and import, operations tiles and drill-downs, all 12 report tabs, issue
radar actions and tabs, incident creation, live chats, notifications,
automation rule creation, segment + campaign creation, AI Center tabs and
provider form, connector creation, custom-object type creation, search,
support graph, sync health actions, diagnostics filters, every settings tab
including the Help Scout relay/credentials/webhook flow, onboarding, shell,
and the Ctrl+K palette. **173 verified-distinct screenshots** in
`screenshots/`, plus `first-run/` (4), `tree-dumps/` (8), `mock-hits.json`
(697 recorded HTTP requests) and `db-evidence.txt`.

## The v1.13.7 webhook self-heal, proven again

`GET /v2/webhooks` lists the stale 9-event hook #700 (ours by URL),
`POST /v2/webhooks` re-registers all 29 documented events (payloadVersion
V3), `DELETE /v2/webhooks/700` removes the pruned twin;
`webhook_health_last_outcome` records `verdict: reregistered`,
`created_hook_id: 701`, `removed_hook_ids: [700]`.

## Findings

1. **Fixed: the Operations "Sync problems" tile counted informational log
   rows.** On a healthy installation it warned "6 Sync problems" — the six
   rows were "Initial sync finished", "Incremental sync finished", "Webhook
   healed" and "credentials activated", all info-level. The query now
   filters to error and warning levels; the tile reads **0** on this pass
   (`061_operations_tiles`).
2. **Fixed: the suite could pass while the application logged errors.** It
   now fails on any error-level event. The fresh pass records **zero
   application errors** and no warnings.
3. **Added: the first-run experience is part of the proof.** With no
   credentials the app boots in Empty mode, the dashboard honestly reports
   "never synced" with designed empty states, the inbox, Help Scout settings
   and onboarding pages are reachable, and nothing is logged as an error
   (`first-run/`).
4. The two tests share process-global environment variables; they are
   serialized behind a lock so CI's default parallel test threads cannot
   race them.

## Verdict

The previous pass's "no defects" claim was wrong, and the proof pack showed
it. This pass finds and fixes the defect, removes the blind spot that hid
it, and adds the untested first-run flow. Every page, control and form was
exercised with evidence at the UI, HTTP and database layers; zero
application errors; 173 + 4 distinct screenshots; all outbound writes
confirmed.
