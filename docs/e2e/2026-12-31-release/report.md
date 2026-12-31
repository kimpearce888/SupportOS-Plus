# SupportOS+ v1.13.8 — release-gate full end-to-end pass: every page, every control, every form (2026-12-31)

## What this pass is

A complete start-to-finish operator shift against the real application boot
path, run as the release gate for v1.13.8: the app booted in **Real provider
mode** with its full stack (SQLite workspace, sync engine, background worker
farm, task bridge, vector index) pointed at a local mock Help Scout API that
mirrors a small but complete account (5 conversations, 2 customers, 2
mailboxes, tags, a team, docs collections). Every one of the 23 pages was
visited, every tab switched, every reachable button pressed, every creation
form filled and submitted — **174 verified-distinct screenshots** plus
HTTP-boundary and database evidence for every write the UI attempted.

Run environment: `cargo test --locked -p supportos-plus-app-shell --features
kittest-ui --test e2e_full_workflow` driving the real `ShellApp` headlessly
through egui_kittest (lavapipe software Vulkan, 1440×900). The harness boots
the same chain as `main.rs` (`open_db` → `build_boot_services` →
`WorkersHost::start` → `ShellApp`), so nothing is mocked inside the app
itself — only the Help Scout HTTPS boundary. The suite is now a **permanent
part of the repository** (it was a throwaway harness before this release) and
runs in CI on every push.

## The shift, in order

| # | Phase | What was exercised | Proof |
|---|---|---|---|
| 1 | First launch | boot in Real mode, client-credentials login against the API, live initial sync mirrored 5 conversations / 11 threads / 2 customers / 2 mailboxes / 6 tags / 2 organizations / 1 docs article | `001`, `002`, `db-evidence.txt` counts |
| 2 | Dashboard | **Sync now**, all range pills (7/30/90 days/1 year), channel pills (Email, Chat (Beacon), All channels), mailbox pills (Support, Billing, All), light↔dark theme toggles | `003`–`009` |
| 3 | Inbox — views | All (5) / Active (3) / Pending (1) / Closed (1) — each filters the list | `010`, `011` |
| 4 | Inbox — search | query "invoice" + Apply → filtered; Reset restores | `012`, `013` |
| 5 | Inbox — Filters panel | open, close (Hide Filters) | `014` |
| 6 | Saved views | typed "billing-open" into "save current as…" → **Save view** → `inbox_views` row asserted in SQLite → **×** delete → count asserted back to 0 | `015`–`017`, DB count assertions |
| 7 | Ticket #778 | opened from the list row | `018` |
| 8 | Composer — Cc | typed `billing@example.com` | `019` |
| 9 | Composer — Rich text | toggle on (markdown toolbar) and off | `020`, `021` |
| 10 | Composer — Saved Replies | picker opened, "Hello" template inserted | `022`, `023` |
| 11 | Composer — AI Draft | offline deterministic draft generated | `024` |
| 12 | Composer — **Ctrl+Enter send** | reply enqueued and **POSTed**: cc + statusAfter pending + text captured at the HTTP boundary | `025`, `mock-hits.json`, outbound job `confirmed` |
| 13 | Composer — **Note mode** | Reply/Note toggle (persists across frames — the v1.13.8 fix), note typed, **Ctrl+Enter** sent, note **POSTed** | `026`–`028`, `POST /v2/conversations/778/notes` |
| 14 | Properties | status active→pending→active (2 PATCHes), priority high, state waiting-customer, tag "auth" added (**PUT tags** login,urgent,auth), assignee ComboBox opened/closed, **Assign** pressed, snooze 2h → **Unsnooze** (PUT + DELETE snooze), rating Great + **Record** | `029`–`042`, all 8 outbound jobs `confirmed` |
| 15 | Copilot | panel/dock: Signals, Summary, Similar past issues | `043`–`045` |
| 16 | Customers | search "Grace", **Open** → customer 360 drawer, Escape closes | `046`–`049` |
| 17 | Organizations | inline create form (name + comma-separated domains) → **Create Organization** → toast + row (mirrored); **Open** detail; **Edit** form | `050`–`054`, audit `organization_created` |
| 18 | Knowledge | tabs (Sources / Freshness / Help center / Article drafts / Documents), import form filled (title, customer-safe visibility, source, markdown body) → **Import document** → audit `knowledge_imported`; **Sync Help Center now** | `055`–`065` |
| 19 | Operations | Tiles board, drill-downs (Needs first response, Sync problems), Workload + Library tabs | `066`–`070` |
| 20 | Reports | range pills, **all 12 tabs** (Overview, SLA, Why contacting, Top questions, Quality, Issue radar, Digest, Happiness, Help Scout, Builder, Insights, Metrics) | `071`–`084` |
| 21 | Issue Radar | **Detect gaps now**, **Cluster now**, **Reload clusters**; Alerts/Clusters/Gaps/Known issues tabs | `085`–`091` |
| 22 | Incidents | list filter "auth" + Apply, **New Incident** form filled → **Create Incident** → incident created and mirrored | `092`–`098` |
| 23 | Live chats | Open/Ended chats tabs, Open Settings link | `099`–`101` |
| 24 | Notifications | All/Mentions/Unread tabs, **Mark All Read** | `102`–`105` |
| 25 | Automation | **New Rule** dialog: name, trigger **Customer reply**, action **Add tag**, tag value → **Create Rule** → rule mirrored in `automation_rules` | `106`–`110` |
| 26 | Outreach | Segments tab → **New Segment** form (name, description, criteria JSON) → **Create Segment** → mirrored in `saved_segments`; Do-not-contact tab; Campaigns tab → **New Campaign** (name, subject, body, mailbox picker, segment picker) → **Create Campaign** | `111`–`123` |
| 27 | AI Center | all 6 tabs (Health, Analytics, Attributes, Copilot, Usage, Jobs), **Test Connection** (graceful failure against an unreachable LM Studio), LM Studio provider form filled → **Save provider record** | `124`–`133` |
| 28 | Connectors | **New Connector** (name, kind csv, file) → **Create** | `134`–`137` |
| 29 | Custom Objects | **New Type** form (name, description, two fields with keys/labels/types incl. **number**) → **Create Type** → type mirrored in `custom_object_types` | `138`–`142` |
| 30 | Search page | suggestion chip, typed query + Enter → results, Tickets scope, Clear | `143`–`147` |
| 31 | Support Graph | filter input, **Connect a Data Source** dialog, Escape closes | `148`–`150` |
| 32 | Sync Health | **Ping now**, **Run initial sync**, **Run incremental sync**, **Run reconcile** | `151`–`154` |
| 33 | Diagnostics | All/Errors/Warnings/Info chips, Refresh | `155`–`159` |
| 34 | Settings | every tab (Sync & AI, LM Studio, Vector index, Business hours, Backups & export); **Help Scout**: relay URL saved via **Save Relay URL** (asserted in `application_settings`), webhook secret + Docs API key via **Save Credentials**, **Check Now** → **v1.13.7 self-heal observed at the HTTP boundary**, **Run the Checks** (Connection Doctor) | `160`–`167` |
| 35 | Onboarding | **Run initial sync**, **Mark complete** | `168`–`170` |
| 36 | Shell | runtime info page (DB path, schema, sync engine state) | `171` |
| 37 | Global palette | **Ctrl+K** opens, query changes results, Escape closes | `172`–`174` |

## The v1.13.7 webhook self-heal, proven end to end (again)

The mock account's hook (#700, `https://relay.e2e.example/webhook`) was
registered with an old 9-event subset. The relay URL and webhook secret were
configured through the **Settings → Help Scout UI**, **Check Now** queued the
health job, and the boundary log shows exactly what the release promises:

```
GET  /v2/webhooks                    → listed hook #700 (9 events, ours by URL)
POST /v2/webhooks                    → re-registered with ALL 29 documented events
                                       (payloadVersion V3, url = the saved relay)
DELETE /v2/webhooks/700              → the pruned twin replaced
```

`webhook_health_last_outcome` records `verdict: reregistered`, the missing
event list, `created_hook_id: 701` and `removed_hook_ids: [700]`; the same
story is visible in the Settings page ("Last check: reregistered · … removed
stale twin(s) #700") and in the toast.

## HTTP-boundary + DB evidence (this pass)

- **697 recorded HTTP requests** — every UI write observed on the wire:
  `create_reply` (cc + statusAfter + text), `create_note`, 2× `update_status`
  PATCH, `update_tags` PUT, `assign`, `snooze` PUT + `unsnooze` DELETE,
  webhook re-register POST + stale-hook DELETE, plus the full read surface
  (conversations v3 list/detail/threads, customers + sub-resources, mailboxes,
  folders, fields, saved replies, tags, teams, workflows, organizations +
  properties, customer-properties, docs collections/categories/articles,
  users, statuses, oauth token).
- `db-evidence.txt`: **all 8 outbound jobs `confirmed`** (reply, note, 2×
  status, tags, assign, snooze, unsnooze) with their payloads; the recent
  background-job trail (search-index rebuilds, conversation/docs/knowledge
  embeddings, webhook health check); the audit trail
  (`reply_sent`, `note_sent`, `status_changed`, `tags_updated`,
  `knowledge_imported`, `organization_created`, …); mirror counts
  (5 conversations / 11 threads / 2 customers / 2 mailboxes / 6 tags /
  2 organizations / 1 docs article / 1 knowledge document / 1 incident /
  1 automation rule / 1 custom object type).
- `tree-dumps/` (8 files): accessibility trees of the pages with the densest
  control surfaces (inbox list, ticket, note mode, copilot panel, customers
  360, settings Help Scout, diagnostics, shell).
- The run itself asserts screenshot distinctness (all 174 unique, SHA-checked,
  each >20 KB), the saved-view insert/delete in SQLite, and every
  HTTP-boundary write before it continues.

## Findings

1. **The composer note-mode toggle fix (v1.13.8) is proven end to end**: the
   mode survives frames, "Send Note" is reachable, and the note POSTs. The
   previous pack (2026-12-30) found and fixed the defect; this pass confirms
   it against the fixed build with the note on the wire.
2. **Bundled symbol fallback font**: the app now ships DejaVu Sans as a
   last-resort fallback so the "⌘K" shortcut hint (and any other glyph
   outside the bundled fonts) renders instead of showing a tofu box; the
   palette screenshots show the real glyph. Existing glyph selection is
   unchanged (verified: all 26 kittest snapshot suites pass byte-identical).
3. **The webhook health check is honest about unreachable relays**: a
   loopback relay URL is rejected with a clear verdict ("Help Scout cannot
   deliver webhooks to a loopback or private address") instead of silently
   registering a dead hook — observed while preparing this pass.
4. **Custom-object validation is strict**: a field row with an empty key is
   rejected with "field key required" (observed while preparing this pass;
   the final flow fills both field rows).
5. **AI Center "Test Connection" fails gracefully** against an unreachable
   LM Studio (connection refused) with a clear message and no crash.

## Verdict

Every page, every tab, every reachable control and every creation form of the
v1.13.8 build was exercised in one continuous session with verified evidence
at the UI, HTTP and database layers. All 8 outbound writes confirmed, the
v1.13.7 webhook self-heal re-proven, 174 distinct screenshots recorded. No
dead ends, no silent failures, no unfinished flows surfaced.
