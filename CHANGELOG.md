## [1.14.0] — 2027-01-02

### Added

- **The sample workspace — the app now functions on first launch without a
  Help Scout account.** Until 1.13.12 a fresh install was a dead shell: the
  inbox read "Help Scout is not connected — nothing can sync", the dashboard
  showed all zeros, and every other page was an empty state, because the
  mirror only fills through a real Help Scout connection. Onboarding, the
  empty inbox and — new in this release — the empty dashboard now offer
  **"Explore with sample data"**: one confirmed click writes a
  clearly-labeled sample workspace into the local mirror — 16 conversations
  with full threads across three mailboxes (a mix of active, pending, closed
  and spam, plus a snoozed ticket, with priorities, workflow states and
  tags), 10 customers in 4 organizations, satisfaction ratings, 2 beacon
  chats, saved replies, 6 knowledge documents and notifications. Every page
  computes over it exactly as it would over real history: dashboard cards
  and the per-day chart plot, SLA and the report tabs fill, Issue Radar
  clusters, search returns threads, the reader shows a full ticket with
  actions that work. Removal is one confirmed click from Onboarding or
  Settings → Backups & export and deletes the sample band exactly —
  including any replies or notes queued against sample tickets — so nothing
  ever posts a sample conversation to a real Help Scout account. Locked in
  by unit tests (load/remove/reload, no future timestamps, queued-reply
  cleanup) and kittest suites that drive the lifecycle through the UI.
- **The empty dashboard guides the first run.** A fresh install lands on
  the dashboard, which until now showed twelve zero tiles and an empty
  chart with no pointer to either way forward. It now renders a welcome
  card with the two real actions — **Explore with sample data** (confirmed
  in place) and **Connect Help Scout** (opens the onboarding checklist) —
  and switches to the metric grid as soon as the mirror holds data. The
  end-to-end suite drives this exact path: fresh data directory, welcome
  card asserted, sample workspace loaded through the confirm dialog, 16
  conversations verified in the database, metric grid asserted afterwards.
- **Behavior assertions in the end-to-end suite.** The workflow suite now
  asserts outcomes, not only that controls could be clicked: opening ticket
  #778 must render the customer's message on the first screen and before
  the details card; the customer 360 view must not expose raw JSON; the raw
  profile must open on request; the guided sample flow must land in a
  populated dashboard. Tree-order and on-screen-rect helpers back these
  checks, so a regression that pushes the thread below the fold or leaks a
  serialized blob fails the build.

### Fixed

- **Opening a conversation now shows the messages, not the paperwork.**
  The reader stacked an eight-row "Conversation" card (status, assignee,
  priority, workflow state, tags, recipients, custom fields, snooze, rating)
  above the thread, so on a 1440×900 window the customer's messages started
  below the visible area — an agent opened a ticket and saw no messages at
  all. The three controls an agent reaches for on every ticket (status,
  assignee, priority) stay in a compact strip at the top; the thread renders
  immediately after it; everything else moved into a "Conversation details"
  card below the thread.
- **The customer 360 view no longer dumps raw JSON.** The "Interaction
  profile" card printed nested profile objects with `Value::to_string`,
  producing a column of unformatted `{"baseline":{"conversation_count":3,…}}`
  text in a 200-pixel column. Profile dimensions now render as labeled
  badges, scalar fields as readable key-value rows, nested structures as a
  short summary, and the full profile sits behind an explicit "Raw profile
  (JSON)" disclosure for debugging. The drawer also moved from two cramped
  194-pixel columns to a single readable column.
- **Settings switches sit next to their labels.** Toggle rows spanned the
  full card width, leaving each switch roughly a thousand pixels from the
  label it belonged to; rows are now capped at 560 pixels so the control
  stays with its text.
- **An empty date range says so instead of looking dead.** When the
  selected range contains no conversations but the mirror holds data
  outside it, the dashboard and the reports overview now state how many
  conversations exist and suggest widening the range, instead of showing a
  wall of zeros next to non-zero backlog counters.
- **Settings → Help Scout no longer shows a red error banner on a fresh
  install.** The loopback listener state was rendered as an error even when
  nothing depended on it yet (no credentials saved), which read as a broken
  program on first launch. Without credentials it is now a calm hint that
  the listener starts serving webhook ingress and the OAuth callback as
  soon as credentials are saved; the red banner remains for configured
  accounts where it is actionable.
- **The ticket workflow-state chips wrap instead of clipping.** In a narrow
  reader panel the six states ("waiting-engineering", "ready-verify", …)
  were truncated mid-label on a single line; the row now wraps.
- **The inbox search placeholder no longer clips** to "search conver…" in
  the narrow list rail; the field is honest about being a search box at any
  width.
- **Error toasts for non-delete confirmations name the right verb.** The
  confirmation handler phrased every failure as "Could not delete the …"
  (even for disabling AI or loading the demo workspace); it now phrases
  load/remove/cancel correctly.
- **The sandbox bootstrap installs the software Vulkan driver into a
  persistent, git-ignored `.toolchain/` directory instead of `/tmp`.**
  `/tmp` was wiped mid-session once, which silently broke every kittest
  suite with an opaque "No adapter found" until re-extraction; the pinned
  trixie lavapipe now survives recycles next to the repo.

## [1.13.12] — 2027-01-01

### Added

- **A measured control-coverage ledger in the end-to-end suite.** The suite
  recorded every interactive control the accessibility tree exposes (638
  across the 23 pages), marked each one the workflow interacts with, swept
  every page for the remainder (dialogs and tab states included), and now
  fails the build when a control is neither exercised nor explicitly
  classified with a reason. Running it drove 467 of 638 controls directly;
  the other 171 are named in `control-coverage.txt` with the reason.
  Building the ledger surfaced and closed real gaps: the AI Center kill
  switch and provider endpoint buttons, the Reports Builder (metric,
  grouping, filters, sort, run, save), the Incidents dialog fields, rule,
  segment and connector edit/delete affordances, Settings Business hours and
  LM Studio forms, Clear log, Cancel running sync, Disconnect, Clear Stored
  Credentials, the "Really Delete Everything" confirmation, drawer close
  buttons and suggestion chips.

## [1.13.11] — 2026-01-01

### Fixed

- **The adaptive auto-sync no longer polls every 30 seconds forever.** The
  worker's "busy" cadence (poll again in 30 s while data is flowing, back off
  toward the configured interval when quiet) was keyed on a record count that
  included the reference tables — mailboxes, tags, teams, users, folders,
  fields — which are re-read in full on every incremental pass. That count was
  therefore always positive, the back-off never engaged, and the application
  re-fetched every reference table every 30 seconds for as long as it ran:
  a permanent background load on the Help Scout API and a UI that rarely left
  the "Syncing…" state. The busy signal now counts only activity-driven
  resources (conversations and customers, which the API filters by
  modification time), so a quiet account settles to the configured interval
  and new activity still triggers the fast cadence. A unit test locks the
  distinction in.

## [1.13.10] — 2026-12-31

### Fixed

- **Operations "Sync problems" no longer counts healthy activity as
  problems.** The tile counted every row of the application event log,
  including informational entries such as "Initial sync finished" and
  "Webhook healed", so a perfectly healthy installation showed a warning
  tile reading "6 Sync problems" (and the same inflated number behind the
  drill-down). It now counts only error- and warning-level entries, which
  is what the tile's own description promises.

### Security

- **`zbus` 5.19.2 → 5.19.3** (RUSTSEC-2026-0752): the affected versions can
  deadlock a D-Bus service that registers or unregisters objects while
  answering a call. The dependency sits on the Linux accessibility path
  (accesskit); the fixed version no longer locks the object tree while
  waiting for an interface.

### Added

- **The end-to-end suite now enforces what it used to merely claim.** The
  workflow test previously verified screenshots and HTTP writes but never
  checked the application's own error log; it now fails if a single
  error-level event is logged during the pass and prints every warning for
  review. That assertion is what surfaced the tile defect above.
- **The real first-run experience is now tested.** A fresh installation
  with no Help Scout credentials boots in Empty mode and is walked through
  its first screens: the dashboard honestly reports "never synced" with
  designed empty states, the inbox, the Help Scout settings tab and the
  onboarding page are all reachable, and no errors are logged. The proof
  pack gains a `first-run/` folder alongside the existing screenshots.

## [1.13.9] — 2026-12-31

### Changed

- **Release-gate verification release.** The complete end-to-end workflow
  suite was run fresh against this exact build: all 23 pages, every tab,
  every reachable control and every creation form exercised in one
  continuous session, with every write asserted at the Help Scout boundary
  and in SQLite. The proof pack under `docs/e2e/2026-12-31-v1.13.9/` holds
  173 verified-distinct screenshots, 697 recorded HTTP requests, the
  accessibility tree dumps and the database evidence (all 8 outbound jobs
  confirmed; the v1.13.7 webhook self-heal re-proven: a stale 9-event hook
  re-registered with all 29 documented events and the old twin deleted).
  No product defects surfaced; the build ships unchanged apart from this
  verification.

## [1.13.8] — 2026-12-31

### Fixed

- **The composer Reply/Note toggle keeps its state.** Switching the composer
  to Note used to snap back to Reply on the next frame, so "Send Note" was
  unreachable and a note could never be sent from the UI. The mode is now
  persisted with the rest of the composer state; a kittest regression test
  toggles Note, survives frames, asserts the control is reachable and toggles
  back. Proven end to end: the note POSTs at the Help Scout boundary.

- **The ⌘K shortcut hint renders on every system.** The sidebar search button
  draws "Search ⌘K", a glyph outside the bundled text font, which rendered as
  a tofu box on Linux. The app now ships DejaVu Sans as a fallback font
  (Bitstream Vera license, notice in `crates/app-shell/fonts/LICENSE`), so the
  symbol renders everywhere.

### Added

- **A permanent end-to-end workflow suite.** `cargo test -p
  supportos-plus-app-shell --features kittest-ui --test e2e_full_workflow`
  boots the real application (workers, sync engine, task bridge) against a
  mock Help Scout API and drives all 23 pages, every tab, every reachable
  control and every creation form, asserting each write at the HTTP boundary
  and in SQLite. It runs in CI on every push (lavapipe software Vulkan) and
  produced the v1.13.8 release-gate proof pack: 174 verified-distinct
  screenshots, 697 recorded HTTP requests, 8 accessibility tree dumps and the
  database evidence, all under `docs/e2e/2026-12-31-release/` with a full
  report. The v1.13.7 webhook self-heal is re-proven there: a stale 9-event
  hook is re-registered with all 29 documented events and the old twin is
  deleted, exactly as the Settings page reports.

## [1.13.7] — 2026-12-30

### Changed

- **The webhook subscription follows Help Scout's current event catalogue.**
  The webhook docs list nine events the app already processes but never
  asked for: AI-answer conversations (`convo.ai-answers.created`), tag
  changes (`tag.created`, `tag.updated`, `tag.deleted`), survey responses
  (`message.survey.response.received`), user status changes
  (`user.status.changed`) and the remaining Beacon chat events
  (`beacon.chat.agent.replied`, `beacon.chat.assigned`,
  `beacon.chat.ended`). Without them, tag edits, survey responses and user
  status changes reached the mirror only on the next poll. The subscription
  now requests all 29 documented events; the Connection Doctor re-registers
  the hook on the first start after this update, and when an account is not
  offered a newer event, the accepted intersection is registered and the
  rest are recorded as dropped.

# Changelog

All notable changes to **SupportOS+** (SupportOS-Plus) are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions follow [Semantic Versioning](https://semver.org/).

## [1.13.6] — 2026-12-30

### Changed

- **`reqwest` moves from 0.13.5 to 0.13.6**, taking `hyper-util` 0.1.23
  and `tower-http` 0.7.1 with it; it was the only newer version among the
  workspace's direct dependencies at the 2026-12-30 audit.

### Fixed

- **Repository metadata catches up with the releases.** `SECURITY.md` still
  named v1.11.2 as the newest release; it now links to the latest release
  instead of naming a version. The changelog lacked the link references for
  v1.12.0 and v1.13.0 to v1.13.5, so those headings rendered as plain text;
  the seven references are added. The sitemap's `lastmod` moves from
  2026-12-18 to 2026-12-30.

## [1.13.5] — 2026-12-30

### Security

- **The D-Bus stack behind the Linux accessibility bridge moves to the
  patched releases.** RustSec published RUSTSEC-2026-0740 (`zbus` 5.19.0:
  one message from a bus peer can end the connection, use up to 3 GiB of
  memory or cause a panic) and RUSTSEC-2026-0741 (`zvariant` 5.15.1: 1 MiB
  of crafted data can take 1 GiB of memory, and some conversions panic).
  Both crates reach the workspace only through `accesskit_unix`, the
  accessibility bus behind egui/eframe. The lock file now pins `zbus`
  5.19.2 and `zvariant` 5.15.2, which return errors instead and bound the
  memory a message may take; no source changes were needed. With
  `zbus` 5.19.1+ in place the earlier RUSTSEC-2026-0724 ignore entry in
  `deny.toml` is removed, since the advisory is patched rather than
  tolerated.

### Fixed

- **Dependabot auto-merge can start.** The repository's Actions allowlist
  (GitHub-owned actions plus `Swatinem/rust-cache`) rejected
  `dependabot/fetch-metadata`, the action from which the auto-merge
  workflow reads the update type, so every run of that workflow — 27,
  including the three for the Dependabot pull requests merged into
  v1.13.4 — failed at startup and each bump still needed a manual merge.
  `dependabot/fetch-metadata@*` is now allowed; the workflow keeps its
  commit pin.

- **The install instructions name the current release.** `README.md`, the
  GitHub Pages landing page and the user manual still pointed at v1.11.2,
  six releases behind, with download commands for the files of that
  version. All three now name v1.13.4 and the commit it was built from,
  and a new xtask hygiene test
  (`install_documents_name_the_workspace_version`) fails `cargo test`
  whenever the version in those documents drifts from the workspace
  version, so a release can no longer ship without them.

## [1.13.4] — 2026-12-29

### Changed

- **Dependency updates from Dependabot, released together.** `quick-xml`
  moves from 0.42.0 to 0.43.0; its release notes list breaking changes (the
  `Hash`, `PartialOrd` and `Ord` implementations were removed from its event
  types), and the workspace builds and the full test suite passes against
  it, so nothing in SupportOS+ relied on the removed traits. The cargo
  minor-and-patch group moves `thiserror` 2.0.21 → 2.0.24, `tokio` 1.54.2 →
  1.55.0, `libc` 0.2.191 → 0.2.192 and `zip` 9.10.0 → 9.10.1, and the CI
  workflow's `dependabot/fetch-metadata` action moves from 2.5.0 to 3.1.0.
  Each update passed the complete CI gate on its own pull request and again
  on `main` after the merges.

## [1.13.3] — 2026-12-28

### Fixed

- **Team members and saved replies are populated against the live API.** A
  fresh audit of every Help Scout call site against the current developer
  documentation found several responses the client read in a shape the API
  never sends. Teams do not embed their members: `GET /v2/teams` returns id
  and name only, so every team mirrored with an empty member list. Members
  are now read from `GET /v2/teams/{id}/members`. The saved-reply list is a
  bare JSON array of `id`, `name` and `preview` — no `_embedded` envelope and
  no `text` — so the list came back empty; it is read as an array now and
  each reply's `text` is fetched from `GET …/saved-replies/{id}`, which keeps
  saved-reply search working.
- **Custom field options, tag names and conversation custom fields follow the
  documented shapes.** Inbox field options live in each field's `options`
  array, not under `_embedded`, so dropdown fields had no options to show or
  match against. Tag names live in `name` (the client read `tag`), which left
  tag names blank. Conversation custom fields arrive as v3 `customFields[]`
  entries carrying `id`, `value` and the label in `text`; the client read the
  older v2 `fields[]`/`label` shape, so conversation field values were never
  mirrored. The v2 shape remains as a fallback.
- **Customers and threads read the documented embedded layout.** A customer's
  emails, phones, chats, websites, social profiles, address and property
  values all sit under `_embedded`; `organization` is a name string paired
  with a numeric `organizationId`, and `age` is a string. The client expected
  those channels at the top level and an organization object, so customer
  contact details and addresses were missing from the mirror. Thread
  attachments sit under `_embedded.attachments` and a scheduled send time
  under `scheduled.scheduledFor`; both were read from flat keys and came
  back empty.
- **Property definitions and values now join on their slug.** Customer and
  organization property definitions carry no numeric id — the `slug` is the
  identity — while local rows join values to definitions by id. Both sides
  now derive the same stable key from the slug, so a value finds its
  definition and its display name; dropdown values are mirrored by their
  label, the form segment rules compare against. Organization property
  definitions are requested from the documented
  `GET /v2/organizations/properties` (the previous path is kept as a
  fallback, and a 404 on both still means "none"). Organization property
  values are only returned when asked for, so each organization is fetched
  with `includeProperties=true` — but only when the account defines
  organization properties, so accounts that do not pay no extra requests.
- **Conversation creation and replies follow the documented contract.**
  Creating a conversation sent `status: "open"`, which the API does not
  accept (`active`, `closed`, `pending`); it sends `active` now and reads the
  created thread id from the response's `threadIds[]` array. A reply thread
  requires a `customer` object: when no customer id was given, the client now
  resolves the conversation's `primaryCustomer` before sending, instead of
  posting a reply the API would reject.
- **List pagination no longer stops after the first page.** The v3 threads
  list paginates through a `page` object rather than a `next` link; the
  walker now follows the page numbers the API reports, so long threads are
  no longer cut off after the first page and pages are not skipped whether
  the API counts from zero or one. Inbox fields, folders and teams paginate
  through the same `page` object. Docs articles read `createdAt`/`updatedAt`
  and string category ids, and an article whose `updatedAt` matches the
  mirror is skipped instead of refetched.
- **OAuth and user details read the documented fields.** A token grant that
  returns no refresh token now clears the stored one instead of leaving a
  stale token to fail the next refresh, and user `alternateEmails` are read
  as the plain strings the API sends. Every fix is pinned by a regression
  test that serves the documented wire shape.

## [1.13.2] — 2026-12-27

### Fixed

- **Help Scout property and system-user lists no longer come back empty
  against the live API.** The client read the wrong envelope keys: the API
  ships customer property definitions under `_embedded["customer-properties"]`,
  organization property definitions under `_embedded["organization-properties"]`,
  and system users under `_embedded["system_users"]`, while the client probed
  other spellings and treated a miss as "none". Nothing errored — screens and
  sync simply showed no custom properties and no system users, because local
  fixtures served the same wrong keys and passed. The documented keys are read
  first now (legacy spellings kept as fallbacks), and the test fixtures serve
  the documented wire shapes end-to-end.
- **Threads written by Help Scout automation are attributed correctly.** List
  Threads (v3) and webhook V3 payloads spell the author type `system_user`
  (underscore); the client compared against the hyphenated `system-user`, so
  automation-authored replies and notes lost their author attribution. Both
  spellings are accepted now, pinned by unit tests.
- **Webhook registration and health checks follow the documented contract.**
  Registration sends `payloadVersion: "V3"` — the API's default V2 is
  deprecated (since 2026-05-20) and strips `system_user` author types from
  delivered events, which would have quietly re-broken attribution on live
  webhooks. The webhook list reads the documented `state` field
  (`enabled`/`disabled`) with a `status` fallback: a hook disabled server-side
  previously read as enabled, so the re-registration repair in webhook health
  never fired on the live API. Covered by new regression tests (wire
  conformance, the state field, and the V3 opt-in).

## [1.13.1] — 2026-12-26

### Fixed

- **AI Draft no longer bleeds across conversations.** The composer's AI Draft
  button fell back to the in-memory Copilot report when no stored draft
  existed, and that report kept whatever conversation it was computed for
  after you switched tickets — so a draft written for conversation A could
  land in conversation B's composer. The report is now stamped with its
  conversation and dropped when you navigate away (or toggle the panel
  closed); the fallback only fires when the report belongs to the ticket on
  screen. With nothing to insert, the existing "No AI draft yet — open
  Copilot to analyze the conversation first" status is what you see, instead
  of a silent foreign draft. Covered by a regression test
  (`copilot_report_never_leaks_across_conversations`).

## [1.13.0] — 2026-12-25

### Added

- **Opt-in rich text in the Inbox composer.** A new **Rich text** toggle sits
  next to the Reply/Note switch. With it on, a format toolbar (bold, italic,
  code, link, list) inserts composer markdown into the draft, and the reply
  or note is delivered to Help Scout as **sanitized HTML** — the same
  ammonia allowlist that protects the reader also guards the writer, so a
  `javascript:` URL or a stray `<script>` in the draft can never reach a
  customer. The plain text stays what the AI coaching tools see (Review,
  Shorten/Expand/Warmer and Translate all strip the markers first), the
  duplicate-send protection keeps hashing the plain text, and messages sync
  back through the normal mirror so the thread renders the formatting with
  the existing rich-text renderer. Turn the toggle off and the composer
  behaves exactly as before.

### Changed

- The outbound worker accepts an optional `html` field on `create_reply` and
  `create_note` jobs and uses it as the Help Scout thread body when present;
  plain-text jobs are untouched.

## [1.12.0] — 2026-12-25

### Added

- **Client and interaction overrides are wired end to end.** The override
  engine plumbing is restored on the core side and surfaced in the UI:
  write APIs for client and interaction overrides and a Human overrides
  card on the customer page, so overrides are set from the app instead of
  being edited in the database.
- **Incident external references.** Incident detail gains an External
  references card, backed by a restored reader and add/delete APIs, so
  third-party tracking links stay attached to the incident record.
- **Saved inbox views.** The inbox filters row gains Views
  (save / apply / delete) behind the `saved_views` APIs, so a triage
  layout can be stored and reapplied in one click.
- **Metric definitions and a Metrics tab in Reports.** The new
  `reports::metric_definitions` reader feeds a Metrics tab that documents
  each metric next to the charts that use it.
- **Thread recipients.** The inbox conversation card shows a To/CC row,
  filled by the `sync_engine` recipients reader.
- **Migration `m069_restore_wired_tables` (boot v60).** Recreates the
  five tables and two indexes the restored features rely on, on every
  database path, and re-extends `KEEP_TABLES` so an upgrade drops
  nothing.

### Changed

- **The kittest snapshot gate renders every suite per run again.**
  `--no-fail-fast` had been placed after the test-harness separator, so
  libtest rejected it and the gate never actually ran; it now sits before
  the separator, so one drifting suite no longer hides drift in the
  others.
- **Budgets gate.** Three long UI functions were split into phase
  sub-functions and the `heuristic_recommendation` baseline is restored
  at 139.

### Security

- **ammonia 4.2.6 → 4.2.7** ([RUSTSEC-2026-0716](https://rustsec.org/advisories/RUSTSEC-2026-0716)):
  upstream fix for the sanitization bug that could let a `javascript:` URL
  through SVG `set`/`href` handling. The 4.2.6 release was also yanked
  from crates.io and is no longer referenced.

## [1.11.2] — 2026-12-18

### Changed

- **Connector credentials are sealed.** The bearer token or header value of
  an HTTP connector was stored as readable text in the connector row and
  handed back to the page on every list. It is now encrypted with the
  secrets master key under a name bound to the connector
  (`connector_auth:<id>:token` or `connector_auth:<id>:headerValue`), the
  connector record carries only the mode, the header name and two flags
  (`hasToken`, `hasHeaderValue`), and the form shows *saved — enter a new
  value to replace it* instead of the value. Credentials saved by earlier
  versions are sealed at the next start, the old row is overwritten with
  the database's secure-delete setting on and the write-ahead log is
  flushed afterwards, so no copy of the plaintext stays in the database
  files. Backups and data-folder copies made with an earlier version still
  contain them in clear. Deleting a connector or switching
  its authentication to none deletes the stored credential; a value copied
  under another connector's name does not decrypt. Without the key file a
  new credential is refused with instructions to restore `secrets.key`,
  while editing the other fields of an existing connector keeps working.
- **Files are replaced in one step on every platform.** Backups and exports
  staged since 1.11.1 removed the existing file before moving the new one
  into place on Windows, which left a moment with no file at all. The
  staged file now replaces the existing one in a single step on Windows as
  it already did on Linux and macOS.

### Fixed

- **AI keys never travel over an unencrypted connection.** An AI endpoint
  key (OpenAI-compatible endpoints, the LM Studio key and embedding keys)
  is sent only over `https` or to a loopback address such as
  `http://127.0.0.1:1234` or `http://localhost:1234`. For any other
  plain-http address the request is refused before anything is sent, with
  the message *LM Studio API key refused for …: plain http would send the
  key in the clear*, which the AI Center's endpoint test shows. Endpoints
  without a key keep working over plain http as before.

## [1.11.1] — 2026-12-17

### Added

- **Bound secret envelopes.** Stored secrets (Help Scout credentials, the
  webhook secret, the Docs API key and AI endpoint keys) are encrypted with
  the setting's name bound into the envelope, so a value copied under
  another name no longer decrypts. Envelopes written by earlier versions
  still decrypt and are rebound once at the next start (boot step
  `m066_secret_binding`).
- **Lost key file handling.** When `secrets.key` is missing but the
  database still holds encrypted secrets, SupportOS+ no longer creates a
  replacement key silently. It starts, logs the situation and shows a
  notice on the Help Scout settings tab: put the key file back and restart
  to use the saved credentials again, or enter them again and press Save
  Credentials, which starts a new key and discards the secrets that only the
  old key could read (recorded in the diagnostics event log).

### Changed

- **Backups and exports are written atomically.** The backup database, its
  settings sidecar, the JSON export and the conversations CSV export are
  written to a private staging file, flushed to disk and then moved into
  place, so an interrupted write never leaves a half-written file behind.
  The backups directory is accessible to its owner only (0700) and every
  written file is private to the owner (0600).
- **Settings operations run in the background.** Create Backup, Export
  JSON, Export Conversations CSV, Restore and Knowledge → Re-index run on
  a background thread; the page shows which operation is running and stays
  responsive. A failed export is reported as an error instead of a path
  reading "(failed)".
- **Connector requests are pinned.** An HTTP connector sends its request to
  the addresses that passed the SSRF check instead of resolving the host a
  second time (which could answer with an internal address), and it ignores
  proxy environment variables.
- **Bounded shutdown.** At exit the app waits up to five seconds for the
  background worker thread; if it has not stopped by then the app logs a
  warning and leaves the thread to finish on its own instead of hanging.
- The README documents the remaining environment variables
  (`HELPSCOUT_API_BASE`, `HELPSCOUT_DOCS_API_BASE`, `SPP_RENDERER`,
  `SPP_LOG_FORMAT`).

### Fixed

- **Interrupted replies.** A reply that was being sent when the app stopped
  is marked failed with an explanation instead of being sent again.
- **Interrupted jobs and webhook events.** Work left running by a restart is
  closed out at stop, at start and on the ten-minute sweep. Safe jobs return
  to the queue without spending a retry attempt; an AI note or a workflow
  run whose remote effect cannot be checked is failed instead of run twice.
- **AI note posted twice.** When the follow-up refresh failed after an AI
  note was posted, the job was retried and could post the note again; the
  refresh failure is now logged and the job completes.
- **Outbound replies wait behind background jobs.** Sending replies has its
  own two-second timer, and embedding and rebuild jobs no longer hold the
  database on the worker threads that serve timers and sends.
- **Delete webhooks.** A conversation or customer delete webhook asks Help
  Scout first and changes local rows only when Help Scout confirms the
  record is gone.
- **Local webhook listener.** The listener accepts at most 32 connections,
  reads with a 10-second timeout and a 30-second deadline per connection,
  and rate-limits its overload log.
- **Help Scout client.** A rejected access token is renewed once (refresh
  token first, then client credentials) and shared by concurrent requests;
  response bodies are read in pieces with a 64 MiB cap and an unreadable
  body is an error; request URLs are kept out of error messages; the client
  refuses to connect to an API base that is not `https` (plain `http` is
  allowed only on a loopback address) and connects with a 10-second
  timeout.
- **Database lock at shutdown.** Shutdown cleanup waits at most two seconds
  for the database write lock.
- **Help Scout rate-limit state.** The rate-limit state is written to the
  database only when one of its values changes, instead of on every
  response.
- **LM Studio and AI endpoint client.** When the HTTP client for an LM
  Studio or OpenAI-compatible endpoint cannot be built, every request now
  fails with that error instead of retrying the same build and silently
  falling back to a default client.

## [1.11.0] — 2026-12-16

### Added

- **Scheduled replies.** The inbox composer has a Send-later row
  (in 2h, tomorrow, in 3d). Sending schedules a Help Scout draft and
  arms it with unschedule-on-customer-reply, so a customer reply
  cancels it automatically. Scheduled threads show a badge in the
  reader with **Send now** (publish immediately) and **Cancel**
  (back to draft). Thread schedules are mirrored
  (`conversation_threads.scheduled_for` is written by sync).
- **Custom fields you can edit.** Conversation custom field values are
  mirrored into a new `conversation_field_values` table, shown and
  editable in the reader's action bar (dropdown for list fields, text
  otherwise) with Save/Discard. Saving queues a real
  `PUT /v2/conversations/{id}/fields`. The long-dead
  `last_custom_field_change_at` column now gets a writer, and changes
  land in the activity feed as `custom_fields_changed`.
- **Mailbox routing.** Operations → Library gained a "Mailbox routing"
  section: a Fetch button asks Help Scout for
  `GET /v2/mailboxes/{id}/routing` per mailbox (state, assignment
  method, limit, users) and stores it in `routing_configurations`.
- **Provider round-trip.** Sync Health gained a ping card: one timed
  authenticated `GET /v2/users/me` from this machine, with the last
  result and latency.
- **Help Center reconcile.** Knowledge gained "Reconcile all docs":
  one flat pass over every collection's articles
  (`list_docs`) that confirms the mirror and removes rows whose
  article no longer exists remotely.
- **Out-of-band ratings.** The reader's action bar can record a rating
  the customer gave outside the survey (Great/Okay/Not Good with a
  comment). The provider is asked first; the real provider declines
  honestly (Help Scout documents no rating-creation endpoint) and the
  rating is kept in the local mirror with a negative id and a
  "recorded locally" marker. The `message.survey.response.received`
  webhook is no longer rejected as unknown: it records the same way.
- **A provider hook for customer replies.** `convo.customer.reply.created`
  now also notifies the provider, which in the empty world drops
  scheduled replies flagged unschedule-on-customer-reply — the same
  semantics the real Help Scout applies remotely.
- **Reset clears provider state.** Settings → Data reset now also
  resets the provider (rate-limit window and counters), so a wiped
  workspace starts with clean local request bookkeeping.
- **A switch for the AI evaluation mode** (Settings → Sync & AI, card
  "AI behaviour"). The application read the `ai_evaluation_mode`
  setting but offered no way to change it, so the kill switch could
  only be turned on by editing the settings table by hand. While the
  switch is on, notes, replies, status changes and assignments are
  not sent to Help Scout, and queued outbound work is marked failed
  instead of being delivered. A warning on the page shows the state;
  saving applies it at once, without a restart.
- **arm64 release assets.** The release workflow builds an aarch64
  AppImage and .deb beside the x86_64 ones, and one `SHA256SUMS.txt`
  covers both. CI builds and smoke-tests both architectures on every
  change. The first release to carry them is the one tagged after
  this entry.
- **Complexity budgets** (`xtask budgets`). A new CI gate fails when a
  function in the core or app-shell crate grows past 100 lines, when a
  production statement discards a result without being listed in the
  baseline, and when a baseline entry no longer matches the code. The
  baseline lives in `crates/xtask/src/budgets_baseline.rs` and can
  only shrink by editing it deliberately.
- **Safety comments on every `unsafe` block.** Each of the eight `unsafe`
  blocks (four in the single-instance lock, one in the sqlite-vec loader,
  three in the sandbox tests) states the invariant that makes it sound, and
  `clippy::undocumented_unsafe_blocks` fails the build for a new one.
  The zero-comment policy keeps these `// SAFETY:` lines.
- **A scheduled maintenance workflow** (Mondays 03:17 UTC) measures
  test coverage with `cargo llvm-cov` and runs the ignored benchmark
  tests, uploading both reports as workflow artifacts.
- **A Windows CI job** runs `cargo check --workspace --all-targets
  --no-default-features` on every push, so a Unix-only call in the Windows
  build path is caught when it is introduced. The default `sandbox` feature
  needs Linux, so the Windows build is the documented configuration
  without it.
- **Repository policy files.** `SECURITY.md` (how to report a
  vulnerability privately and which versions are supported),
  `CONTRIBUTING.md` (the xtask commands, the unwrap, comment and budget
  policies, the commit convention), `CODE_OF_CONDUCT.md`, a
  `CODEOWNERS` file, a pull request template and issue templates.
- **The user manual is part of the repository again**, at
  `docs/USER_MANUAL.md`, and is linked from the README.

### Changed

- **The ten provider methods are part of the `HelpScoutProvider` trait
  again.** An earlier unreleased pass removed `list_docs`,
  `submit_rating`, `customer_replies`, `reset`,
  `update_custom_fields`, `schedule_thread`,
  `publish_scheduled_thread`, `delete_thread_schedule`,
  `get_routing_configuration` and `ping` because nothing called them.
  They are back, and each one now has a production caller (the
  features listed under Added).
- **The single-instance lock works on Windows.** It used `flock`, a
  Unix-only call, so the application could not be built for Windows.
  It uses `flock` on Unix and `LockFileEx` on Windows; `libc` is now a
  Unix-only dependency and `windows-sys` a Windows-only one.
- **Time handling moved from chrono to jiff.** Stored timestamps keep
  their exact shape. Time zone rules come from the operating system
  when it has them, and otherwise from a copy embedded in the
  executable (no more than about 280 KB), so business hours still work
  on a machine without time zone data. When the operating system
  updates its time zone data, the application follows it.
- **The legacy "qdrant" names are gone.** The settings keys are
  `vector_index` and `vector_index_enabled`; existing values are
  migrated once at startup.
- **A failed best-effort operation is logged, not swallowed.** 335
  production statements used to discard a `Result` with `let _ = …;`
  (schema-version bookkeeping, audit and notification writes, vector
  index upserts, file clean-up, job bookkeeping). They now call
  `log_failure(result, "what was being done")`, which emits a warning
  on the `spp_core::best_effort` log target when the operation fails.
  The behaviour of the application is unchanged: nothing is retried
  and no user action is blocked.
- **CI checks every policy it documents.** Workflow actions are pinned
  to commit hashes, the runners are `ubuntu-24.04`, `ubuntu-24.04-arm`
  and `windows-2025`, and the workflow runs the no-simulation gate, the
  unwrap policy, the complexity budgets, the format check, the icon
  check, the zero-comment check (`strip-comments --check`), clippy and
  the tests with `-D warnings`.
- **Dependabot keeps the repository current.** Dependabot security
  updates are switched on, and a `.github/dependabot.yml` opens grouped
  weekly pull requests for the cargo dependencies and the GitHub
  Actions (at most five at a time), each gated by the full CI workflow.
- **The dependency audit is stricter.** cargo-deny is pinned to 0.22.3
  and runs with all features for three targets (x86_64 Linux, aarch64
  Linux, x86_64 Windows). Unmaintained and unsound advisories are
  errors. The advisory ignore list holds four entries, each an
  unmaintained crate pulled in through the PDF parser or the Linux
  accessibility bus, each with a written reason and a review date.
  Duplicate crate versions are denied except for listed transitive
  crates whose generations different upstreams require.
- **Ninety-eight long functions were shortened.** The complexity
  budget's first closing pass split every over-budget function that had
  one: twenty-seven in the core crate (the segment, quality, coaching,
  migration, mirror, sync-schema and analytics functions) and all
  seventy-one baselined functions of the app shell, each into focused
  private helpers with identical behavior. The budgets baseline shrinks
  from 174 to 76 entries; the survivors are core functions whose split
  is not worth its churn, and the gate still fails for any new function
  over 100 lines.
- **`xtask healthcheck` reports an unmigrated database**
- **main requires a pull request.** A repository ruleset requires a
  pull request and the CI checks green before anything can land on
  main; force pushes and deletions are blocked.
 ("not
  migrated") instead of stopping at the first missing table.
- **Dependencies.** `url` 2.5.9 and `serde_json` 1.0.157 close four
  published advisories. 163 crates in `Cargo.lock` were updated to the
  newest release their version requirements allow (among them `aws-lc-
  rs` 1.20.0, `rustls` 0.23.49, `tokio` 1.54.2 and `zip` 9.9.0), which
  replaces the yanked `clipboard-win` 5.4.1 with 5.5.0. 6 crates left
  the lock (combine, fs_extra, same-file, walkdir, wasip2, wit-bindgen)
  and 3 entered it (constant_time_eq, utf_types, zeroize_derive). The toolkit follows: `eframe`, `egui`
  and `egui_kittest` moved from 0.37 to 0.38.1 (inline code styling now
  lives in `Visuals::code`, `Grid` tables stripe by default; the nineteen
  golden snapshots the new rendering affected were regenerated), `rusqlite`
  0.41 became 0.44, and the font and text stack (fontique, glifo,
  harfrust, skrifa, vello) sits at its current releases.

### Removed

- **The design archive moved out of the repository.** The superseded
  mockups, UX audit reports and pre-1.11 manuals now live in the private
  `SupportOS-Plus-archive` repository, and the README points there.
- **The informal tags and draft releases are gone.** design-lab-v1 to
  v3, ux-reskin-plan-v1, deep-audit-v1 and pre-refactor no longer
  clutter the tag and release lists; only semantic-version tags remain.
- **The history was rewritten once.** Every commit now carries the
  maintainer's GitHub noreply identity (replacing a personal e-mail
  address and placeholder agent identities), superseded archives,
  operational data files and large deleted blobs were purged, and a
  fresh clone is roughly 60 MB lighter.

### Fixed

- **Live Chats can show a transcript and send a reply again.** The
  app-shell's provider handle forwarded neither `get_chat` nor
  `send_chat_message`, so both always failed. Selecting a chat now
  fetches it by id and merges its transcript into the local mirror
  (10 second cooldown, only with a connected Help Scout account). The
  reply body matches the documented API (`{"body": …}`), and the
  mirror reads the documented `_embedded.events` shape.
- **Live Chats and Ratings say why the list is empty.** Help Scout
  documents no list endpoint for chats or ratings; they arrive by
  webhook and are fetched by id. The Live Chats empty state now says
  so instead of leaving an unexplained blank list.
- **Vector search honours the scope and entity filters.** Filters
  chosen in the search lanes are applied inside the dense nearest
  neighbour query for every entity family; before, they took effect
  in tests only.
- **The OAuth callback no longer silently moves to another port.**
  When the configured port is busy, SupportOS+ logs an error and keeps
  retrying that port. Settings → Help Scout shows the error, the
  browser authorization button is disabled while the listener's port
  differs from the redirect URI's, and starting the flow refuses
  rather than rewriting the redirect URI.
- **The parse sandbox fails loudly off Linux.** A build with the
  `sandbox` feature on a non-Linux target now stops at compile time;
  an unsandboxed pdf or docx parse logs a warning.
- **Two unmaintained crates are gone.** chrono and chrono-tz are
  replaced by jiff (details under Changed).
- Test helpers that only the interface tests use are compiled only
  with the `kittest-ui` feature, or are hidden from the documentation.
- **The inbox copilot sidebar follows the sidebar design language.**
  The copilot panel no longer draws a separator line against the
  reader, its labels wrap and clip inside the panel margin, and the
  similar-issue rows pin their score badge to the right edge with a
  truncating subject. A golden test locks the layout at 2560 px.
- **A quote in a filter value or a path no longer breaks the
  statement.** The notification list passed the type filter and the
  backup service passed the destination path into SQL as quoted text,
  so a value such as `it's` — or a backup folder named `agent's
  backups` — produced a syntax error. Both are bound parameters now,
  and a test covers each case, including a quote meant to end the
  string and start a new clause.
- **The boot-migration benchmark passes on a normal run again.** The
  ignored benchmark test asserted that opening a fresh database and
  applying every migration takes under two seconds; in the debug build
  that the weekly workflow runs, the same code took 3.2 seconds on a
  GitHub runner. The budget is now 10 seconds, so the test guards
  against a real regression instead of failing on every run.
- **The snapshot locks match the interface again.** The reader, the
  knowledge page and the sync-health page changed without their
  golden images being regenerated; the locks were refreshed so the
  drift gate compares the current layout. The one golden the font-stack
  upgrade missed — the settings evaluation-mode switch — drifted 37
  pixels past its 32-pixel budget on every CI run since; it is
  regenerated from the current rendering too.

## [1.10.2] — 2026-11-16

### Fixed — the audit-fix patch (program 4)

The independent post-release audit's fixable findings, resolved in one
owner-directed pass (CI runs #392+); zero behavior change — the 203
kittest goldens stay byte-identical:

- **Test scratch dirs no longer leak.** Every test-region temp dir is
  now owned by a Drop guard (`core::testkit::TempDir`, plus an
  app-shell `testsupport` twin): the workers test family previously
  leaked a dir per `temp_db()` call unconditionally (~24 per battery
  run); the others leaked on panic. After a full battery, /tmp now
  holds zero `spp-*` scratch dirs. Bench's hand-rolled local guard
  folds into testkit.
- **The repo surfaces README, LICENSE and CHANGELOG at the root**
  (moved from the archive): the landing page renders, GitHub detects
  the MIT license, release notes extract from the root changelog, and
  the README's CI section no longer cites the long-removed python gate
  scripts. The dangling `!.env.example` gitignore negation is gone.
- **The inbox display cap is `ellipsize` now** — the cross-crate name
  collision with `textutil::truncate_chars` (trim-first, off-by-one)
  ends; the no-trim display policy itself is unchanged, as is
  `cap_chars` as the shared truncation mechanism.

## [1.10.1] — 2026-11-16

### Changed — the residue-closure patch (program 3)

The audit's recorded follow-up notes, resolved in one
owner-directed pass (CI runs #386+); zero behavior change — the
203 kittest goldens stay byte-identical:

- **The char-safe truncation idiom is single-sourced.** The
  `.chars().take(n).collect()` mechanism (121 production sites,
  censused line-level AND text-level — multiline chains are
  invisible to a line scanner) now lives in
  `core::textutil::cap_chars`; every cap VALUE stays at its call
  site (mechanism folded, policy per-site). Two census-discovered
  byte-identical helper pairs folded with it:
  `textutil::truncate_chars` (notifications/notification_sweep —
  retiring the misleading bare `trim` name) and
  `textutil::excerpt` (interaction_signals/ai_attributes);
  analytics' hard-cap local `truncate_chars` deleted (a
  vocabulary collision resolved). Domain variants with genuinely
  different policies stay (quality's ASCII-dots excerpt, inbox's
  no-trim display cap), each dogfooding `cap_chars` internally.
- **The data-table cell renderer is single-sourced.** The three
  byte-identical private `dt_cell` copies
  (customers/incidents/organizations) fold into one
  `design::dt_cell` beside `data_table`; 11 call sites qualified.
- Two long-recorded proposals terminally ruled rather than left
  open: page-title consolidation rejected (indirection without
  abstraction), the pre-port gate-docstring option mooted.

## [1.10.0] — 2026-11-16

### Changed — the deep-refactor program: two programs, closed

The repository went through a full audit-driven refactor (program 1,
20 sessions, CI runs #301–#359; then the owner-directed option
execution, program 2, CI runs #360–#380), every batch battery-verified
locally and verified green on the 4-lane CI matrix. **Zero behavior
change is the deliverable** — the same app, the same pixels (the 203
kittest goldens stayed byte-identical throughout), now built on a tree
without the debt:

- **Zero comments tree-wide** (all Rust source plus the 12 build
  files; a `strip-comments` CI gate keeps it that way), zero dead
  code, zero duplicate error enums, and the repeated plumbing folded
  into shared helpers — 80 SQL row-collect sites into `db::query_rows`
  / `rows_ok`, 122 flat JSON key extractions into `json_fields`, 4
  LM-Studio send tails into `send_json`, the 4-page "Sync now"
  toolbar fragment into one `sync_now_button`.
- **Zero production `unwrap()` / `panic!` / `todo!` /
  `unreachable!`** — the strict conversion program turned every
  reachable site into honest `Result` propagation: 45
  constant-input constructors, 8 guarded post-conditions
  restructured at the type level (table-driven node kinds, bundled
  decision tuples, `Map` building), and the 3 bootstrap sites moved
  onto startup error channels that surface through the app's
  fatal-exit path instead of a panic. The surviving census is ONE
  production `expect()` (a compile-time-constant regex initializer)
  plus 4 dev-machinery sites in the build tooling — every one
  allowlisted with a written justification and enforced by the new
  unwrap-policy CI gate.
- **Naming, structure, visibility:** 17 mega-functions split along
  their dispatch seams (the `>2K`-line file set is empty), 10
  dishonest names renamed, the `pub` surface cut by 90 items,
  magic values catalog'd, and the 3 exhaustiveness-forced
  `unreachable!` arms replaced by honest shapes (a 23-arm match
  table, a `Nibble` range-newtype, an outer-arm re-nesting).
- **The guardrail era (new CI gates):** the no-simulation gate is
  now a first-class `xtask` subcommand — the build is
  single-language and the release container no longer installs
  python3; a new `unwrap-policy` gate fails CI on any new
  production `unwrap`/`expect`/panic without a recorded
  justification; and 20 high-value clippy pedantic lints
  (soundness-class casts, iterator misuse, builder-consumption
  bugs — selected zero-fire) are enforced at `-D warnings`.

### Removed

- The unused `scrypt` dependency (with its transitive salsa20 /
  pbkdf2); the 22-variant `CopilotTool` catalog enum and the
  `GraphHumanRelation` cascade (zero tree-wide consumers); the
  `scripts/` python gate, superseded by the `xtask` `gate`
  subcommand.

### Verified

- Every batch ran the full local battery (fmt, clippy on both
  feature lanes, all four test lanes, the icon/strip/gate gates)
  plus the CI matrix: check (incl. cargo-deny), AppImage + .deb
  packages with smoke boots on x86_64 and arm64, and the kittest
  pixel-drift gate. Terminal metrics: 261 Rust files / ~139.9K
  LOC, 0 comments, 0 production unwraps, 1 justified production
  expect, 30 justified `#[allow]`s, 203 goldens byte-identical.

## [1.9.8] — 2026-11-12

### Fixed — the visual integrity program: the 35-item visual register, closed

The first counted visual baseline (`ai/audit/visual/visual-defect-register-v1.md`,
35 defects in 5 classes found by an adversarial VLM pass over the CI goldens)
was remediated to completion in fix batches VF-1/2/3 + the VF-4 close-out.
Terminal state: **24 FIXED · 5 VERIFIED-satisfied · 3 ADDRESSED ·
2 RECLASSIFIED · 1 SUPERSEDED — 0 open, 0 partial.**

**The owner's three flagship complaints:**

- **Inbox T-composition** (the "sidebar goes beneath the reply" one): at
  1920 with the copilot docked, the composer now spans the reader+copilot
  columns and the copilot panel ends exactly at the composer's top edge —
  locked by 3 geometry-invariant suites across 12 monitor-class × state
  combos (800–2560), asserting on live panel rects.
- **The professional polish of the whole app**: spacing tokenized
  (SP1–SP6; a CI style-lint gate now fails on literal margin numbers in
  `pages/`), every page pass tier by tier, one chip/pill/rhythm treatment
  per class, three-tier list-row hierarchy, true-height scroll areas
  (the issue-radar `show_rows` row-height lie that clipped the last drill
  link is dead), day separators as quiet muted pills, short pages now end
  with a defined end-of-page marker instead of a background void.
- **"Zero golden drift" certifies the real look**: goldens previously
  rendered pages on a bare UI outside the production host — the 26 kittest
  suites now render through the exact production funnel
  (`design::host_standard_page` / `host_inbox_page`), all 203 goldens
  rebaselined through it and diff-locked twice.

**Battery on the final tree:** fmt, clippy (both lanes), the gates,
style-lint, all 26 kittest suites (215 tests) on the rebaselined goldens,
the workspace test battery, and SPP_SMOKE all green. Evidence pack with
before/after pairs and adversarial VLM re-audits in
`ai/audit/visual/evidence/`; the register itself is marked TERMINAL.

## [1.9.7] — 2026-11-11

### Fixed — the full audit program: all 44 findings of the repo audit closed

A full product audit (`docs/audit/repo-audit-v1.9.6.md` — 44 verified
findings in 5 classes, 9 practical-scenario walkthroughs) was executed
to completion: every P0, P1 and P2 finding is fixed in this release.

**P0 — wrong data, lying audit trails, user-visible malfunction:**

- **The weekly digest's "top issue clusters" is real data again**: the
  digest query read a database column that does not exist (the schema
  names it `name`, the query asked for `label`), failed silently and
  shipped an empty list in every weekly digest. The corrected query is
  locked by regression tests.
- **Knowledge Freshness counts real usage**: the "low usage" /
  "recurring questions" heuristics queried a citations table that was
  never created — so usage was always zero and the recurring flag could
  never fire. Usage now counts the distinct conversations whose AI runs
  actually cited the document.
- **Discarded AI drafts stay discarded**: a rejected draft no longer
  re-renders in the copilot card (where it could be re-inserted); the
  latest-draft lookup filters by state.
- **Malformed sync jobs fail loudly, not silently**: sync jobs with
  malformed payloads (missing remote id) now record a failure instead
  of "completing" without doing anything.
- **Legacy automation rules tell the truth about their triggers**: the
  three trigger types that no program code ever fires are surfaced as
  legacy/inert, and firing them honestly records "no engine handler"
  instead of a fake success.
- **Automation `SetPriority` actually sets the priority** (it used to
  record a successful run that did nothing), and the read-only
  pseudo-actions were removed from the approval flow instead of
  recording "Executed read action" for actions that read nothing.
- **Automation notes carry their body**: the `AddNote` operation stopped
  discarding the note text; the body now rides the real outbound
  note lane, idempotency-keyed.
- **The inbox priority filter filters on real data**: it used to match
  a mirror column the Help Scout mapper hard-codes to none (so every
  priority filter returned everything); it now filters on the local
  workflow priority that the UI actually edits — and that priority now
  has an edit surface (the six-state local workflow was engine-only
  before).

**P1 — dead ends and workflows that could not be completed:**

- **Notifications are navigable and count themselves**: notification
  cards deep-link to the conversation/customer/issue/campaign/job they
  describe, and the sidebar carries a live unread badge.
- **Connector credentials are configurable**: http connectors can be
  given none/header/bearer auth at create and edit time; the manual
  refresh answers "did it work?" with a toast carrying row counts or
  the error, and the pages reload on completion.
- **Incidents have a full lifecycle**: update, resolve, delete, unlink
  conversations — not create-only.
- **Inbox conversations get tags and snooze**: tag add/remove and
  snooze controls in the conversation action card; customer profile
  conversation rows are clickable.
- **Automation rules are editable**: full rule editing with a real
  assignee picker (not raw numeric ids) and a validated status
  vocabulary, plus the approval/run history the engine already kept.
- **AI Center endpoints are editable where they are yours**: custom
  endpoints' $/mtok prices can be corrected after creation, copilot
  sessions can be renamed/deleted, and golden sets can be
  created/deactivated — all previously create-only or inert.
- **Fresh installs no longer spawn doomed AI jobs**: with no LM
  Studio backend configured, the analyze/attribute jobs that would
  really-run/really-fail/really-notify on every synced conversation
  are suppressed, with a daily notification telling you exactly why
  (and how to enable AI).
- **Embedding indexing completes**: the 60-chunk per-pass cap now
  re-queues for another pass instead of stopping mid-corpus, chunks
  that fail 5 times are evicted with a visible reason, and Settings
  carries a "re-index vectors" action for the whole store.

**P2 — the remaining backlog (code, docs, infra and the eight UI
dead-end clusters):**

- **Worker retries honor the retryable flag**: deterministic AI
  failures fail terminally on attempt 1 instead of burning every
  retry and re-notifying each time; transport failures still retry.
  Every outbound HTTP lane carries explicit per-request timeouts, and
  the no-timeout fallback is a loud warning, not silence.
- **Embedding churn stops**: unchanged conversation chunks keep their
  embeddings on re-sync (content-hash diffing), instead of
  re-embedding the whole corpus every pass.
- **The me-user badge is never wrong**: the local-me fallback only
  applies on single-user mirrors, so multi-user Help Scout desks no
  longer badge the wrong agent as "you".
- **Reconcile runs on a schedule**: the drift-repair pass that was
  manual-only now has a configurable timer (Settings, default daily,
  off at 0) and restarts the workers on change.
- **The eight UI dead-end clusters are closed** (audit row 15):
  custom objects support links, editing and a pager; the issue radar
  drill-downs, known-issue lifecycle and auto-refresh; outreach
  segment previews, campaign editing and a DNC picker; reports
  filters are pickers (not CSV id lists) with clickable rows and
  deletable support-graph nodes; knowledge documents have a reader,
  per-document re-ingest and editing; organizations support
  edit/delete and clickable members; operations can one-click assign
  suggested assignees and create/edit workflows; live chats link to
  their conversation, can be ended by the agent and navigate to the
  customer.
- **Local ticket workflow states are surfaced** (B4): the engine's
  six-state workflow and its transition audit trail are visible and
  operable, not engine-only.
- **Unknown webhook events are marked honestly** (B7): a new Help
  Scout event type is stored with a visible "unknown type" state and
  note instead of silently "processed".
- **The restore flow tells the truth about secrets.key** (D4): the
  restore warning and the backups card explain what a missing
  secrets.key means and how to keep it with the backup.
- **Data retention is disclosed where the setting lives** (D8): a
  "Data retention" card on Settings → Sync & AI states exactly what a
  non-zero horizon deletes (and never deletes), the compliance
  trade-off and the cadence — and the retention clock now honors the
  manual's read-notification contract (read notifications age from
  when they were read, not from creation).
- **Honesty in docs and CI**: the webhook "loopback" registration
  reality (no public endpoint — the listener is loopback-only) is
  stated everywhere it was implied otherwise (D7); the user manual is
  re-stamped to the real version with the scheduled-reconcile and
  secrets.key guidance; the README's three stale rows fixed; release
  tags now run the full CI battery and the native arm64 packaging
  lane; dependency sources are deny-checked in CI.

### Fixed — the Help Center renders as articles, not HTML source

- **Help center articles display as articles**: the reader now renders
  the synced Help Scout HTML body through the same sanitized rich-text
  pipeline the inbox reader uses — headings, paragraphs, lists, code,
  links — instead of printing `<p>` and `<code>` tags as literal text,
  centered in the same 860px reading measure the inbox thread uses.

### Fixed — the AI reads the Help Center and the customers' own words

- **Reply drafting grounds in the Help Center too**: the LM Studio
  reply-draft evidence now includes help-center articles (via the docs
  full-text index) with their own citation id-space, so the draft can
  cite "how we explain this to customers" — and the leakage auditor's
  corpus grew to cover it.
- **Article drafting reads the customers' own words**: the gap →
  draft → review → publish chain's article drafting now carries the
  customer's question (not just the agent answers) in its citations
  and prompt.
- **"Draft reply with LM Studio" is one click in the copilot pane**:
  the trigger is on the conversation, not buried in AI Center — the
  draft lands as the usual "LM Studio draft" card with Insert →
  composer → Send (human-approved, exactly as before).

## [1.9.6] — 2026-11-08

### Fixed — the dashboard and the whole app modernized (owner-directed design program)

- **The dashboard no longer breaks at any width**: the root cause of
  cards overflowing, clipping their last column and drifting
  off-screen was card and table sizing treating the inner width as the
  outer width (every card was 30px wider than the layout math, and
  table columns rounded up fractionally, accumulating drift frame over
  frame). Cards now land on exact outer widths with integer columns,
  and the dashboard is restructured to the modern helpdesk pattern:
  KPI row → trend chart with insight side panel → equal-width
  breakdowns → full-width tables, with responsive 2/3/4/6-column tiers
  from 800 to 2560px.
- **One modern design language across every page**: a consistent type
  scale and one corner-radius system; elevated borderless cards in
  light mode; styled dropdowns, switches and segmented controls
  replacing the native widgets; Title Case buttons and sentence-case
  field labels everywhere (100+ labels swept); a balanced sidebar,
  views rail and top bar; the window now enforces a sensible minimum
  size.
- **The inbox reflows instead of breaking**: below ~900px of content
  the views rail folds into chips, the conversation list is
  proportional and resizable, the AI copilot docks beside the reader —
  or swaps in over it on narrow windows instead of crushing it — and
  the reply composer is one clean card that always fits the window
  bottom (it previously collapsed to a sliver and clipped on every
  width).

### Fixed — AI Center: layout repair and a real functional bug

- **Golden-set evals and ticket analysis work with LM Studio again**:
  structured-output requests sent OpenAI's legacy wire format, which
  LM Studio rejects with HTTP 400 ("response_format.type must be
  'json_schema' or 'text'"), killing every run. Requests now use the
  portable `json_schema` form — locked by a regression test against a
  mock LM Studio server.
- **All six AI Center tabs share one layout anatomy**: full-width
  titled cards, tables that span their cards exactly, empty states
  with the shared component, and golden-set errors collapsed into
  contained run blocks instead of raw multi-line dumps on the page.

### Fixed — one design principle on every display (2K, 4K and 8K included)

- **Content columns cap and center on wide displays**: above ~2060px of
  window width, every standard page renders a centered 1800px content
  column on the full-width background (the professional wide-window
  register), and the inbox reader caps at an 860px reading measure —
  instead of cards, tables and charts stretching to absurd widths on
  2560, 3840 or 7680px displays. Below the caps, layouts are
  pixel-identical to before.
- **No page-level list can overflow or hug at any width**: all
  remaining legacy tables (reports, knowledge, operations,
  diagnostics, automation, connectors, sync health, customer detail —
  17 lists) migrated to the exact-width table system with aligned
  header strips and wrapping cells.
- **Smaller consistency fixes**: customer "Last Contact" shows
  relative times ("3d ago", "Yesterday") instead of ellipsized raw
  timestamps; the incidents header no longer states its count twice;
  the top bar carries the active page's label on the left; report
  charts keep their axis labels clear of the line at edge points; and
  note cards show their avatar icon again (a token pair made it
  invisible).

### Internal — release packaging hardened

- The packaging step now retries transient download failures with
  backoff and pins every fetched artifact by checksum — including the
  AppImage runtime, which is downloaded once, verified, and passed to
  appimagetool explicitly — so a flaky release CDN can no longer sink
  a build.

## [1.9.5] — 2026-11-07

### Fixed — the backend-blocked UX-audit findings (Batch UXB-1: UX-26B/UX-34/UX-35)

- **Help Scout webhook signatures survive the old secret cap**: signing
  secrets used to be stored truncated at 40 characters, so webhooks
  registered by cap-era builds verified against a signature computed over
  only part of the real secret. `verify_delivery` now verifies with the
  full stored secret and keeps a compatibility fallback that accepts a
  signature over the first 40 characters — hooks registered by older
  builds keep working, and new registrations store the complete secret.
  The settings page no longer warns about the 40-character limit.
- **Operations tiles drill where the data actually lives**: the overview
  tiles now take their navigation and drill-down lines from the operations
  engine's own drill payload instead of a hardcoded copy of it, so the
  three tiles that were already marked drillable (Repeated issue, Known
  issue, AI escalation) are clickable like their siblings, and the
  failed-jobs drill lands on Diagnostics — the page where the failed-jobs
  table actually is.
- **Job-failure notifications read like a product, not a stack trace**:
  a failed background job now raises a notification with a friendly title
  (the job type, e.g. "Background job failed: AI task") and a classified
  body (unreachable / auth / rate-limited / bad response / misconfigured /
  unknown, with the host extracted and an LM Studio hint for localhost).
  The verbatim error, status code, queue and job type are preserved in
  the notification payload and revealed on hover — nothing is lost, the
  first read is just human.

### Internal — deterministic test clock (Batch UXB-T1, no user-facing change)

- The UI snapshot fixtures pin their clock (an anchor instant consulted
  by every date-tick read on the render path, behind a test-only feature
  gate), so "Nd ago" goldens no longer tick one day further at every UTC
  midnight. Production builds are semantically unchanged.

## [1.9.4] — 2026-11-05

### Fixed — background sync no longer stalls on local connectors

- **Local data sources read off the async runtime**: fetching rows from
  local JSON/CSV files and SQLite sources used to issue blocking
  filesystem and database calls on the shared async runtime, so a large
  file or a slow disk would freeze every other background task (sync,
  automation, digests) until the read finished. File reads are now async
  with a 10 MB safety cap, and the SQLite read runs on a dedicated
  blocking thread — a slow connector no longer holds the rest of the
  background work hostage. Error messages are unchanged.
- **Supply-chain gate warning-free**: refreshed a yanked transitive crate
  (`async-executor` 1.14.0 → 1.14.1) and dropped two stale packaging
  allowlist entries; the cargo-deny gate now passes with zero warnings.
  No application behavior change.

## [1.9.3] — 2026-11-04

### Fixed — the code-truth audit findings (Batch AU-1 → Batch AU-2, all fifteen items)

- **Automation works end-to-end**: rules now fire on the triggers the engine
  actually supports (`new_conversation`, `customer_reply`), action definitions
  are accepted in both the documented object shape and the array shape, the
  approval loop is closed end-to-end (a parked job raises an approval, and
  approve/reject really act on it), and the send-note action reaches outbound
  notes.
- **Digest top tags** join tags by id, so the report shows real tag names
  instead of an always-empty list.
- **Search page**: the search button is clickable (it previously rendered only
  during a single focus-loss frame) and hit cards open their records.
- **Mention composer**: the caret offset is reset whenever the composer body
  is replaced out-of-band, removing a char-boundary panic risk.
- **Knowledge**: review/verify actions run on the single-writer lane and
  refresh the loaded view immediately instead of blanking it.
- **Inbox**: switching conversations no longer submits a stale assignee, and
  deleting the selected conversation no longer loops the frame reload.
- **Deep links**: palette navigation lands on the record it named (conversations,
  customers, knowledge documents, help articles, known issues) instead of the
  previous selection.
- **AI center**: the "(unset)" role row really unroutes a model, role edits
  survive tab switches, and a failed probe surfaces an error instead of
  hanging on "probing…".
- **Sync notes** update when a sync completes (dashboard, customers,
  organizations, reports), and the operations view backs off instead of
  spinning when a snapshot fails.
- **Outreach campaign report** shows the producer's real totals and reply
  rate (previously an all-zeros table with a self-admitting callout).
- **Settings**: feedback clears on tab switch and is dismissable; Disconnect
  deactivates the in-session provider (no more 401 loops after disconnect);
  Reset workspace pauses background sync *before* wiping and says so honestly;
  a failed webhook health check refreshes the outcome display.
- **Palette/dialog arbitration**: while a destructive confirm is armed, the
  command palette stands down (no more Esc consuming races or ⌘K over a live
  confirm), and a second confirm request is rejected instead of silently
  overwriting the first.
- **Verified hygiene hardening**: consistent timestamp comparisons in quality
  day-windows and SLA last-customer-message selection; the job claim update
  is guarded on `status = 'queued'`; an exhausted-budget webhook redelivery
  requeues instead of being swallowed as a duplicate; the 6-hourly maintenance
  chain runs backups **first**, so a trends/retention failure can no longer
  silently disable backups.
- **Version check is documented as manual-only** (Settings → "check now"):
  no boot-time or periodic GitHub calls; the update payload parses only what
  the page displays.

### Removed — dead program surface (audit census, owner-dispositioned)

- 21 dead-in-program public items (unused DB helpers, SQL constants, count
  helpers, the redundant translation-schema creator, the design widgets never
  rendered — the inbox identity fixture now drives the exact live form).
- The five producer-less sync job arms; background work now runs where the
  program actually produces it (post-initial-sync follow-ups live in the
  auto-sync NEW branch).
- The name-only `encrypted_sync` stub (its log table is no longer created);
  write-only API-queue statistics.
- 16 created-never-used tables (plus the never-written side-threads family)
  are dropped by boot migration m063 on both upgraded and fresh databases.

## [1.9.2] — 2026-11-03

### Fixed — the two known production defects (the RF-FINISH known-bugs list, resolved in KB-1)

- **List pages re-queried the database every rendered frame while showing an
  empty state** (Inbox, Customers, Knowledge, Custom Objects): the
  empty-result branch of each page's load latch re-fired its query every
  frame, so an idle empty view burned continuous DB round-trips. All gates
  now load once and refetch only on explicit invalidation, with
  selection-scoped clearing where a selection change must re-query; each
  page carries a regression test mirroring the established latch pattern.
- **Settings → LM Studio could lose in-flight edits**: background refreshes
  clobbered unsaved typing and a stale snapshot could overwrite a save. The
  form now carries a persisted-triple dirty guard — reloads assign to the
  form only when it matches the saved snapshot, and a successful save
  re-bases the snapshot on the saved (trimmed) values; two regression tests
  mirror the General section's guard shape.

### Changed — internal hardening; no feature, workflow or data change (RF-1..11, KB-2..7)

- The refactor program landed end-to-end: dead-surface deletion (the legacy
  saved-views engine, unconsumed public APIs, placebo settings switches,
  dead DB-adjacent fields with their SELECT columns re-shifted), the two
  helper unifications (`escape_like` 5→1, `add_column_if_missing` 9→1),
  migration modules relocated byte-identically under `migrations/`,
  god-file splits by `git mv` + re-export (zero call-site churn), renames,
  docs sync, test-path moves, and the final comment-deletion wave.
- Visibility closeout (A1-3b): the public surface narrowed to the
  compiler-proven consumed face — 447 + 649 + 42 visibility narrows (kb4,
  kb5, kb7), ~127 compiler-certified dead-item deletions in the closeout
  alone, and an independent re-derivation of the whole census at this
  release's commit finding **zero surviving live candidates**. `cargo check
  --workspace --all-targets` finishes with zero diagnostics; clippy `-D
  warnings` is clean; the traceability gate holds 23 routes / 20 DC tags /
  27 ids.
- The egui kittest suite (24 suites / 175 tests / 171 goldens) is verified
  green in-sandbox on Mesa lavapipe + Xvfb as well as CI — the snapshot
  locks carry zero drift over the full set; the CI lane remains the
  canonical gate on every push.

## [1.9.1] — 2026-10-30

### Fixed — the Gate-G4 rejection fix wave (RS-4-1..RS-4-11), on the accepted state

v1.9.0 was tagged at the R4 STOP **before** the owner's live-use rejection was
diagnosed; every fix below lives first in this release. The owner re-tested the
fixed build, administered the acceptance instruments and closed GATE G4 with
the verdict **accepted** (2026-10-30; blind test + SUS records under
`docs/audit/acceptance/`).

- **The copilot panel rendered as a 42.5 px sliver overlapped by the reader**
  (the reported defect, at the owner's live 1625×828 aspect): egui lays
  widgets inside `ui.horizontal` out in EXTEND mode — text never wraps there —
  so a 369-character suggested reply laid out at full single-line width, blew
  the card's frame rect past the window edge, and the panel's size guard
  re-clamped the 320 px panel at that blown-out right edge, leaving the reader
  and composer to fill wrongly-reserved space. Root cause fixed:
  `cop_suggest` bullets now wrap explicitly with `break_long_tokens`
  (RS-4-4); rich-span body text token-breaks too (RS-4-3); the fix is locked
  by pixel tests, not by assertion.
- **HTML fragments could leak into the copilot summary** — `<br>`/`<p>` from
  raw ticket bodies reached the analyzer output. The analyzer now consumes
  strip_html'd bodies; core richtext gains `strip_html` + `break_long_tokens`
  with unit tests (RS-4-1/RS-4-2).
- **Cc/Bcc fields span the full composer width** instead of the narrower
  legacy box (RS-4-5).
- **The Ctrl+Enter send hint sits in the composer foot** — where the shortcut
  acts — instead of the views rail (RS-4-6).
- **Blank-name customers no longer render a headerless row**: conversation
  list and detail queries fall back to the email local-part, then
  `customer` (the Judy-row evidence; unit-tested, RS-4-7).
- **The dashboard/reports goldens never drift at midnight again** (RS-4-11
  clock seam): the chart subtitle and the reports builder date inputs derived
  their 30-day window from the wall clock, so their snapshot locks carried
  disclosed 120-px drift budgets — both budgets are DELETED and both suites
  lock byte-exact with zero tolerance; the 7d-stale backlog predicate reads
  the anchored window instead of the DB engine's `now` (production semantics
  unchanged; regression-tested both ways).
- **New permanent snapshot lock:** `kittest_inbox_copilot` locks the
  copilot-open state class — never locked before — at the owner's live aspect
  1625×828 light + dark, plus closed (RS-4-8). The verified set is 24 suites /
  175 tests / 171 goldens, all green over lavapipe+Xvfb; the tag is cut on the
  main commit CI's snapshots job already diffed, and the Release workflow
  re-runs fmt, clippy and the workspace tests before publishing.

## [1.9.0] — 2026-10-29

### Changed — Design-System reskin (the presentation layer, rebuilt on DC v1.0)

The owner-approved reskin (decisions.md D6: "everything is working fine, we need
to reskin only according to the new design system") ships in full. Every one of
the app's 23 routes now renders through the Design Contract v1.0 widget set —
the contract was extracted from the owner-approved design lab (Gate G1, commit
`af5bc2a`), and the Rust port never leads it. **No feature, data, workflow,
shortcut or page-set change**: every query, write, dialog and key binding is
byte-identical to 1.8.x; data-layer defects surfaced during the rebuild are
footnoted as receipt-cited quirks (DC C-1) and stay visible.

- **R1 — tokens (RS-12):** every `--ds-*` design token ported 1:1 into
  `design.rs` (LIGHT + DARK); DS.TONE is the single status→color map; the
  style lint (CI) bans raw color sites and off-scale spacing.
- **R2 — widget sets (RS-13/14/15):** the 17 canonical DS-C components (cards,
  tables, tabs, chips, buttons, forms, empty states, callout roles, toasts,
  detail panel, avatars, role-typed message cards, composer, AI identity set,
  console hero) as typed egui widgets — one DC sheet, one widget.
- **R3 — page waves (RS-16..RS-20):** all 23 routes rebuilt onto the six DS-A
  archetype recipes, with the archetype's presentation fixes applied (counter
  pills, filter bars, bar lists, danger zones, hero band) and every interactive
  control carrying its visible label for accessibility (`Response::labelled_by`
  / `widget_info`) — zero visual change from the lab.
- **Locked against drift:** 24 suites / 175 tests (173 kittest + 2 style lint) /
  171 goldens lock the
  real pages (not mocks) at 1440/1024/800 × 900, light + dark, diff-locked
  twice; CI now runs them on every push (the new `snapshots` job, lavapipe
  software Vulkan) — a visual regression on any page fails the build. The
  dashboard chart subtitle and the reports builder date inputs no longer
  derive from the wall clock at all (RS-4-11 clock seam: every window and
  seed derives from one pinned anchor in the tests, production keeps the
  wall clock; the 7d-stale backlog predicate reads the anchored window
  instead of the DB engine's `now`) — the two 120-px drift budgets those
  suites carried for two days are removed; both locks are byte-exact with
  zero tolerance.
- **Traceability gate (RS-21):** the R4 matrix
  (`docs/audit/acceptance/traceability-matrix.md`, screen region → DS-C id →
  DC row) is machine-checked in CI against the frozen contract and the route
  list; the acceptance records are folded into the printable report series
  (`docs/audit/SupportOS-Plus-Reskin-Acceptance-Report.pdf`).
- **Acceptance instruments (RS-21):** the 5-second AI-identification blind-test
  protocol and the SUS questionnaire (target ≥ 68) ship under
  `docs/audit/acceptance/` for the G4 final-acceptance administration.

## [1.8.3] — 2026-10-28

### Fixed — Diagnostics event log
- **The event log could be permanently empty in perfect silence** — a
  database that reached the current version with the pre-m050 table
  shape (a skipped or renumbered boot step, a restored backup) made
  every diagnostics write die with "no column named level" — an error
  every call site swallows — while every read returned an honest-looking
  empty list. "The event log reports nothing" was the visible result.
  `ensure_tables` now guarantees the full schema on **every** write,
  read and clear: new installs get the `level` column from the first
  CREATE, older shapes are self-healed in place (ALTER), and the m050
  migration shares the same one canonical guarantee. A write that still
  fails is now audible in the stdout log instead of vanishing.
- **Webhook-health failures never reached the event log** — the Diagnostics
  page promises "webhook rejections", but the health check only ever
  wrote its outcome to the Sync Health snapshot. Failed checks (error)
  and healed hooks (info) are now persisted to the event log too.
- **Seventeen zombie sync runs** — runs killed mid-flight (app closed
  during a sync) kept their `sync_runs` row in INITIALIZING forever, so
  Sync reports read as if nothing ever finished. At worker start, before
  any sync can be running, orphaned INITIALIZING/BACKFILLING rows are
  closed out as CANCELLED with a finished timestamp, and the cleanup is
  announced in the event log.

## [1.8.2] — 2026-10-28

### Fixed — Help Scout integration
- **Webhook registration rejected with 400 (`path: "url" — must be a
  valid URL.`)** — the platform's url validator refused the relay URL the
  health check sent (the live account hit this on 2026-10-27). The check
  now **normalizes the relay URL before anything is sent**: surrounding
  whitespace is trimmed, a missing scheme becomes https (the classic
  "funnel address pasted without the prefix"), and plain http is upgraded
  to https as in 1.8.1.
- **Undeliverable relay URLs are refused with the fix, not echoed as an
  opaque 400** — loopback, private, link-local and CGNAT hosts (127.0.0.1,
  192.168.x, 10.x, 100.64/10 — including Tailscale node IPs) never reach
  the API; the outcome instead names the stored value and says exactly
  what to set in Settings (a public https relay address such as
  `https://your-host.ts.net/webhook`).
- **Registration failures name the url they sent** — if the platform
  still rejects a registration, the error now carries `(the url we sent:
  …)` so any future rejection can be diagnosed from the Sync Health
  outcome alone.

## [1.8.1] — 2026-10-28

### Fixed — Help Scout integration
- **Webhook registration rejected with 400 ("Expected array of values
  from this list")** — Help Scout retired four event names the app
  subscribed to (`convo.updated`, `beacon.chat.agent.replied`,
  `beacon.chat.assigned`, `beacon.chat.ended`), and the platform rejects
  the whole registration when even one name is stale, leaving the webhook
  health check stuck "failed" forever. The shipped list now matches the
  platform's 2026-10 catalogue (and re-subscribes `convo.tags` /
  `convo.custom-fields`, documented valid again), and registration
  **self-heals**: if the platform ever retires a name again, the accepted
  values are read straight out of the 400 body and the subscription
  retries with the intersection — no release needed. The outcome names
  what was dropped.
- **Plain-http relay URLs are upgraded to https:// before registering**
  — Tailscale Funnel (and every other TLS relay) redirects http, and a
  hook registered against a redirecting URL would be disabled by Help
  Scout after ten bounced deliveries. Loopback URLs are exempt.

## [1.8.0] — 2026-10-27

The complete audit-fix release: every finding from a full source audit plus
live end-to-end testing against a real Help Scout account — 4 Critical,
8 High and 25 Medium issues — fixed and re-verified against the live API.

### Fixed — Help Scout integration
- **Conversation creation never worked against the real API** — the wrong
  API version was used (`/v3` instead of `/v2`), the new conversation's id
  is actually delivered in the `Resource-Id` response header (the app read
  a body field that does not exist), and Help Scout requires top-level
  `type` and `status` fields. Outreach campaigns and every other outbound
  create now deliver end to end.
- **Help-Center sync silently synced nothing** — the Docs API wraps every
  list response in a resource-named envelope (`collections` /
  `categories` / `articles`) the app did not unwrap, and ids are hex
  strings. Collections, categories and articles now sync, and the
  Knowledge page no longer shows a false "Docs API key missing" banner
  while sync works.
- **Customer contact channels were never fetched** — emails, phones,
  websites, chats and social profiles live behind per-customer
  sub-resources. The Customers page and Outreach recipient lists now
  populate from real data.
- **Upgrading from 1.7.3 now delivers the customer chat-channel mirror** —
  the table had been introduced by editing an already-applied migration in
  place, so upgraded databases (recorded version 52) never received it and
  the first chat-channel sync would fail. A new idempotent migration
  (version 53) creates it on upgrade and is a no-op on fresh installs.
- **Search was permanently empty** — nothing ever enqueued the index
  rebuild. The full-text index is now built at ingest and refreshed after
  every sync pass.
- The incremental-sync date filter used a timestamp format the real API
  rejects.
- Thread authorship is parsed from Help Scout's polymorphic `createdBy`
  object — attribution, automations and SLA reporting see the real author
  — and thread recipients accept the real plain-string `to`/`cc` arrays.
- SLA first-response math keys on real thread types and excludes customer
  replies, so "first response" measures agent responses only.
- Sync robustness: one poisoned record can no longer abort a whole sync
  stage; every crawl has page caps and in-loop cancel checks; the Docs
  fetch frontier rotates past the 500-article cap; Docs requests retry
  429/5xx with backoff; rate-limit `Retry-After` is honored up to 300 s;
  merged-conversation 301s are surfaced instead of silently followed;
  the webhook relay refuses to register with an empty secret; duplicate
  webhook events no longer overwrite the original event's state.

### Fixed — data safety
- Encrypted-bundle restore now stages and fsyncs the imported database and
  moves the live DB + WAL aside as one unit — a crash can no longer pair
  the fresh database with a stale WAL.
- Plaintext export snapshots, import temps, backups and PII exports are
  created with 0600 permissions, and stale temp files are swept.
- Workspace reset uses `secure_delete` + VACUUM — freed pages no longer
  carry recoverable customer data.
- Crafted `.sosync` bundles cannot force out-of-range scrypt work factors;
  requeuing stale running jobs is executor-aware (no double sends); the
  maintenance pass no longer holds the writer lane across `VACUUM INTO`;
  the backup settings sidecar survives data directories containing
  ".db" in the path.

### Security
- The parser sandbox is tightened: `read(2)` is pinned to stdio file
  descriptors, `mmap(2)` is anonymous-only, and `close(2)` is denied.
- OAuth failure pages answer HTTP 400 (previously 200); OAuth state
  consumption is a single atomic UPDATE (TOCTOU removed).
- Credential-bearing configuration structs redact their secrets in `Debug`
  output, and corrupt secrets-envelope reads warn instead of silently
  reading as "not set".

### Fixed — UI
- The "check for updates" result now actually displays.
- Search hit cards and palette deep links open the record they point to.
- The Search button no longer disappears while its field has focus.
- Legitimately-empty lists no longer re-query SQLite every rendered frame.
- The sidebar responds to mouse-wheel scrolling; the stray ScrollArea
  overlay on Diagnostics is gone; timestamps render in a human form;
  stale status messages clear when the condition clears; list caps are
  honest; the Help Scout credential form validates before claiming
  success; live-chat threads render their real messages instead of
  "Other".

### Packaging / docs / CI
- The `.deb` ships a machine-readable copyright file (Debian policy).
- CI hardening: concurrency groups, per-job timeouts, no persisted GitHub
  tokens on checkout; the release pipeline stays serialized.
- README corrected to 23 pages with every environment knob documented;
  the documented `cargo xtask` invocation now actually works; xtask
  database-operation defaults match the app's real data directory;
  orphaned one-shot scripts archived; an unused dependency dropped.

## [1.7.3] — 2026-10-26

### Added
- **Live terminal progress for the long sync stages** — the conversation
  walk and other slow passes report per-resource progress as they run
  instead of looking dead, and the "Cancel running sync" button is
  consulted inside the long page loops (not only between resources).

### Fixed
- HAL-style pagination caps for incremental passes so a looping `next`
  link can no longer spin forever.

## [1.7.2] — 2026-10-26

### Fixed
- **Page-1 pagination for the v2 list endpoints** — a malformed page
  cursor fell back to page 1 instead of erroring the whole pass, and a
  missing `organization-properties` payload is tolerated rather than
  fatal.
- Test mocks moved to the real 1-based Help Scout page convention.

## [1.7.1] — 2026-10-25

The first audit-fix release: every finding from the pre-release audit
(FIND-001..011) that needed a code change.

### Fixed
- **FIND-001** — the loopback listener honors `SPP_LOOPBACK_PORT`,
  falls back to an OS port with an explicit warning when the bind
  fails, and the actually-bound port is surfaced in Settings (with the
  "register this EXACTLY" redirect-URI guidance).
- **FIND-004** — the sidebar layout reserves the theme strip so the
  bottom navigation rows are reachable again.
- **FIND-005** — every destructive action (backup overwrite/restore,
  data reset, log clear, outreach cancel/DNC, AI job deletes) arms the
  shell confirm dialog before it runs.
- **FIND-006/007/008/009/010** — honest idle-sync message, knowledge
  zero-hit search surfaces a gap suggestion, issue-radar enqueue
  feedback, connector refresh-seconds validation, and the customers
  back-to-search flow re-runs the applied query.
- **FIND-011** — command-palette dismissal is layer-independent.
- **FIND-003 (hygiene)** — `secrets.key` is forward-guarded against
  being committed, and the audit record is in the docs.

## [1.7.0] — 2026-10-21

The "AI becomes real, learns, and the long tail ships honestly" release:
everything since 1.4.0 — Phases A ("Lights On"), K ("Learn & Advise") and
P ("Power & Polish") of the v2 blueprint, complete.

### Added — live chat (P2)

- **A Live chats page answers Beacon visitors while the chat is still
  open.** Chats arrive through the five `beacon.chat.*` webhook events
  (Help Scout has no chat list endpoint — the webhook IS the data path)
  and land in a new local mirror (m059) that keeps ended chats, because
  the platform stops serving them (`GET /v2/chats/{id}` answers 404 once
  a chat collapses into a conversation). Sending uses the documented
  `PUT /v2/chats/{id}/messages/{uuid}` contract: the message id is
  caller-generated, so a retry after a timeout can never double-send
  (the platform's 422 "id value is already in use" answer is treated as
  delivered). The send box enforces the platform's **assigned-agent
  rule** in plain language — unassigned chats note that sending accepts
  them, chats held by another agent are blocked with the 400 reason,
  ended chats point at the conversation they became.

### Added — the library surfaces (P3)

- **Saved replies become manageable from Operations** — create, edit
  and delete go straight to the platform (`POST`/`PUT`/`DELETE`
  `/v2/mailboxes/{id}/saved-replies`, the platform's required `name`
  enforced), and the table re-reads the platform's post-write list,
  never an optimistic local edit. Workflows, synced all along but
  invisible, surface with their type/status and a run action
  (`POST /v2/workflows/{id}/run`) that resolves the conversation number
  from the local mirror.

### Added — the webhook relay guard (P4, closes D21)

- **A silently deactivated Help Scout webhook now heals itself.** The
  new health check lists the account's hooks, verifies ours is
  registered, enabled and subscribed to the events the app processes,
  and re-registers it (with the stored secret, capped at the platform's
  40 characters) when the platform dropped, disabled or pruned it —
  then removes the stale twin. It runs every ~6 hours and on demand
  (Settings → "check now"), and its outcome surfaces in Settings and
  Sync Health. The user-run tunnel guide lives next to it: the listener
  stays loopback-only by design, the card documents cloudflared/ngrok/
  ssh relays, the probe that proves the chain (`curl -X POST …/webhook
  -d '{}'` must answer 401), and the honest limit that the API never
  reveals a hook's stored secret, so a rotated local secret needs a
  re-register.

### Added — the AI layer (Phase A, since 1.4.0)

- **A provider hub** (AI Center): local LM Studio / Ollama plus
  user-added OpenAI-compatible endpoints (BYOK, keys in the encrypted
  envelope), five model roles (Embed/Classify/Summarize/Draft/Agent)
  routed per role with a legacy fallback, per-endpoint health probes,
  a feature registry under one kill switch, and a cost ledger that
  prices token usage per feature per day.
- **The wire batch**: 14-key attribute extraction with human overrides,
  inbox triage chips, real issue clustering (daily cadence + manual),
  customer memory ("know before you reply") with a quarantine guard,
  post-resolution QA, coaching insights, and the golden-set eval that
  re-runs whenever the prompts or routing change.

### Added — the knowledge loop (Phase K, since 1.4.0)

- **AI article drafts with a human-only review queue**: gap candidates
  become cited draft articles (`[^N]` citations, honest refusals
  before any run row), review approves/rejects, and approved drafts
  publish through the real Docs API with a verify re-sync.
- **Weekly AI digests**: deterministic anomaly detection (2-sigma), fact
  tables from SQL, narrative from the Summarize role when routed —
  archived either way, searchable on the Reports Digest tab.
- **The Reports API behind honest capability detection**: 32 registry
  endpoints, one generic fetch job, a 403 → "your plan does not include
  the Reports API" banner instead of empty charts, and a cache keyed by
  report/range.
- **Happiness from webhook truth (P1, closes D11)**: the satisfaction
  webhook ingests over TCP end to end (signed, verified, persisted,
  fetch-by-id), and the Happiness tab renders CSAT from those rows —
  absent honestly means "none received", never "zero happened".

### Fixed

- `create_webhook` now reads the documented `Resource-Id` header on the
  201 answer (previously returned 0 for every created hook).
- Terminal job failures in the chat/report/workflow jobs carry the real
  explanation to the jobs table (the `job_id` threading defect class
  found and fixed while building the chat jobs).

## [1.4.0] — 2026-10-21

The "trust and truth" release: Phase R of the v2 blueprint completes
(every remaining defect in the audit register that gates trust is
closed), and the first two items of Phase A turn the AI from a stub
into a real, routed, measured system.

### Removed — honesty about the platform

- **The sync sweep no longer pretends Help Scout lists things it
  cannot.** The chats, attachments and ratings stages were silent
  no-ops or empty stubs: Help Scout exposes **no list endpoint** for
  Beacon chats (`GET /v2/chats/{id}` only) or ratings
  (`GET /v2/ratings/{id}` only) — both arrive through webhooks and are
  fetched by id. The dead sweep stages are gone (migration m052 drops
  their stale checkpoints), `list_ratings`/`list_beacon_chats` on the
  real provider now state that platform reality as errors instead of
  silently returning empty, and the misdesigned 30-second ratings
  poller is retired (ratings keep arriving through the satisfaction
  webhook path, which was always the real one). The Reports page says
  in one line where its rating counts come from and that Help Scout's
  own happiness reports need a Plus/Pro plan.

- **No simulated data anywhere, provably.** The `FakeAiProvider` and
  `NoopAiProvider` demo doubles (zero callers), the fabricated
  "Simulated attachment content…" download body, the dead simulated
  rating job handler, the legacy verified-draft and interaction-signal
  CRUD with no callers, and the stale boot comments are gone. A new
  **CI no-simulation gate** (`scripts/gate_no_simulation.py`, wired
  into both CI and the release workflow) fails the build if production
  code ever reintroduces simulated/fake/demo data markers — comments
  and test fixtures excluded, an explicit allowlist for the purge
  machinery itself.

### Security

- **OAuth tokens leave plaintext sqlite.** Access and refresh tokens
  now live in the AES-256-GCM encrypted envelope; the `oauth_tokens`
  row keeps metadata only (expiry, scope, grant times, revoked flag)
  and its token columns are permanently empty. Migration m053 seals
  pre-1.4.0 plaintext tokens on the first keyed boot and scrubs the
  columns; revocation and disconnect purge the envelope entirely. The
  connection status reads through the same envelope-backed reader, and
  a corrupt envelope surfaces as an error, never as "not connected".

### Added

- **Version transparency.** Settings → About & updates shows the
  running version against the latest published GitHub release, with a
  strictly user-initiated check (the app never phones home on its
  own), honest 404 messaging for a private/unreachable repository, and
  a semver-aware comparison.

- **Adaptive sync cadence + the freshness ring.** The fixed-interval
  poll is replaced: 30 s while the account is busy, backing off toward
  the configured ceiling when quiet, and an immediate poll after every
  send. `SYNC_INTERVAL_MINUTES` is finally consumed (as the ceiling
  fallback), the two divergent defaults are unified, and the header
  now carries a global freshness ring — "syncing…", "synced 12s ago",
  "never synced" — color-coded by age and clickable through to Sync
  Health. Every refresh control performs a real scoped fetch: the
  Dashboard, Reports, Customers and Organizations "Reload" buttons
  became real "Sync now" actions that report their outcome (a
  click during a running sync is answered, not swallowed).

- **The AI provider hub (Phase A begins).** Endpoints become a list —
  the default local LM Studio, an optional Ollama, and any number of
  OpenAI-compatible cloud endpoints (BYOK, keys in the encrypted
  envelope, off by default per the privacy decision). Every inference
  routes through one of five model roles (Embed / Classify / Summarize
  / Draft / Agent, blueprint Table 6); per-endpoint health probes
  replace guesswork; per-feature toggles plus a global kill switch
  live in AI Center; and a per-feature cost ledger aggregates tokens,
  latency and estimated spend per day from `ai_runs` (token usage now
  actually recorded from every chat call).

- **Triage-on-arrival goes live.** The 14-key attribute extraction now
  runs for real: deterministic signals always land (no model needed —
  urgency, question count, frustration, escalation, response style),
  the AI layer fills intent/product/feature/issue/customer goal when a
  Classify endpoint is routed, the AI Center Attributes tab and the
  `ai_attribute` automation conditions read live rows, and the inbox
  header shows intent/urgency/sentiment/topic chips with confidence —
  click to correct, and the override supersedes the machine row with
  source "human". Issue clustering generates real Issue Radar clusters
  (daily maintenance trigger plus a "Cluster now" button). Customer
  memory extraction runs on arrival, feeds a quarantine-filtered
  "know before you reply" briefing panel in the inbox, and rides the
  evidence pack into every analysis and draft prompt.

### Fixed

- The "sync interval" setting is now the honest "max quiet sync
  interval" with the adaptive behavior explained on hover.

## [1.3.0] — 2026-10-20

The "it actually does things" release. Replies, notes, status changes
and assignments now really reach Help Scout; the inbox streams
conversations in while the sync runs instead of freezing; every page
has working refresh; a zero-configuration Copilot panel reads the
conversation, finds the same issue in history and drafts an answer;
and the Help Center sync talks to the real Docs API (v1) instead of a
version that does not exist.

### Fixed

- **Replies, notes, status changes and assignments are now actually
  delivered to Help Scout.** Since the desktop port the composer was
  enqueue-only: rows landed in an `outbound_jobs` table that nothing
  ever dispatched, while the UI reported green success ("Reply queued
  as job #N"). A real dispatcher now claims each job on the 2-second
  worker tick, performs the provider call (with the `customer` object
  the Mailbox API requires, which was missing), records the attempt,
  retries with exponential backoff, pulls the remote truth back into
  the mirror, and reports `OutboundJobFinished` — success toast, or a
  red error toast plus a Diagnostics entry with the exact API error.
  Stuck "sending" rows recover at boot; migration m051 gives existing
  rows a 3-attempt budget.
- **Honest outcomes everywhere.** Rejections (eval mode, duplicates,
  "not connected") render in red instead of green success text, keep
  the typed composer text instead of wiping it, and the status line
  now shows the real delivery state per conversation: "sending to Help
  Scout…" → "delivered ✓" / "failed: <exact error>". Sending with no
  credentials is rejected up front with instructions instead of
  queuing into a provider that cannot deliver.
- **The open conversation survives sync events.** Every background
  event used to wipe the detail pane back to "Select a conversation"
  a frame after you sent something. Selection is preserved and the
  detail reloads.
- **"Sync in progress" no longer means a frozen screen.** The engine
  now emits per-resource and per-page `SyncProgress` events: Sync
  Health shows live "resource 3/22 · 1,204 records" and the inbox
  streams conversations in as they ingest. A periodic repaint
  heartbeat keeps status lines moving even without mouse input.
- **A crash can no longer strand the sync state machine.** Boot
  recovery resets a `sync_state` stranded in INITIALIZING/BACKFILLING
  by an unclean shutdown (which used to make the auto-sync timer skip
  itself forever), and the engine's running flag is now panic-safe
  (a panic mid-run used to answer every later trigger with "A sync is
  already running").
- **The initial sync no longer walks every conversation twice.** The
  "threads" resource previously repeated the full conversation walk
  (including thread fetches); it now only backfills conversations that
  came back thread-less. On a large account this halves the first
  sync.
- **Faster polling: the default sync interval drops from 5 minutes to
  1 minute.** Help Scout webhooks cannot reach a localhost desktop
  app (they need a public URL), so "real time" here means fast
  polling; existing installs on the old 5-minute default move to 1
  minute via migration m051.
- **Help Center sync now talks to the real Docs API.** The provider
  called `/v2/collections` — the Docs API only exists as v1, so every
  request 404'd and the KB never filled even with a valid key. The
  client now uses the v1 endpoints with the correct `{"items"}`
  envelopes, paginates collections/categories/articles, and fetches
  each article's full content (`GET /v1/articles/{id}` — v1 lists
  return refs without text). A missing Docs API key is surfaced as a
  banner with setup instructions instead of a silent zero.
- **AI jobs no longer look alive when they are dead.** A transport
  failure (LM Studio not running, wrong model name) used to leave
  `ai_runs` rows stuck at "running" — displayed with a green success
  badge. Runs are now marked failed, and "running" renders neutral.

### Added

- **Refresh everywhere.** "Sync now" on the Inbox header (a real
  incremental pull), per-conversation "refresh from Help Scout",
  "Sync Help Center now" on Knowledge, "Reload" on Dashboard,
  Reports, Customers and Organizations — all backed by the shared
  sync-action helper rather than re-reading a stale cache.
- **Reports auto-refresh.** The Reports page was missing from every
  invalidation map: after the first load it stayed frozen until a
  restart. It now refreshes on every sync/conversation event and has a
  Reload button.
- **Copilot panel in the conversation view — zero configuration.**
  Local, offline, deterministic: extractive summary of what the
  customer needs, open questions, intent/urgency/sentiment/escalation
  chips, the customer's history, **similar past issues** with
  resolution excerpts and match reasons, relevant Help Center
  articles, and an **evidence-grounded suggested reply** (built from
  the best past resolution and help articles — every line cites its
  source, nothing is hallucinated) that inserts into the composer with
  one click. With LM Studio configured, "Draft with LM Studio" runs
  the generative pass on top.
- **Live sync progress on Sync Health** (per-resource stage, running
  engine indicator) and a clearing action banner — the "started in
  background" message no longer lingers forever.
- **Outbound deliveries card on Diagnostics:** delivered / queued /
  sending / failed counts plus the exact error text of recent failed
  deliveries.

### Changed

- Migration m051 (schema v42): outbound retries get a budget, stuck
  "sending" rows re-queue, the 5-minute default poll moves to 1
  minute.
- The reply request now includes the `customer` object required by
  `POST /v2/conversations/{id}/reply`, and thread ids are read from
  the `Resource-Id` header (the 201 response body is empty).

## [1.2.0] — 2026-10-20

The "nothing fake" release. The demo dataset and its boot path are
gone entirely: a fresh install starts empty, credentials alone are
enough to connect and receive real data automatically, and every
error the app records is now visible on a dedicated Diagnostics page
instead of vanishing into stdout logs.

### Removed

- **The entire demo/placeholder dataset and every path that served
  it.** The simulated Help Scout account (fake customers,
  conversations, threads, ratings, knowledge, incidents — roughly
  1,500 lines of fixture content), the `new_demo()` provider, the
  demo boot mode, the `LOCAL_DEMO_MODE` override, the demo onboarding
  button, the simulated-activity demo tools on Sync Health, and the
  `xtask seed` command are all deleted. The app now boots in exactly
  two states: **Real** (credentials configured) or **Empty** (an
  inert provider that serves nothing and simulates nothing). Existing
  demo content in older databases is wiped by the new
  *Settings → Help Scout → Workspace data* reset (which also arms a
  fresh first sync), and migration m050 deletes the retired
  `demo_mode` / `demo_content_purged` settings rows.

### Fixed

- **Saved credentials never pulled any data.** Two compounding
  defects: (a) `access_token()` returned a bare 401 when no token
  row existed, so a user who saved their Client ID/Secret but never
  pressed a connect button got nothing — and no visible error; (b)
  the five-minute auto-sync timer treated `sync_state = NEW` (never
  synced) as "do nothing", and nothing in the production path ever
  started the initial sync — the only triggers were manual buttons
  on Onboarding/Sync Health. Now the client-credentials grant signs
  in automatically whenever credentials are stored (and re-logs in
  when a token expires without a refresh token), and a `NEW` state
  kicks off the initial sync immediately at boot: save credentials,
  restart, data arrives.
- **Errors were invisible.** Sync failures, rejected logins and
  webhook rejections only went to the terminal (or a DB table no
  page displayed). They are all recorded in the diagnostics event
  log now — see Added.

### Added

- **Diagnostics page** (System group): the persisted event log
  (`application_errors`, extended by migration m050 with an
  info/warn/error `level` column and a 500-row cap) with level
  filters, expandable details and a clear button, plus a sync-run
  report table (kind, state, records processed, errors). Writers:
  every failed sync resource (with the resource name and reason),
  run summaries, automatic client-credentials sign-ins and their
  failures, OAuth callback outcomes, unsigned-webhook rejections and
  automatic-sync failures.
- **Migration m050** (`m050_diagnostics_log`): the level column, a
  level-aware index, and removal of the retired demo settings rows.

### Changed

- *Settings → Help Scout → Demo data* became **Workspace data**: it
  now deletes all synced content (and any pre-1.2.0 demo leftovers),
  keeps credentials and configuration, and sets `sync_state = NEW`
  so the next start pulls a connected account fresh.
- Onboarding no longer offers demo mode; its status card counts
  saved credentials as "configured" (the 1.1.x check only saw
  stored tokens, missing the freshly-connected state).
- Unsigned webhook events with no configured secret are always
  rejected (the old demo-mode allowance died with demo mode).

## [1.1.4] — 2026-10-20

Hotfix for the two 1.1.3 features: user reports showed both the
demo-data purge and the Help Scout connect flow misbehaving on real
installs. A fresh end-to-end audit found four concrete defects — the
purge deleted rows but let the running session re-sync them minutes
later, and the connect flow dead-ended in two different ways before
the token exchange (which itself was verified correct against the
current Help Scout API).

### Fixed

- **Demo data reappeared after the purge.** Three re-seed paths
  survived the delete: (a) the purge kept `sync_state = LIVE` in the
  retained application settings while wiping the sync checkpoints, so
  the five-minute auto-sync timer saw "everything is new" and
  re-pulled the whole fake dataset from the still-running demo
  provider; (b) the 30-second ratings timer re-inserted fake ratings
  immediately (the upsert stored ratings whose conversation had just
  been deleted); (c) any restart rebuilt the demo provider whenever
  credentials were missing, so the purge message's own "restart
  SupportOS+" advice resurrected the data. All three are closed: the
  purge now exits demo mode atomically inside its transaction
  (`demo_mode` off, a `demo_content_purged` marker on, sync state back
  to `NEW` so even the still-running session stops auto-syncing), the
  ratings refresh skips ratings whose conversation is referenced but
  no longer mirrored, and boot picks the provider explicitly — real
  with credentials, **empty** (not demo) after a purge, demo
  otherwise. Re-enabling demo mode from the onboarding page
  deliberately clears the marker and brings the demo dataset back.
- **"Connect via OAuth" failed right after saving credentials.**
  Saving flipped the demo-mode setting immediately, so the connect
  button appeared in the same session — but the OAuth callback
  listener had started with the demo provider and answered every
  browser callback with "Demo mode is active - OAuth is not needed."
  The button now knows whether this session actually runs the real
  provider: before the restart it explains that a restart is required
  instead of offering a flow that cannot complete.
- **A busy callback port silently killed the OAuth flow.** Nothing
  verified the listener really bound its port (another program on
  3000 is the classic case) or that it is *our* listener. The connect
  button now probes `GET /healthz` and reports "listener not
  answering on port N" with concrete remedies; the settings page also
  shows the redirect URI that must be registered on the Help Scout
  custom app (`http://localhost:3000/oauth/callback` by default) —
  previously that requirement was documented nowhere in the app.
- **The callback fail page no longer lies.** With no real provider in
  the session it said "Demo mode is active" even when demo mode was
  off (empty post-purge session or credentials saved after boot); it
  now describes the actual situation.

### Added

- **Connect with client credentials** (Settings → Help Scout): no
  browser round-trip — verifies the stored client ID/secret against
  Help Scout and stores the token directly, reporting success or the
  friendly rejection message inside the app. Also the fastest way to
  test whether saved credentials work (the 1.1.3 loopback error page
  referenced this button; it did not exist until now).

## [1.1.3] — 2026-10-20

Two frequently-requested workflow features, both fully usable from the
interface — no environment variables, no shell, no data-directory
surgery.

### Added

- **Help Scout credentials can now be entered in the app**
  (Settings → Help Scout): client ID, client secret, webhook secret
  and Docs API key are stored in the encrypted secrets envelope
  (AES-GCM under the master key — the same envelope that already
  guards connection secrets; the plaintext never enters the
  database). Saving a configured client ID/secret pair turns demo
  mode off automatically, so the next launch boots the real provider.
  Per-field badges show where each value comes from — environment
  variables still win per field (CI, power users) — and "clear
  stored" removes the saved values without touching the connection.
  The "connect via OAuth" button now appears whenever credentials
  resolve from either source.
- **One-click demo-data purge** (Settings → Help Scout → Demo data):
  deletes every conversation, customer, thread, rating, knowledge
  document, incident, report and AI record — all demo-seeded or
  synced content — in one transaction, and resets the sync cursors
  and the vector store so the real account starts clean. Keeps
  credentials, application settings, business hours, automation
  rules, saved views and replies, connector configs and custom
  object types. The purge walks the live schema against a pinned
  KEEP allowlist (a test fails the build when a KEEP name goes
  stale), runs with foreign keys suspended like the boot migrations
  and commits only when `PRAGMA foreign_key_check` is clean — a
  failure rolls everything back. Two-step confirmation.

## [1.1.2] — 2026-10-20

Hotfix for the upgrade path from 0.2.x data. Migration 36
(`m045_threads_actor_model`, the `conversation_threads` table rebuild)
died with `UNIQUE constraint failed: ratings.id` on any database whose
foreign-key child tables already held rows — which is every real 0.2.x
database and none of the empty ones CI tests with. The database was
left untouched at schema version 35 (each migration is one
transaction), so installing 1.1.2 simply resumes and completes the
upgrade.

### Fixed

- **Migration 36 failed on real 0.2.x data** ("failed to open SQLite
  DB: migration 36 failed: UNIQUE constraint failed: ratings.id"):
  table-rebuild migrations captured the child rows of the rebuilt
  table in order to restore them afterwards, but the capture only
  *read* the rows — the restore then re-inserted rows that had never
  been removed, and the first non-empty child table (`ratings`)
  tripped its primary key.
- **Rebuild migrations no longer fight SQLite's live foreign-key
  machinery.** Enforcement is now suspended for the duration of each
  migration step: the drop-and-rename dance at the heart of every
  rebuild fires immediate cascade actions against rows that are about
  to come back under the rebuilt table, and SQLite's deferred-violation
  counter never forgets a violation that a rename has long since
  repaired. Integrity is enforced instead by an explicit
  `PRAGMA foreign_key_check` sweep inside each step's transaction — a
  step that would commit a dangling reference rolls back whole, which
  is a strictly stronger guarantee than before.
- **Dangling references are pruned explicitly.** Rebuild copies may
  drop rows (orphaned threads whose conversation no longer exists,
  merged conversations, ...); a breadth-first walk now deletes every
  row that references a missing row of the rebuilt table, recursively
  through the dependents, so no orphan survives to the check. The
  central fix covers every rebuild migration (`m045` threads, `m046`
  customers/attachments and friends, `m047` conversations).
- Regression coverage for the whole class: seeded 0.2.x-shaped
  fixtures (threads with `actor_id`, ratings and attachments as
  foreign-key children, customers without the `organization_id` FK)
  are driven through the `m045` rebuild and the `m046` customers
  rebuild, pinning id preservation, actor-column mapping, orphan
  cleanup and foreign-key-clean commits. Two interim fix designs were
  rejected by these tests: a capture-side delete (cascade-deleted
  every thread during the customers rebuild) and UPDATE-in-place
  restoration (the deferred-violation counter blocked the commit).

## [1.1.1] — 2026-10-20

Hotfix for 1.1.0's startup failure on real machines. The shipped binary
rendered with eframe's default `wgpu` backend, which needs a working
Vulkan driver or a GLES stack — neither is guaranteed outside CI, where
the GUI-launch tests install `mesa-vulkan-drivers` (software Vulkan).
On machines without them (VirtualBox/VMware VMs, NVIDIA with nouveau,
older Mesa, minimal desktops) the process died before opening a window,
and because the desktop entry discards stderr, it looked like "nothing
happened".

### Fixed

- **Startup failure on systems without Vulkan/GLES**: the shell now
  compiles in the GL-based `glow` renderer (already used by the CI
  screenshot harness) and makes it the default. `glow` opens wherever
  GLX or EGL desktop GL exists, including llvmpipe software GL on
  GPU-less machines. `SPP_RENDERER=wgpu` opts back into wgpu for
  systems where GL is the broken half instead; unrecognized values
  fall back to `glow` with a warning.
- **Startup failures are now findable**: fatal errors (instance lock,
  database, background workers, renderer/window setup) append to
  `logs/fatal.log` inside the data directory, and a panic hook records
  panics there too — including renderer and context-setup panics, the
  failure class that made 1.1.0 vanish silently. When `zenity` or
  `notify-send` is installed, the failure is also shown as a dialog.
- `.deb` now declares `libgles2` (wgpu's GL fallback `dlopen`s it);
  1.1.0 machines that had neither a Vulkan ICD nor `libGLESv2` lost
  their last fallback. The declared dependency set is otherwise
  unchanged.

## [1.1.0] — 2026-10-20

Interface refresh: the entire application now ships a shadcn/ui-inspired
design system. Presentation only — behavior, data model, on-disk layout
and the 0.2.x upgrade path are untouched.

### Changed

- **Complete visual redesign** on a new in-repo design system
  (`app-shell/src/design.rs`, zero new dependencies): zinc light and dark
  token sets (WCAG-AA contrast, unit-tested), a modern type scale, and a
  card / badge / chip / button / metric / table component family with
  status-tone color mapping replacing hard-coded colors.
- **Lucide-style icon set** — 42 stroke icons drawn with the egui painter
  (`app-shell/src/icons.rs`), mapped per page; no icon-font dependency.
- **Redesigned shell**: full-height grouped sidebar (Workspace /
  Customers & knowledge / Insights / Automation & AI / System) with brand
  block and command-palette trigger row; app header with search and theme
  toggle; sun/moon switch pinned at the sidebar bottom.
- **All 21 pages restyled**, plus the command palette, toasts and
  confirmation dialogs; dark mode is now a fully designed theme instead
  of the built-in palette swap.

### Fixed

- Page content no longer vanishes below the fold: every page scrolls
  vertically as a whole (the two-pane inbox scrolls its detail column).
- Uniform 32 px control heights for design-system buttons; palette and
  dialog open without fade-in ghosting; chart annotations no longer clip
  their card frame; long ISO timestamps no longer overflow chart cards;
  inbox preview/time collision fixed with compact time rendering;
  operations tiles re-spaced; duplicate hero empty states removed from
  the incidents page.

## [1.0.0] — 2026-10-20

First stable release. No functional or schema changes since 0.2.0 — this
release completes the product identity and locks in the upgrade path.

### Changed

- **Completed the SupportOS-Plus rename.** The installed command is now
  `supportos-plus` (was `supportos-plusplus`), matching the Debian package
  name: `apt install supportos-plus` now provides the `supportos-plus`
  command. Internal crates are renamed accordingly
  (`supportos-plus-{core,catalog,app-shell,xtask}`).
- **Data directory moved** to `$XDG_DATA_HOME/supportos-plus` (was
  `.../supportos-plusplus`); the database file inside is now
  `supportos-plus.db` (was `supportos-plusplus.db`).

### Added

- **Automatic, one-time data migration from the 0.2.x layout** on first
  launch: the whole legacy directory (database, `secrets.key`, vector
  store, backups) is moved with a single atomic `rename(2)` and the
  database file is renamed inside it. No-op on fresh installs, repeat
  runs, and `SPP_DATA_DIR` overrides; never overwrites existing data.
  Downgrading to 0.2.x afterwards is not supported.
- This changelog.

### Fixed

- CI and release-pipeline references now use the renamed crates and
  binary paths throughout, and the release verification suite gained a
  dedicated upgrade test: a seeded 0.2.x data directory must migrate
  in place (database, key material and vector store preserved, legacy
  directory consumed) before the package is publishable.

## [0.2.0] — 2026-10-19

First install-ready release: Linux `.deb` + `AppImage`, built and
verified end-to-end by the tag-triggered release pipeline.

### Added

- Full offline-first support-desk console: unified inbox, customers,
  knowledge base, docs, reports and settings pages over an embedded
  SQLite store with all boot migrations; zero external services.
- Local-only integrations: Help Scout sync/webhooks/OAuth via a
  loopback-only listener; LM Studio (OpenAI-compatible) chat and
  embeddings; encrypted secret envelope (`aes-gcm` + `scrypt`); semantic
  search over knowledge/docs/conversations via an embedded
  `sqlite-vec` vector store.
- Landlock + seccomp sandbox around untrusted PDF/ZIP parsing
  (release builds ship it enabled).
- Packaging: type-2 AppImage (self-contained incl. the X11 keyboard
  stack) and a `.deb` declaring the full X11/GL/Wayland client-library
  dependency set for APT auto-resolution; desktop entry, hicolor icons,
  first-run self-initialization, single-instance lock.
- CI: fmt + clippy (`-D warnings`) + tests + cargo-deny on every push,
  plus a package job that builds and smoke-boots both formats.

[1.13.12]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.12
[1.13.11]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.11
[1.13.10]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.10
[1.13.9]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.9
[1.13.8]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.8
[1.13.7]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.7
[1.13.6]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.6
[1.13.5]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.5
[1.13.4]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.4
[1.13.3]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.3
[1.13.2]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.2
[1.13.1]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.1
[1.13.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.13.0
[1.12.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.12.0
[1.11.2]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.11.2
[1.11.1]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.11.1
[1.11.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.11.0
[1.10.2]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.10.2
[1.10.1]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.10.1
[1.10.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.10.0
[1.9.8]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.9.8
[1.9.7]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.9.7
[1.9.6]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.9.6
[1.9.5]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.9.5
[1.9.4]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.9.4
[1.9.3]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.9.3
[1.9.2]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.9.2
[1.9.1]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.9.1
[1.9.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.9.0
[1.8.3]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.8.3
[1.8.2]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.8.2
[1.8.1]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.8.1
[1.8.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.8.0
[1.7.3]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.7.3
[1.7.2]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.7.2
[1.7.1]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.7.1
[1.7.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.7.0
[1.4.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.4.0
[1.3.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.3.0
[1.2.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.2.0
[1.1.4]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.1.4
[1.1.3]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.1.3
[1.1.2]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.1.2
[1.1.1]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.1.1
[1.1.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.1.0
[1.0.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v1.0.0
[0.2.0]: https://github.com/kimpearce888/SupportOS-Plus/releases/tag/v0.2.0
