# Production readiness — SupportOS+

SupportOS+ 1.13.12 is production ready. This document is the closed
definition of that claim: every readiness criterion is enumerated, every
criterion has evidence, and the whole stack can be re-proven from a clean
machine with the commands in "Re-prove it yourself". Anything that shows
up from here on is new scope — a bug, a feature, a dependency advisory —
not a hidden readiness gap.

The product is a local-first Linux desktop help-desk client (Rust + egui +
SQLite) that syncs with a Help Scout tenant over its documented API. The
readiness bar below is written for that kind of product: packaged
artifacts users install, a local database they own, credentials it must
never leak, and an upgrade path that must not lose data.

## 1. Source gates — every push, before anything ships

| Gate | Enforces | Evidence |
|---|---|---|
| No-simulation gate | Production code must not fabricate data (demo/fake/simulation markers are scanned and allowlisted with justifications only) | `crates/xtask/src/gate.rs`, step in `ci.yml` and `release.yml` |
| Unwrap policy | 0 `unwrap` in production code, panic-family count 0, expects allowlisted | `crates/xtask/src/unwrap_policy.rs` — current run: production unwrap 0 / expect 1 allowed / panic-family 0 |
| Complexity budgets | Function length and discarded-result budgets | `crates/xtask/src/budgets.rs` |
| rustfmt + clippy | `cargo fmt --check`; `clippy --workspace --all-targets -- -D warnings`, repeated with the `sandbox` feature | `ci.yml` |
| Zero-comment policy | No comments in shipped Rust code (tests included); enforced by `strip-comments --check` | `crates/xtask/src/strip.rs` |
| Icon consistency | png/ico/icns icon sets structurally consistent | `cargo run -p supportos-plus-xtask -- verify-icons` |

All gates run in CI on every push to `main`, on every PR, and again
inside the release pipeline before any artifact is built.

## 2. Dependencies and security

- **cargo-deny** (pinned 0.22.3, SHA-256-pinned download in CI): advisories,
  licenses, bans, sources — `--all-features`, all audited targets. This caught
  and drove the ammonia 4.2.9 upgrade for RUSTSEC-2026-0756 (commit `4038b5c`).
- **CodeQL** on every push/PR plus a weekly scheduled scan (actions + rust).
- **Dependabot** (`dependabot.yml`): weekly grouped cargo + github-actions
  updates; a dedicated auto-merge workflow squashes minor/patch bumps only
  after every required check passes, and semver-major bumps always go to a
  human (`dependabot-auto-merge.yml`).
- **Repo security settings**: secret scanning enabled, push protection
  enabled, Dependabot security updates enabled, private vulnerability
  reporting available on the Security tab (documented in `SECURITY.md`
  with a fallback contact path).

## 3. Test layers

1. **Workspace tests** (`cargo test --locked --workspace`) on every push,
   plus the Landlock/seccomp parse-sandbox feature tests for core.
2. **UI snapshot lock**: kittest suites render every page under wgpu/Vulkan
   in CI and diff against committed snapshots (drift fails the build).
3. **End-to-end workflow suite** (`crates/app-shell/tests/e2e_full_workflow.rs`):
   scripted first-run, credential setup through the real envelope-encryption
   path, live sync against an in-process Help Scout mock, destructive
   controls in ordered phases with dialog handling, error gate (zero
   error-level application errors at exit), and an idle-account quiet-mode
   verification.
4. **Measured control-coverage ledger**: the suite records every interactive
   control the accessibility tree exposes — **638 controls across the
   pages**; **467 exercised directly**; the remaining **171 listed by name
   with the reason** each was not exercised; **zero unexplained**.
   Evidence: `docs/e2e/2027-01-01-v1.13.12/control-coverage.txt` and
   `report.md`.
5. **Windows**: `cargo check --workspace --all-targets` compiles every
   target on windows-2025 each push (see "Known limitations" for the
   packaging caveat).

## 4. Product-level verification — the published artifacts, not just source

Recorded 2027-01-01 and re-proven 2027-01-02 in a rebuilt sandbox
(`docs/e2e/2027-01-01-v1.13.12/product-binary/`):

- All four release assets (`SHA256SUMS.txt`) checksum-verified after a
  fresh download.
- **Headless smoke** (`SPP_SMOKE=1`) on the extracted AppImage and on the
  `.deb` payload: 69 migrations to schema version 60, boot services built,
  adaptive auto-sync armed, automatic backup created, loopback listener
  bound, 24 pages rendered (4,379 shapes), exit 0.
- **Real sync end-to-end from the packaged binary** (2027-01-01 pass): the
  release binary ran in a real X11 window against a standalone local Help
  Scout mock (`scripts/prod_mock_server.py`), credentials seeded through
  the product's own envelope-encryption path
  (`crates/app-shell/tests/prod_e2e_seed.rs`). First sync 30 s after boot:
  19/19 resources, 32 records, 0 errors, state LIVE; cadence backed off
  30 s → 60 s as the account went quiet; 98 HTTP calls recorded from the
  packaged binary, including the client-credentials token exchange.
- **Real window evidence**: dashboard screenshot shows v1.13.12, sync
  recency, and metrics exactly matching the fixture data
  (`product-binary/prod-shot1.png`, `prod-shot2.png`).
- **Upgrade paths**: databases created by the v1.13.8 and v1.13.11 release
  binaries open in v1.13.12 with all pages rendering and user data intact.
- **Manual-vs-artifact audit**: `.deb` layout and every install/data-folder
  claim in `docs/USER_MANUAL.md` sections 3 and 7 verified against the
  artifacts.

### The 2027-01-02 rebuilt-sandbox re-proof

This machine was fully recycled (empty toolchain, no build artifacts) and
the whole stack was re-proven from zero:

1. `scripts/bootstrap_env.sh` restored rust 1.99.1, gh, cargo-deny 0.22.3
   and the lavapipe Vulkan driver from pinned sources.
2. `scripts/verify_ci_local.sh` replicated every `ci.yml` step locally:
   no-simulation gate, unwrap policy, complexity budgets, rustfmt,
   verify-icons, zero-comment policy, workspace clippy, the workspace test
   suite (**1,045 tests across 39 suites, 0 failures**), the
   sandbox-feature clippy and tests, and cargo-deny — all green.
3. The Vulkan-rendered kittest suites passed standalone — **530 tests
   across 32 targets, including the 638-control end-to-end workflow —
   exit 0** (they needed a re-run after the sandbox's /tmp was cleaned
   mid-session and wiped the lavapipe driver; the failure was
   `No adapter found`, an environment loss, not a product defect —
   re-running `bootstrap_env.sh` restored it, idempotently).
4. The freshly downloaded v1.13.12 AppImage and `.deb` payload both
   smoke-tested clean (checksums verified 4/4 first).

## 5. Release engineering

`release.yml` (tag push or manual dispatch):

1. Builds on **ubuntu:22.04 containers** (glibc 2.35 baseline) for
   x86_64 and arm64 — only after the source gates and full test suite pass.
2. `verify-deb`: APT-installs the package on clean **ubuntu:22.04,
   ubuntu:24.04 and debian:12** containers on both architectures;
   dependency resolution, `desktop-file-validate`, boot-chain smoke, a
   **0.2.x → 1.x in-place data-directory migration**, GUI launch under
   Xvfb with declared dependencies only, reinstall, uninstall that keeps
   user data, and purge.
3. `verify-appimage`: checksum + smoke + GUI launch under Xvfb, both
   architectures.
4. Publish job: verifies each artifact's `BUILD-INFO.txt` against the
   exact source commit and version, re-downloads **every published asset**
   and checksums it live, generates **SLSA build-provenance attestations**
   for both binaries and both packages.
5. Git tags exist for every release (`v1.13.0` … `v1.13.12`); release notes
   embed the matching `CHANGELOG.md` section.

## 6. Data safety

- 69 migrations to schema version 60; forward migrations only, tested
  against databases created by real prior release binaries.
- Automatic backup on every boot into the data folder's `backups/`;
  `xtask backup|restore|healthcheck` for manual operations.
- Single-instance lock; secrets sealed with AES-256-GCM envelope
  encryption (`secrets.key`); parse sandbox (Landlock + seccomp) around
  pdf/docx parsing.
- Uninstall keeps user data (CI-verified); data folder documented in the
  user manual.

## 7. Operations, docs and support

- `docs/USER_MANUAL.md`: 14 plain-language sections, install through
  troubleshooting and environment variables.
- README with exact install/verify/upgrade commands matching the release
  assets; `CHANGELOG.md` per release; `SECURITY.md` (private reporting +
  7-day acknowledgment); `CONTRIBUTING.md`; `CODEOWNERS`;
  `pull_request_template.md`; bug-report issue template.
- GitHub Pages landing page live (`kimpearce888.github.io/SupportOS-Plus`).
- Weekly maintenance workflow: workspace coverage via cargo-llvm-cov and
  the ignored benchmark suite, artifacts uploaded each Monday.

## 8. Known limitations (explicit, not hidden)

- **Windows** compiles on every push but has no installer/packaging story.
- **macOS** is not a supported target.
- The **arm64** artifacts are built, smoked, deb-installed and GUI-launched
  in CI; this sandbox's hands-on product-binary pass exercised the x86_64
  artifacts only.
- The packaged binary's real-HTTP path was proven against a **shape-faithful
  local Help Scout mock**, not a production Help Scout tenant — live tenant
  credentials never enter CI by design.
- The `v1.13.11` git tag points one commit after the release commit (both
  carry version 1.13.11); the tag is left untouched because moving a
  published tag is worse provenance than the offset.

## 9. Re-prove it yourself — three commands, any clean Linux box

```sh
# 1. Rebuild the toolchain from pinned versions (no root needed)
GH_TOKEN=<token> scripts/bootstrap_env.sh

# 2. Replicate every ci.yml step locally; stops at the first red step
scripts/verify_ci_local.sh
```

On a recycled sandbox, `scripts/bootstrap_env.sh` is idempotent — if the
rendered suites report `No adapter found` mid-session, re-run it; the
lavapipe driver lives under /tmp, which some sandboxes clean periodically.

```sh
# 3. Prove the product, not the source
gh release download v1.13.12 -p SupportOS-Plus-1.13.12-x86_64.AppImage \
  -p SHA256SUMS.txt && chmod +x SupportOS-Plus-1.13.12-x86_64.AppImage
sha256sum -c SHA256SUMS.txt
APPIMAGE_EXTRACT_AND_RUN=1 SPP_SMOKE=1 ./SupportOS-Plus-1.13.12-x86_64.AppImage
```

## 10. What reopens the loop

A failing gate, a failed release verification, a new advisory that
cargo-deny flags, or a user-reported defect — each is a scoped fix with a
test, not a readiness gap. The criteria above stay closed unless the
product's shape changes (new platform, new data format, new distribution
channel), and when that happens the change gets a new criterion in this
document first, then the work.
