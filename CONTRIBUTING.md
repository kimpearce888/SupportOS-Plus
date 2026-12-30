# Contributing to SupportOS+

SupportOS+ is a Cargo workspace written in Rust. This page explains how to
build the application, which checks a change has to pass, and the policies
those checks enforce. CI runs exactly the commands listed here, so running
them locally first saves a round trip.

Security problems are not reported through issues or pull requests: see
[SECURITY.md](SECURITY.md).

## Building

The toolchain is pinned in `rust-toolchain.toml` (Rust 1.99.1 with rustfmt,
clippy and rust-analyzer); `rustup` installs it on the first `cargo` command.

```sh
cargo xtask dev       # build and start the application
cargo xtask lint      # fmt check and clippy, as CI runs them
cargo test            # the unit and integration tests
```

`cargo xtask` is an alias for `cargo run --locked -p supportos-plus-xtask --`,
defined in `.cargo/config.toml`. The other subcommands are listed in the
README, in the table under *What's inside*.

The `sandbox` feature (Landlock and seccomp around pdf and docx parsing) is on
by default and needs Linux. The application can be built without it with
`--no-default-features`; such a build logs a warning the first time it parses a
document.

## Checks that CI runs

Run these from the repository root before you push. All of them must pass.

```sh
cargo fmt --all --check
cargo run --locked -p supportos-plus-xtask -- gate
cargo run --locked -p supportos-plus-xtask -- unwrap-policy
cargo run --locked -p supportos-plus-xtask -- budgets
cargo run --locked -p supportos-plus-xtask -- verify-icons
cargo run --locked -p supportos-plus-xtask -- strip-comments --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo clippy --locked -p supportos-plus-core --all-targets --features sandbox -- -D warnings
cargo test --locked -p supportos-plus-core --features sandbox
cargo deny --all-features check advisories licenses bans sources
```

The last command needs cargo-deny 0.22.3 (`cargo install cargo-deny --version
0.22.3 --locked`). CI also builds the AppImage and the `.deb` package and runs
the interface snapshot tests; both need libraries that are listed in the
workflow file, `.github/workflows/ci.yml`.

## The policies

### No fabricated behaviour

The application must work against an empty database and real services. It
must not contain simulated, fake or demo data paths, and it must say so when a
feature is unavailable (for example when no Help Scout account is connected).
The `gate` command enforces this by scanning the production code for the
markers `simulated`, `fake` and `demo`. A line that is an honest historical
reference or removal machinery can be added to the allowlist in
`crates/xtask/src/gate.rs`, with a written justification.

### No unwraps in production code

Production code does not call `unwrap`, `expect`, `panic!`, `unreachable!` or
`todo!`. Return the error to the caller, or — when the operation is a
best-effort side effect that must not block the user — log it:

```rust
spp_core::log_failure(result, "what was being done");
```

This writes a warning to the `spp_core::best_effort` log target when `result`
is an `Err` and does nothing otherwise. Test code may unwrap. The
`unwrap-policy` command enforces the rule; its one production exception, a
regular expression compiled from a constant, is listed in
`crates/xtask/src/unwrap_policy.rs`.

### No comments

Production code carries no comments, including doc comments. A name, a type
or a short helper function carries the explanation instead, and a design
decision belongs in the commit message or the changelog.

One kind of comment is required: every `unsafe` block is preceded by a
`// SAFETY:` line that states the invariant that makes the block sound. Clippy
fails the build for an undocumented `unsafe` block, and the comment stripper
keeps `// SAFETY:` lines together with the `//` lines that continue them;
these are the only comments it keeps.

The `strip-comments` command removes comments; `strip-comments --check` fails
when a comment has been added.

### Complexity budgets

The `budgets` command compares the code with a baseline that can only shrink:

- A function in `crates/core` or `crates/app-shell` may not exceed 100 lines
  unless it is in the baseline, and it may not grow beyond the length recorded
  there. Split a long function along its phases instead of extending it.
- A production statement may not discard the result of a call (`let _ = …;` or
  `….ok();`) unless the baseline lists it with a written reason. Convert a
  discarded `Result` with `log_failure`; add a new kind of intentional discard
  as a category in `discard_reason` in `crates/xtask/src/budgets.rs`.
- A baseline entry whose code has disappeared or improved is a failure too, so
  that the baseline follows the code. Run
  `cargo run --locked -p supportos-plus-xtask -- budgets --write-baseline` and
  `cargo fmt --all` after such a change, and include the updated
  `crates/xtask/src/budgets_baseline.rs` in the same commit.

### Dependencies

`Cargo.lock` is committed. After adding or changing a dependency, run
`cargo update -p <crate>` (or `cargo update` when several crates are meant to
move) and then the `cargo deny` command above. `deny.toml` denies unmaintained and unsound advisories, unknown
sources and duplicate crate versions; each entry in its ignore and skip lists
carries a reason and, for advisories, a review date. Write the reason when you
add one.

### Changes the user can see

Add a line to the *Unreleased* section of `CHANGELOG.md` for every change that
a user can see or that changes how the application is built. Follow the
pattern of the entries already there: a bold title, then what changed and
why. Update `docs/USER_MANUAL.md` when a screen, a setting or an environment
variable changes. When the workspace version changes, change the version in
`README.md`, `docs/index.html` and `docs/USER_MANUAL.md` in the same commit:
the xtask hygiene test `install_documents_name_the_workspace_version` fails
`cargo test` as soon as those documents name a release other than the one in
`Cargo.toml`.

## Commit messages

Commits follow the [Conventional Commits](https://www.conventionalcommits.org/)
format:

```
type(scope): short description in the imperative

Optional body that explains why the change is needed.
```

Use `feat` for a user-visible feature, `fix` for a bug fix, `docs` for
documentation, `refactor` for a change that alters no behaviour, `test` for
tests and snapshots, `ci` for workflows, `build` for dependencies and
packaging, and `chore` for everything else. The scope is the crate or the
area (`core`, `app-shell`, `xtask`, `settings`).

Commits reach `main` by fast-forward. The branch rejects force pushes and
deletion, so keep your work linear: rebase it onto `main` before you push.
Never commit a credential, a token, a database file or a log; the
`.gitignore` lists the usual file types, and a pasted token must be revoked
rather than deleted from a commit.

Configure git with an address that does not publish a personal e-mail account:

```sh
git config user.name "your-github-name"
git config user.email "your-github-name@users.noreply.github.com"
```

## Pull requests

Fill in the checklist in the pull request template. It repeats the commands
above. A change that alters an interface screen must include the regenerated
snapshot images from the `kittest-ui` tests.

By contributing you agree that your contributions are licensed under the
MIT licence of the repository, and you follow the
[Code of Conduct](CODE_OF_CONDUCT.md).
