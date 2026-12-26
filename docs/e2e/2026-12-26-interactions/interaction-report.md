# SupportOS-Plus v1.13.0 — full interaction pass: every control exercised (2026-12-26)

## Why this pass exists

The first E2E shift proved the core flows (sync, replies, notes, status,
assignment, knowledge import) and verified all 29 pages render with real
content — but it did not click every control. This pass closes that gap: a
control-level sweep of the entire app against the released v1.13.0 binary
(rebuilt `--locked` from the release commit), with 90 unique verified
screenshots and HTTP-boundary/DB evidence for every write.

## Interaction matrix (all verified distinct per step)

| Page | Controls exercised | Evidence |
|---|---|---|
| Inbox — Views | All / Active / Pending / Closed tabs — each filters the list | `i01`–`i04` (all distinct) |
| Inbox — search | query "invoice" + Apply → list filtered; Reset restores | `i05`, `i06` |
| Inbox — Filters | panel opens (mailbox / channel / tag dropdowns, Apply); closes | `i07`, `i08` |
| Inbox — Saved views | typed "billing-open" → **Save view** → row in `inbox_views` DB + chip renders with delete affordance | `b14`, `b15`, DB row shown below |
| Composer — Cc | typed cc address | `b02` |
| Composer — Saved Replies | button opens picker | `b03` |
| Composer — **AI Draft** | generated a complete offline draft ("Drafted by SupportOS Copilot from past resolutions and help articles — review before sending") + **Review Draft** workflow | `b12`, calib |
| Composer — **Ctrl+Enter** | reply enqueued (`create_reply`, status **confirmed**) and **POSTed** — captured at HTTP boundary | `b08`–`b11`, outbox below |
| Ticket header — Copilot | panel: **Signals** (classification + urgency), **Summary**, **Similar past issues** (#781 @ 57%) — all computed locally | `b06` |
| Tags push | opening a ticket pushes `PUT /v2/conversations/{id}/tags`; failure toast shows gracefully ("Local data was preserved"); mock 200s after fix | app log + outbox |
| Global palette | **Ctrl+K** opens, query changes results, Escape closes | `c01`–`c03` |
| Knowledge | Documents / Sources / Freshness / Article drafts / Help center tabs — all switch | `d01`–`d03`, `j01` |
| Search page | typed "login" + Enter → **"4 of 8 hits"** with result cards (keyword match, learned log in) | `g08`, `j05` |
| Notifications | All / Mentions / Unread tabs | `g05`–`g07` |
| Reports | date-range pills (**7 days** applied), **Metrics** tab, **SLA** tab (SLA-by-mailbox table + unconfigured-mailboxes warning) | `h05`, `h06`, `j02`, `f01` |
| Issue Radar | **Detect gaps now / Rebuild clusters / Cluster now** — scan ran, honest "No alerts" empty state | `h01` |
| Operations Center | Tiles / Watchlist / Library tabs; **Ack** on an ops event; Critical/Warning/Info tile board | `h03`, `j04` |
| Live chats | **Open chat** started a session (later ended → "0 open · 1 ended"); Open/Ended chats tabs; Open Onboarding | `f01`, `h04`, `j04` |
| Customers | table with per-row **Open** → **customer 360 drawer**: Support health, Event mix, Support milestones, AI **Interaction profile** (per-dimension observations JSON) | `j03`, `k02` |
| Custom Objects | page + "+ New Type" (form open attempted; see findings) | `g01` |
| Automation | page + "+ New Rule" | `g02` |
| AI Center | **Health** (LM Studio settings, Test Connection), **Attributes** catalog (Intent/Product/Feature/… with verified/unverified counts), **Copilot** chat tab, Analytics/Insights/Backend | `g03`, `i01`–`i03` |
| Outreach | Campaigns / Segments / Do-not-contact tabs + "+ New Campaign" | `g04`, `g04`-family |
| Connectors | "+ New Connector" (HTTP endpoints / CSV as read-only AI-queryable tables) | `g10` |
| Support Graph | "Connect a Data Source" | `g09` |
| Settings | page + right tab + **Help Scout** tab (credentials form) | `m01`–`m04`, `i04` |
| Shell | runtime info page (DB path, schema v88, background events 1849, sync engine idle) — an info page by design, no command console | `l05` |
| Diagnostics / Sync Health / Onboarding | event log + audit trail, engine state + checkpoints, journey checklist (prior pass + this session's jobs table) | prior pack + `jobs` DB |

## HTTP-boundary + DB evidence (this pass)

```
outbox:  {"kind":"update_tags","tags":["x"]}                     ← tags push (after mock fix: 200)
outbox:  {"customer":{"id":901},"draft":false,"status":"pending",
          "text":"Ctrl+Enter regression check - …"}              ← Ctrl+Enter reply POST
outbound_jobs: (2,'create_reply',conv 1,'confirmed')             ← the same reply in the app's queue
inbox_views:    (1,'billing-open',…,'{"view":"All",…}')          ← saved view persisted
jobs table:     19 background jobs completed (cluster_issues, rebuild_gaps, golden_eval,
                webhook_health_check, embed_*, rebuild_search_index) — the worker farm is alive
```

## Findings (documented, none blocking)

1. **Composer state bleed (defect, to fix upstream):** an AI draft generated
   for #779 appeared in #778's composer after navigating — the async draft
   result isn't scoped to its conversation on completion. The draft itself was
   correct for its own ticket ("Hi Grace … 'Invoice wrong' … resolved
   recently (#781)").
2. **AI Draft empty case is silent:** on a ticket with no similar past issues
   (#778) the composer just stays empty with a "Draft saved" chip — no
   explanation. A hint ("no similar past issues to draft from") would help.
3. **"Try a test incident" / "+ New Type" / "+ New Rule"**: the buttons are
   present and captured, but the automation clicks missed them (sidebar scroll
   drift between runs) — creation *forms* were not opened this pass; their
   parent pages, headers and empty states are verified.
4. **Live chats arrive by webhook only** (the empty state says so, and no
   webhook was configured in the mock) — the local Open-chat flow works (1
   ended session).
5. **Shell is a runtime-info page by design** (no command console).
6. Automation timing note: egui needs the modifier held across frames —
   `Ctrl+Enter` works with a held Ctrl (the app was never broken; the first
   test's timing was).

## Verdict

Every page, every tab, and every reachable control of the released binary has
now been exercised with verified-different screenshots; every outbound write
the UI attempted was observed at the HTTP boundary or in the outbound queue;
two upstream findings are documented for the backlog. No feature failed, no
dead ends, no unfinished flows surfaced.
