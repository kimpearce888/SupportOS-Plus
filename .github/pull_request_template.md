## What this changes

<!-- One or two sentences: what a user or a developer will notice, and why. -->

## Kind of change

- [ ] Fix of a defect
- [ ] New feature or a change a user can see
- [ ] Refactoring without a behaviour change
- [ ] Test or snapshot update
- [ ] Build, dependency or workflow change
- [ ] Documentation

## Checklist

- [ ] The commit messages follow the Conventional Commits format
- [ ] `CHANGELOG.md` has an entry under *Unreleased* if a user can see the change
- [ ] `docs/USER_MANUAL.md` is updated if a screen, a setting or an environment variable changed
- [ ] `cargo fmt --all --check` passes
- [ ] `cargo run --locked -p supportos-plus-xtask -- gate` passes
- [ ] `cargo run --locked -p supportos-plus-xtask -- unwrap-policy` passes
- [ ] `cargo run --locked -p supportos-plus-xtask -- budgets` passes (the baseline is updated in the same change when it shrinks)
- [ ] `cargo run --locked -p supportos-plus-xtask -- verify-icons` passes
- [ ] `cargo run --locked -p supportos-plus-xtask -- strip-comments --check` passes
- [ ] `cargo clippy --locked --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --locked --workspace` passes
- [ ] `cargo deny --all-features check advisories licenses bans sources` passes if a dependency changed
- [ ] No credential, token, database file or log file is part of the change

## How it was verified

<!-- What you ran or clicked to confirm the change, with the result you saw. -->
