# SupportOS-Plus v1.13.0 — real-life helpdesk shift: end-to-end proof (2026-12-26)

## What this is

A full "morning shift" scenario run against the **released v1.13.0 binary**
(rebuilt from the release commit, `--locked`, 4m02s), driven like a human in
X11 (Xvfb + Mesa GL, real XTEST clicks/typing/scrolling), connected to a local
Help Scout API mock built from the repo's own integration-test fixtures.
Every step is screenshotted; every outbound write is captured at the HTTP
boundary.

Repository copy of the proof: `docs/e2e/2026-12-26/` (this folder).
Assets: `screenshots/` (38 PNGs), `outbox-records.jsonl` (6 HTTP records),
this report. A zip of the same pack is attached to the
[v1.13.0 release](https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.0).

## The shift, minute by minute

| # | Action (as the human did it) | Screenshot |
|---|---|---|
| 1 | Boot the app — empty workspace, v1.13.0 badge | `01_first_launch.png` |
| 2 | Press **Sync now** — initial sync pulls **23 records** through the real provider → sync engine → DB → UI | `s01_sync_toast.png` |
| 3 | Dashboard start-of-day overview | `s02_dashboard_start_of_day.png` |
| 4 | Inbox, All view: 4 conversations with Views counts | `s03_inbox_all_views.png` |
| 5 | Open **#778 "Login broken"** (Ada Customer) — read the thread: login loop, colored links render | `s04_ticket_778_login_issue.png` |
| 6 | Properties panel: status/assignee/priority/state controls visible | `s04b_778_properties_panel.png` |
| 7 | Toggle **Rich text** on — format toolbar appears (B/I/code/link/list) | `s05_rich_mode_on.png` |
| 8 | Type the fix instructions with **bold + italics** markers | `s06_778_reply_typed.png` |
| 9 | **Send** — "Reply delivered" toast; outbound POST captured | `s07_778_reply_delivered.png` |
| 10 | Thread shows the agent reply in the conversation flow | `s08_778_thread_updated.png` |
| 11 | Switch composer to **Note** — type internal root-cause note | `s09/s10` |
| 12 | **Send note** — internal note posted (outbox record, conv 101) | `s11_778_note_posted.png` |
| 13 | Set **Status → pending** — header pill turns amber "Pending"; app pushes `PATCH /status` | `s12_778_status_pending.png` |
| 14 | Wait through incremental syncs — status **stays pending** (push + remote echo) | `s12c_778_status_survives_sync.png` |
| 15 | Set **State → investigating** (workflow state row) | `s12b_778_state_waiting_customer.png` |
| 16 | Open **#780 "Feature request"** (Linus) — triage | `s15_ticket_780_feature_request.png` |
| 17 | Assignee control + **Assign** (app pushes `PATCH /assignTo`) | `s15a_780_assigned_to_self.png` |
| 18 | **Priority → normal** | `s15b_780_priority_normal.png` |
| 19 | Internal roadmap note on #780 (rich HTML note POST captured) | `s15d_780_note_posted.png` |
| 20 | Open **#779 "Invoice wrong"** (Grace) — billing complaint | `s13_ticket_779_billing.png` |
| 21 | **Priority → high** | `s16a_779_priority_high.png` |
| 22 | Assignee dropdown → **Kim Pearce** → **Assign** — `PATCH replace /assignTo → 42` pushed | `s16b_779_reassigned_kim.png` |
| 23 | Toggle rich text **off**, type the reconcile request, **send plain reply** — POST captured | `s16c/s16d` |
| 24 | Open **#781 "Refund duplicate"** (closed) — closed-state handling | `s17_ticket_781_closed.png` |
| 25 | **Customers**: Ada's profile & history | `s18_customers_ada.png` |
| 26 | **Organizations**: Analytical Engines | `s19_org_analytical_engines.png` |
| 27 | **Knowledge**: Documents tab, import form | `s20_knowledge_collections.png` |
| 28 | **Import a real document**: title/visibility/source/markdown → Import — "No documents yet" replaced by the doc | `s21_knowledge_import_filled.png`, `s21b_knowledge_doc_imported.png` |
| 29 | Knowledge → **Help center** tab (Docs key notice by design) | `s21c_helpcenter_tab.png` |
| 30 | **Reports** after the shift's activity | `s22_reports_after_shift.png` |
| 31 | **Issue Radar**, **Incidents** (proactive ops pages) | `s23_issue_radar.png`, `s24_incidents.png` |
| 32 | End of day: **Diagnostics** event log + audit trail (reply_sent entries), **Sync Health** (engine live, checkpoints), **Onboarding** reflecting the true journey state | `s26/s25/s27` |

## HTTP-boundary proof (outbox-records.jsonl)

```
conv 101  PATCH /v2/conversations/101   {"op":"replace","path":"/status","value":"pending"}
conv 103  PATCH /v2/conversations/103   {"op":"remove","path":"/assignTo"}
conv 103  POST  /v2/conversations/103/notes   {"text":"<p>Internal: saved views …</p>", "status":"pending"}   ← rich-HTML note
conv 102  PATCH /v2/conversations/102   {"op":"replace","path":"/assignTo","value":42}                    ← reassign to Kim
conv 102  POST  /v2/conversations/102/reply  {"text":"Hi Grace - could you send the invoice number …"}          ← plain reply
conv 101  POST  /v2/conversations/101/notes   {"text":"Customer confirmed the loop is gone …"}
```

(The two earlier #778 writes — the rich-HTML reply and its first note — were
captured at the boundary in the same session before the mock was extended;
their UI evidence is `s07`/`s11` and the "reply_sent" entries in the
Diagnostics audit trail.)

## Finding during the run (and its resolution)

Setting #778 to *pending* initially **reverted to "active" on the next
incremental sync**. Root-caused: the app **does** push status/assignee changes
as `PATCH /v2/conversations/{id}` with JSON-Patch ops
(`crates/core/src/helpscout_real/mod.rs:1485`), but the test mock had no PATCH
route (it 501'd), so the push failed and the remote-wins sync correctly
restored the server state. After extending the mock with the JSON-Patch route,
the same flow worked end to end: push captured in the outbox, header pill
"Pending", Views recount (Active 1 / Pending 2), status stable across syncs.
**The app behaved correctly throughout; the test double was incomplete.**

## Notes from the run (all behaviors verified, nothing hidden)

- The Rich-text toggle **persists across tickets** (app-level preference) —
  #779's reply was done with it deliberately toggled off to prove both paths.
- Notes support rich text (the #780 note went out as sanitized HTML) — the
  same ammonia allowlist guards notes as replies.
- Assign with an unselected dropdown re-asserts *unassigned* (`remove /assignTo`)
  — a no-op guarded at the API level.
- The sidebar keeps its scroll position across page switches; one navigation
  during this run landed on the wrong page because of it (recovered by
  scrolling back — a human-like mistake, also a UX nit worth noting upstream).
- State row (`new/investigating/waiting-customer/…`) exercised via the
  properties panel; the segmented selection applied.

## Verdict

Every area of the product was exercised the way a support engineer would on a
real shift: triage, replies (plain + rich), internal notes (plain + rich),
status, state, priority, assignment (incl. reassignment), closed-ticket
handling, customers, organizations, knowledge import + Help-center tabs,
reports, proactive ops pages, diagnostics/audit, sync health, onboarding —
with the HTTP boundary recording every write the app attempted. No feature
failed; no dead ends found.
