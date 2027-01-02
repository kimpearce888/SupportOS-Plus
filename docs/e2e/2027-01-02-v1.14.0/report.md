# SupportOS+ v1.14.0 — from click coverage to behavior proof (2027-01-02)

## What this pass found

The v1.13.12 report ended with a green board: every gate clean, 638 controls
swept, zero application errors. The product still did not feel professional,
and this pass started from the question of why. The answer had two layers.

**The measurement was wrong.** The end-to-end suite proved that controls
exist and can be clicked. It never proved what those clicks produce. A green
run meant "638 controls were reachable", not "the program works". Reading the
v1.13.12 screenshots as a user, with that lens, showed real defects the suite
had stepped over:

1. **Opening a ticket showed no messages.** The reader stacked an eight-row
   "Conversation" card above the thread; on a 1440×900 window the customer's
   messages started below the visible area. An agent opened #778 and saw
   status chips and a composer — no conversation.
2. **The customer 360 view dumped raw JSON.** The "Interaction profile" card
   printed nested objects with `Value::to_string()` into a 194-pixel column.
3. **A fresh install landed on a dead dashboard.** Twelve zero tiles, an
   empty chart, and no pointer to either way forward; the sample-workspace
   call to action existed only on Onboarding and the empty inbox.
4. **The changelog described a product that did not exist.** The 1.14.0
   entry promised a "demo workspace" and a header pill reading "demo
   workspace · local only"; the code says "sample data" and the pill reads
   "sample data · local only".
5. **Settings switches floated a thousand pixels from their labels**, and an
   empty date range showed a wall of zeros next to non-zero backlog counters
   with no explanation.

**The process reward was wrong.** Each previous pass ended by re-running the
same coverage sweep, which cannot fail for any of the five defects above.
Green became a ritual, not evidence.

## What changed

- The reader now leads with a compact triage strip (status, assignee,
  priority), renders the message thread immediately after it, and moves
  workflow state, tags, recipients, custom fields, snooze and rating into a
  "Conversation details" card below the thread.
- The customer 360 drawer is a single readable column. Profile dimensions
  render as labeled badges, scalars as key-value rows, nested structures as
  a short humanized summary, and the full profile sits behind an explicit
  "Raw profile (JSON)" disclosure.
- The empty dashboard renders a welcome card with the two real actions —
  **Explore with sample data** (loads after one confirm, in place) and
  **Connect Help Scout** (opens the onboarding checklist) — and switches to
  the metric grid as soon as the mirror holds data. The inbox's own call to
  action now loads in place instead of detouring through Onboarding.
- Settings toggle rows are capped at 560 px so each switch stays with its
  label.
- The dashboard and the reports overview state how many conversations exist
  outside an empty selected range, instead of looking dead.
- The changelog entry was rewritten to describe the shipped behavior.

## How it is proven — assertions on outcomes, not clicks

The end-to-end suite now fails if the product regresses in the ways that
mattered to a user, using tree-order and on-screen-rectangle helpers:

- `open_ticket_778` requires the customer's message text to be present in
  the rendered tree, to appear **before** the "Conversation details" card,
  and to be **on screen without scrolling**. The pre-fix layout fails all
  three; the new layout passes (screenshot `018_ticket_778_open`).
- The customers phase requires the 360 view to contain **no raw JSON**
  (`{"` or `"dimension"` in any rendered text), requires the "Interaction
  profile" card, then opens "Raw profile (JSON)" and requires the JSON to
  appear only then (`049_customer_360_drawer`,
  `050_customer_360_raw_profile_open`).
- The first-run suite drives the guided path on a fresh data directory:
  welcome card asserted, "Explore with sample data" clicked, confirm dialog
  confirmed, **16 conversations verified in SQLite**, welcome card gone and
  the KPI grid asserted afterwards (`first-run/005` through `007`).
- The sweep exercises the dashboard's "Connect Help Scout" call to action
  when the empty-mirror card is on screen and asserts it opens the
  onboarding checklist.

## The board

- Full workflow sweep: **632 controls seen, 458 interacted with, 174 listed
  with a reason, 0 unexplained** (`control-coverage.txt`).
- 195 workflow screenshots plus 7 first-run screenshots, every one taken
  after the assertions above passed.
- 609 requests at the mock Help Scout HTTP boundary (`mock-hits.json`),
  every write asserted both at the boundary and in the outbound-jobs table
  (`db-evidence.txt`).
- Zero error-level application events across both runs.
- 42 snapshot tests across the inbox, customers and onboarding suites were
  re-approved for the deliberate layout changes; every other suite passes
  unchanged (307 unit tests, all per-page kittest suites).
- Gates: no-simulation, unwrap policy, complexity budgets, icon set,
  zero-comment policy, `cargo fmt --check`, and workspace clippy with
  warnings denied — all clean.
