<div align="center">

<img src="docs/assets/img/icon-256.png" width="96" alt="SupportOS+ logo — a violet shield with a plus sign" />

# SupportOS+

**The local-first help desk for Linux.**

*Your Help Scout workspace, mirrored to your machine — with hybrid search, an optional AI copilot, SLA tracking, automation and outreach. No server, no account, no telemetry pipeline: your support data lives in one SQLite file you own.*

[![Release](https://img.shields.io/badge/release-v1.13.12-7c3aed)](https://github.com/kimpearce888/SupportOS-Plus/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-3b82f6)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.99-000000?logo=rust)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/platform-Linux%20x86__64%20%7C%20arm64-16a34a)](#install)
[![glibc](https://img.shields.io/badge/glibc-2.35%2B-eab308)](#install)
[![Tests](https://img.shields.io/badge/tests-verified%20in%20CI-059669)](https://github.com/kimpearce888/SupportOS-Plus/actions)

[Download](#install) · [Features](#features) · [How it works](#how-it-works) · [FAQ](#faq) · [Website](https://kimpearce888.github.io/SupportOS-Plus/)

</div>

---

## Why SupportOS+

Most help-desk tooling keeps every conversation, metric and AI analysis on someone else's server, behind a per-seat subscription. That creates three problems:

1. **You lose custody of your data.** Answers to "what did we promise this customer last March?" depend on someone else's uptime, export formats and pricing.
2. **AI on your tickets means tickets on someone's AI.** Routing customer conversations through a hosted model is a compliance conversation you never wanted to have.
3. **Day-to-day operations live in spreadsheets.** SLA breaches, agent workload, recurring issues and follow-up campaigns get tracked by hand.

SupportOS+ is a native Linux desktop application that solves this differently:

- **Local-first.** Your Help Scout conversations are mirrored into a local SQLite database. Search, reports and dashboards work offline; nothing is sent anywhere you have not configured yourself.
- **Bring your own AI.** The AI layer is optional and points at endpoints *you* choose — a locally running LM Studio instance or any OpenAI-compatible API. One click disables every AI feature at once.
- **Operations built in.** SLA schedules per mailbox, agent workload and capacity, automation rules with human approval for write actions, issue clustering, incident workspaces and outreach campaigns — all computed locally.
- **Install and go.** A signed-off `.deb` (Ubuntu 22.04 LTS+, Debian 12+, x86_64 and arm64) or a self-contained AppImage. First launch initializes the database, onboarding walks you through connecting Help Scout — no terminal, no compiler, no Docker.

## Features

Everything below is implemented and exercised by the test suite — nothing on this list is a roadmap item.

### Help desk core

- **Inbox** — conversation list with views (All, Active, Pending, Closed), search and filters; a reader with status, priority, state, tags, snooze and satisfaction ratings; a Reply/Note composer with saved replies, Ctrl-Enter send and rich-text formatting.
- **Live chats** — Beacon chat conversations mirrored and listed while open, with an end-chat action and an archive of ended chats.
- **Customers & organizations** — customer records with timeline and history, organizations with domains, members and conversation counts.
- **Knowledge base** — Markdown documents organized in collections and sources; file import (PDF, DOCX, CSV, JSON); chunking for semantic search; freshness tracking with review/verify marks; a Help Center view; AI-drafted articles from knowledge gaps that wait for human approval.
- **Global search** — hybrid search across tickets, customers and knowledge: keyword tokenization fused with vector similarity using reciprocal rank fusion, with filters and result export.

### Operations

- **Dashboard** — new/active/pending/closed, unassigned, 7-day-stale backlog, replies sent, first-response and resolution averages, rating counts, new-conversations-per-day chart, breakdowns by mailbox, tag, channel, team and agent — with range and channel filters. Every card labels its source (Help Scout / local / AI-derived).
- **SLA** — per-mailbox schedules with business hours and timezones, first-response targets, SLA reports (duration and waiting stats) and breach alerts surfaced in Operations.
- **Operations** — the triage surface: unassigned active conversations, conversations at risk of breaching SLA, automation approvals, background jobs that exhausted retries, AI escalations, campaign activity, plus a workload tab with a configurable capacity model and suggested assignees.
- **Reports** — metrics across conversations and happiness, an Insights tab with anomaly detection, knowledge-gap digests, a report builder and saved reports; SLA tab; data fetchable from Help Scout or computed locally.
- **Issue Radar** — AI-derived alerts from local conversation data, automatic clustering of related conversations ("Cluster now"), known issues with linked conversations and refreshed counts, and knowledge-gap detection.
- **Incidents** — incident workspaces with affected customers, linked conversations, releases, notes and events.

### Automation & outreach

- **Automation rules** — triggers and actions, optional approval for write actions (rules can run read-only automatically while write actions queue for human approval), enable/disable, an approval queue in Operations.
- **Outreach** — customer segments with criteria-based evaluation and live previews, campaigns with queue, pause, resume, retry-failed and cancel-remaining controls, per-campaign reports, and a do-not-contact list respected by every campaign.
- **Notifications** — mentions (@-popups in the composer), ratings, job failures and campaign events, with mark-read/unread and deep links into the relevant page.

### AI layer (optional, local by default)

- **AI Center** — manage endpoints (LM Studio or any OpenAI-compatible API), assign models to roles (chat, embedding, analysis), tune concurrency, watch usage analytics (analysis success rate, draft edit rate) and run golden-set evaluations.
- **Inbox Copilot** — a dockable panel per conversation: signals (topic, urgency), a summary of the thread, past-conversation recall, similar-conversation lookup and AI-drafted replies you approve before sending; automatic draft replies and automatic internal notes can be enabled per preference.
- **Conversation analysis** — automatic analysis with structured attribute extraction, related-article suggestions and customer-history context, all stored locally with evidence links.
- **AI tools** — a catalog of read-only tools the model can call (conversation context, customer timeline and memory, similar conversations, issue clusters, knowledge gaps, graph neighbors, support metrics, friction reports), each with permissioning; connectors can be marked "Allow AI" to let tools query them.
- **Interaction engine** — per-customer behavior baselines, friction flags, communication preferences and human overrides that shape the suggested approach.
- **Kill switches** — one confirmation disables every AI feature and endpoint call; AI evaluation mode lets you test models against a golden set before trusting them.

### Safety, privacy and data ownership

- **One database you own.** All state lives under `~/.local/share/supportos-plus/` (SQLite + vector index). No cloud storage, no telemetry pipeline, no account. The only network traffic is what you configure: Help Scout sync, your AI endpoints, and the optional update check.
- **Sealed credentials.** Help Scout OAuth tokens, refresh tokens and API keys are encrypted at rest with AES-256-GCM (key file `secrets.key`, mode 0600, ciphertext bound to its purpose via associated data, atomic staged writes); private directories are 0700.
- **Sandboxed document parsing.** PDF/DOCX/CSV/JSON imports parse inside a Linux Landlock + seccomp sandbox (compute-only syscall allow-list, filesystem restricted to the data directory), so a hostile file cannot read your home directory.
- **Backups and export.** One-click backups with restore, full JSON export and conversations CSV export; a data-retention horizon; uninstalling the package never deletes your data.
- **Audit trail.** A diagnostics page records every background event, outbound delivery and error with filters, and an audit log tracks sensitive actions.
- **Single-instance lock and crash reporting.** A second launch cannot corrupt the database; a panic hook writes a diagnostic report to disk instead of dying silently.

## Screenshots

Real renders of the application (captured by the automated UI snapshot suite):

| Dashboard | Inbox with AI Copilot |
| --- | --- |
| ![Dashboard: metric cards, new conversations per day chart, issue radar, mailbox/tag/channel breakdowns](docs/assets/img/dashboard.png) | ![Inbox: conversation reader with status, priority, tags, snooze, ratings, composer with AI Draft and the Copilot signals/summary/suggested-reply panel](docs/assets/img/inbox-copilot.png) |

| AI Center | Knowledge |
| --- | --- |
| ![AI Center: endpoints, models per role, usage analytics, golden-set evals, kill switches](docs/assets/img/ai-center.png) | ![Knowledge: documents, collections, sources, freshness and the Help Center](docs/assets/img/knowledge.png) |

## Install

**Requirements:** Linux with glibc 2.35+ (Ubuntu 22.04 LTS, Debian 12 or newer), x86_64 (amd64) or arm64 (aarch64), a desktop session (X11 or Wayland) with Mesa or any GPU driver, about 200 MB of disk. No development tools, no Docker, no manual dependency hunting.

**Version 1.13.12** — built and verified by CI; the exact source commit is recorded in [BUILD-INFO.txt](https://github.com/kimpearce888/SupportOS-Plus/releases/download/v1.13.12/BUILD-INFO.txt); checksums: [SHA256SUMS.txt](https://github.com/kimpearce888/SupportOS-Plus/releases/download/v1.13.12/SHA256SUMS.txt)

### .deb (Ubuntu 22.04 LTS+, Debian 12+) — recommended

`sudo apt install ./…` resolves every declared dependency automatically — no manual package chasing.

```sh
# x86_64 (amd64)
curl -fsSLO https://github.com/kimpearce888/SupportOS-Plus/releases/download/v1.13.12/supportos-plus_1.13.12_amd64.deb
sudo apt install ./supportos-plus_1.13.12_amd64.deb

# arm64 (aarch64)
curl -fsSLO https://github.com/kimpearce888/SupportOS-Plus/releases/download/v1.13.12/supportos-plus_1.13.12_arm64.deb
sudo apt install ./supportos-plus_1.13.12_arm64.deb
```

Launch **SupportOS+** from your desktop application menu, or run `supportos-plus`.

### AppImage (any modern desktop, no installation)

```sh
# x86_64
chmod +x SupportOS-Plus-1.13.12-x86_64.AppImage && ./SupportOS-Plus-1.13.12-x86_64.AppImage
# arm64
chmod +x SupportOS-Plus-1.13.12-aarch64.AppImage && ./SupportOS-Plus-1.13.12-aarch64.AppImage
```

Runs self-contained; it bundles everything except your display server and GL/Vulkan driver. Use AppImageLauncher for menu integration or just execute it.

### Verify a download

```sh
sha256sum -c SHA256SUMS.txt
```

### First launch

The app initializes `~/.local/share/supportos-plus/` on its own (SQLite database, sealed-key store, vector index), then shows a setup checklist: connect Help Scout (OAuth with a local loopback callback, plus your Docs API key) and run the initial sync. Until then, every screen works on local data. Upgrading from a pre-1.0 **0.2.x** install? Your data directory migrates in place on first launch — nothing to do manually.

### Upgrade & uninstall

```sh
sudo apt install ./supportos-plus_<newer>_amd64.deb   # upgrade in place
sudo apt remove supportos-plus                       # uninstall (user data is kept)
sudo apt purge supportos-plus                        # remove package + dpkg record
```

## Build from source

```sh
git clone https://github.com/kimpearce888/SupportOS-Plus.git
cd SupportOS-Plus
cargo build --locked --release -p supportos-plus-app-shell --features supportos-plus-core/sandbox
```

The pinned toolchain is declared in `rust-toolchain.toml` (Rust 1.99.1, edition 2024). The `sandbox` feature enables the Landlock/seccomp document-parsing sandbox and is Linux-only by design. Headless boot verification: `SPP_SMOKE=1 ./target/release/supportos-plus` constructs the shell, renders every page and exits non-zero on any failure. Packaging (`cargo xtask deb|package`), formatting, clippy `-D warnings`, the workspace test suite and the full multi-distro release pipeline live in [`.github/workflows/release.yml`](.github/workflows/release.yml).

## How it works

SupportOS+ is a single Rust workspace of four crates:

| Crate | Role |
| --- | --- |
| `app-shell` | The egui desktop application: 23 pages, theming (light/dark), command palette, toasts, confirm dialogs, renderer choice (`glow` by default, `wgpu` via `SPP_RENDERER=wgpu`) |
| `core` | Domain logic: Help Scout provider + sync engine, local mirror, search and vector index, AI layer, automation, SLA, outreach, crypto, sandbox |
| `catalog` | The AI tool catalog and its typed surface |
| `xtask` | Build automation: policy gates, packaging (.deb, AppImage), budgets, health checks |

Boot chain on every start: migrate legacy data directory → acquire the single-instance lock → open SQLite and apply all migrations → build boot services (real Help Scout provider when credentials resolve, otherwise a fully functional empty mode) → start the vector index, background workers (job loop, adaptive auto-sync, maintenance, stale-job sweep, notification/customer-event/intelligence sweeps, connector refresh) and the OAuth/webhook loopback listener → render the shell. Pages invalidate reactively off a central event bus, so every view stays fresh during long syncs.

Help Scout stays the system of record for conversation history: the sync engine performs checkpointed initial and incremental syncs with cancel support, the mirror serves reads locally, and writes (replies, notes, status changes) go out through a retry-budgeted outbound job queue with an inbound webhook endpoint for push updates.

## Configuration & data

| What | Where / how |
| --- | --- |
| Data directory | `~/.local/share/supportos-plus/` (honors `XDG_DATA_HOME`) |
| Database | `supportos-plus.db` (bundled SQLite — no server process) |
| Key store | `secrets.key` — AES-256-GCM key, created 0600, never overwritten |
| Vector index | `vectors/` — toggleable in Settings → Semantic search, rebuildable |
| Renderer | `SPP_RENDERER=glow` (default) or `wgpu` |
| Smoke test | `SPP_SMOKE=1` — headless boot-chain + every-page render check |
| OAuth port | `SPP_LOOPBACK_PORT` — override the loopback listener port |
| Log level | Settings → Log level (structured JSON logging) |
| AI kill switch | Settings → AI enabled (single switch, confirm-protected) |

## FAQ

**Does SupportOS+ need Help Scout?**
No. It boots in a fully functional empty mode — dashboards, knowledge base, custom objects, automation and every tool work on local data. Connecting Help Scout adds conversation mirroring, live chats, webhooks and outbound writes.

**Does it phone home?**
No telemetry, no account, no hosted component. Network use is limited to what you configure: Help Scout API sync, your own AI endpoints, and an explicit "Check for Updates" action that queries GitHub releases.

**Where is my data, and what format?**
In one directory you own: `~/.local/share/supportos-plus/` — a standard SQLite database file (readable by any SQLite client), the vector index, and sealed credentials. JSON and CSV export are built in.

**Which AI providers work?**
Any OpenAI-compatible endpoint, including a locally running LM Studio instance — set base URL, API key (optional) and model per role. Analysis runs through the same role assignment, and a golden-set evaluation mode lets you score a model before enabling it.

**Is my customers' data sent to an AI?**
Only if you enable the AI layer and choose an endpoint. Point the roles at LM Studio on localhost and nothing leaves the machine. Kill switches disable every AI feature at once, and AI tools are read-only with per-tool permissioning.

**What does "local-first" mean for a team?**
SupportOS+ is a workstation tool: one database per machine, no shared server to run. Use it for personal support work, evaluation, data custody and analysis alongside your shared help desk.

**How is this different from web help desks (FreeScout, Zammad…)?**
Those are self-hosted servers you operate. SupportOS+ is a native desktop application: nothing to deploy, nothing to patch on the server side, full offline capability, and a GUI that starts from your application menu.

**Which architectures and distros are supported?**
x86_64 (amd64) and arm64 (aarch64). The `.deb` targets Ubuntu 22.04 LTS / 24.04 LTS and Debian 12+ (glibc 2.35 baseline, verified by installing on all three in CI); the AppImage runs on any modern desktop with the same baseline.

**I upgraded from the old 0.2.x app. Where did my data go?**
It moved. On first launch the app renames the legacy `supportos-plusplus` directory to `supportos-plus` in place — database, keys and vector store included.

## Project

- **Production readiness:** [docs/PRODUCTION_READINESS.md](docs/PRODUCTION_READINESS.md) — the closed checklist, known limitations, and three commands that re-prove it
- **User manual:** [docs/USER_MANUAL.md](docs/USER_MANUAL.md)
- **Changelog:** [CHANGELOG.md](CHANGELOG.md)
- **Security policy:** [SECURITY.md](SECURITY.md) · **Contributing:** [CONTRIBUTING.md](CONTRIBUTING.md) · **Code of conduct:** [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)
- **Releases:** [github.com/kimpearce888/SupportOS-Plus/releases](https://github.com/kimpearce888/SupportOS-Plus/releases)
- **Landing page:** [kimpearce888.github.io/SupportOS-Plus](https://kimpearce888.github.io/SupportOS-Plus/)

## License

MIT — see [LICENSE](LICENSE). Built with Rust, egui, SQLite (bundled), rusqlite, AES-256-GCM, Landlock and seccomp.
