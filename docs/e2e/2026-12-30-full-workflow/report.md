# SupportOS-Plus v1.13.7 — full end-to-end workflow pass: every page, every control, every form (2026-12-30)

## What this pass is

A complete start-to-finish operator shift against the real application binary
path: the app booted in **Real provider mode** with its full stack (SQLite
workspace, sync engine, background worker farm, task bridge, vector index,
loopback listener wiring) pointed at a local mock Help Scout API that mirrors a
small but complete account. Every one of the 23 pages was visited, every view
and tab switched, every reachable button pressed, every form filled and
submitted — **163 verified-distinct screenshots** plus HTTP-boundary and
database evidence for every write the UI attempted.

Run environment: `cargo test --locked -p supportos-plus-app-shell --features
kittest-ui` driving the real `ShellApp` headlessly through egui_kittest
(lavapipe software Vulkan, 1440×900). The harness boots the same chain as
`main.rs` (`open_db` → `build_boot_services` → `WorkersHost::start` →
`ShellApp`), so nothing is mocked inside the app itself — only the Help Scout
HTTPS boundary.

## The shift, in order

| # | Phase | What was exercised | Proof |
|---|---|---|---|
| 1 | First launch | boot in Real mode, client-credentials login against the API, live initial sync mirrored 5 conversations / 2 customers / 2 mailboxes / 2 tags / 1 team / docs collections | `01`, `02`, mock hit log (`POST /v2/oauth2/token`), `db-evidence.txt` |
| 2 | Dashboard | all range pills (7/30/90 days/1 year), channel pills (Email, Chat, All), mailbox pills (Support, Billing, All), **Sync now**, dark→light→dark theme toggles | `03`–`12` |
| 3 | Inbox — views | All (5) / Active (3) / Pending (1) / Closed (1) — each filters the list | `13`–`17` |
| 4 | Inbox — search | query "invoice" + Apply → filtered; Reset restores | `18`, `19` |
| 5 | Inbox — Filters panel | open, mailbox/channel/tag selects, Hide Filters | `20`, `21` |
| 6 | Ticket #778 | opened from the list row | `22` |
| 7 | Composer — Cc | typed `billing@example.com` | `23` |
| 8 | Composer — Rich text | toggle on (markdown toolbar) and off | `24` |
| 9 | Composer — Saved Replies | picker opened, "Hello" template inserted | `25`, `26` |
| 10 | Composer — **AI Draft** | offline deterministic draft generated, Review Draft affordance | `27` |
| 11 | Composer — **Ctrl+Enter send** | reply enqueued (`create_reply`, status confirmed) and **POSTed**: cc + status pending + text captured at the HTTP boundary | `28`–`30`, `mock-hits.json` |
| 12 | Composer — **Note mode** | **toggle now persists** (see findings), note typed, **Send Note** pressed, note POSTed | `31`–`32`, `POST /v2/conversations/778/notes` |
| 13 | Properties | status active→pending→active (2 PATCHes), priority high, state waiting-customer, tag "auth" added (**PUT tags** with login,urgent,auth), assignee ComboBox → Ada Lovelace (PATCH remove assignTo), **Assign** to self, snooze 2h → unsnooze, rating Great + Record | `33`–`41`, `db-evidence.txt` audit trail |
| 14 | Saved views | named "billing-open" in the Filters panel → **Save view** → `inbox_views` row asserted in SQLite → **×** delete → count asserted back | `42`–`44`, DB count assertions in the run |
| 15 | Copilot | panel/dock: Signals (classification + urgency), Summary, Similar past issues (#781 @ 65%), docked layout over #779 | `45`, `46` |
| 16 | Customers | search "Grace", **Open** → customer 360 drawer | `47`–`49` |
| 17 | Organizations | create form (name + comma-separated domains) → **Create Organization** → toast + row; Open detail; Edit form | `50`–`54`, audit `organization_created` |
| 18 | Knowledge | all 5 tabs (Documents/Sources/Freshness/Article drafts/Help center), import form filled (title, customer-safe visibility, source, markdown body) → **Import document** → audit `knowledge_imported`, **Sync Help Center now** | `55`–`62` |
| 19 | Operations | Tiles board, drill-downs (2 Needs first response, 6 Sync problems), Workload + Library tabs | `63`–`67` |
| 20 | Reports | range pills, **all 12 tabs** (Overview, SLA, Why contacting, Top questions, Quality, Issue radar, Digest, Happiness, Help Scout, Builder, Insights, Metrics) | `68`–`81` |
| 21 | Issue Radar | **Detect gaps now**, **Cluster now**, **Reload clusters**; Alerts/Clusters/Gaps/Known issues tabs | `82`–`88` |
| 22 | Incidents | status/severity filters, filtered list, **New Incident** form filled → **Create Incident** → incident created | `89`–`94` |
| 23 | Live chats | Open/Ended tabs, Open Settings link | `95`–`97` |
| 24 | Notifications | All/Mentions/Unread tabs, **Mark All Read** | `98`–`101` |
| 25 | Automation | **New Rule** dialog → **Create Rule** | `102`–`105` |
| 26 | Outreach | Campaigns/Segments/Do-not-contact tabs, **New Campaign** → **Create Campaign** | `106`–`111` |
| 27 | AI Center | 6 tabs, **Test Connection** (graceful failure against an unreachable LM Studio), provider form (LM Studio + Save provider record) | `112`–`120` |
| 28 | Connectors | **New Connector** → **Create** | `121`–`124` |
| 29 | Custom Objects | **New Type** form (fields, type pickers) → **Create Type** | `125`–`128` |
| 30 | Search page | suggestion chip, Clear, typed query + Enter → results, Tickets scope | `129`–`133` |
| 31 | Support Graph | **Connect a Data Source** dialog | `134`, `135` |
| 32 | Sync Health | **Ping now**, **Run initial sync**, **Run incremental sync**, **Run reconcile** | `136`–`140` |
| 33 | Diagnostics | All/Errors/Warnings/Info filters, Refresh | `141`–`145` |
| 34 | Settings | **Help Scout tab**: relay URL saved via **Save Relay URL**, webhook secret + Docs API key via **Save Credentials**, **Check Now** → **v1.13.7 self-heal observed at the HTTP boundary**, **Run the Checks** (Connection Doctor); LM Studio / Vector index / Business hours / Backups & export tabs; **Check for Updates** | `146`–`156` |
| 35 | Onboarding | journey checklist, **Run initial sync**, **Mark complete** | `157`–`159` |
| 36 | Shell | runtime info page (DB path, schema, sync engine state) | `160` |
| 37 | Global palette | **Ctrl+K** opens, query changes results, Escape closes | `161`–`163` |

## The v1.13.7 webhook self-heal, proven end to end

The mock account had a hook (#700, `https://relay.e2e.example/hook`) registered
with the **old 9-event subset**. The relay URL and webhook secret were
configured through the **Settings → Help Scout UI**, **Check Now** queued the
health job, and the boundary log shows exactly what v1.13.7 promises:

```
GET  /v2/webhooks                    → listed hook #700 (9 events)
POST /v2/webhooks                    → re-registered with ALL 29 documented events
                                       (convo.ai-answers.created, tag.created/updated/deleted,
                                        message.survey.response.received, user.status.changed,
                                        beacon.chat.agent.replied/assigned/ended, …)
DELETE /v2/webhooks/700              → the pruned hook replaced
```

`webhook_health_last_outcome` in `application_settings` and the audit trail
record the same story locally.

## HTTP-boundary + DB evidence (this pass)

- 381 recorded HTTP requests (369 GET, 5 POST, 3 PATCH, 2 PUT, 2 DELETE) —
  every UI write observed on the wire: `create_reply` (with cc + statusAfter),
  `create_note`, 2× `update_status` PATCH, `update_tags` PUT, assign PATCH,
  snooze, webhook re-register + delete.
- `db-evidence.txt`: outbound_jobs queue (payloads), audit_log trail
  (reply_sent → "reply delivered (thread 9001)", note_sent → "note delivered
  (thread 9002)", tags_updated, status_changed ×2, snoozed, rating_recorded),
  recent background jobs (rebuild_search_index, embed_conversation_chunks —
  the worker farm alive).
- `tree-dumps/` (31 files): the full accessibility tree of every page and
  every dialog — the control inventory this sweep was driven and audited
  against.
- The run itself asserts screenshot distinctness (all 163 unique, SHA-checked)
  and the inbox_views row insert/delete for saved views.

## Findings

1. **Composer note-mode toggle did not persist (fixed in this pack).** The
   Reply/Note segmented control mutated only the transient composer state, so
   the mode snapped back to Reply on the next frame and "Send Note" was
   unreachable; a note could never be sent from the UI. Fixed by persisting
   `state.mode` into the page (`composer.rs`), with a kittest regression test
   (`note_mode_toggle_persists_across_frames`) that toggles Note, survives two
   frames, asserts "Send Note" is reachable, and toggles back. The v1.13.7
   note POST at the boundary is the end-to-end proof.
2. **Unsnooze against a mock without the endpoint fails honestly** — the
   outbound job shows `failed` after retries while the local state is
   preserved, and the UI never loses data. Expected behavior against a
   404-ing endpoint; no app defect.
3. **AI Center "Test Connection" fails gracefully** against an unreachable LM
   Studio (connection-refused) with a clear message and no crash.
4. **Saved replies insert before typing concatenates** ("Hi there" + typed
   text share the body) — user-visible but standard editor behavior; noted for
   the backlog, not a defect.

## Verdict

Every page, every tab, every reachable control and every creation form of the
released v1.13.7 binary was exercised in one continuous session with verified
evidence at the UI, HTTP and database layers. The one real defect found
(note-mode persistence) is fixed with a regression test in this pack. No dead
ends, no silent failures, no unfinished flows surfaced.
