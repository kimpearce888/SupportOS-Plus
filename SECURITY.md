# Security policy

## Supported versions

SupportOS+ is a local-first desktop application: every installation runs the
code of its own release, so there are no long-term support branches. Security
fixes are made on the `main` branch and published in the next release. Please
update to the newest release before reporting a vulnerability, and say which
version you tested.

| Version | Supported |
|---|---|
| Newest release (see [GitHub Releases](https://github.com/kimpearce888/SupportOS-Plus/releases/latest)) and `main` | yes |
| Older releases | no; update first |

## Reporting a vulnerability

Please do not open a public issue for a security problem.

1. Open the **Security** tab of the repository and choose
   **Report a vulnerability**. This creates a private report that only the
   maintainer can see.
2. Describe the problem, the version or commit it affects, the steps to
   reproduce it and what an attacker would gain. A proof of concept is welcome;
   please do not include real customer data or real credentials in it.
3. If private reporting is unavailable to you, say so in a public issue that
   contains no technical detail, and the maintainer will tell you another way
   to reach them.

Reports are acknowledged within 7 days where possible. If a fix is warranted,
it is released as soon as it is verified, and the reporter is credited in the
release notes unless they prefer otherwise.

## What counts as a vulnerability

- Reading, changing or deleting the local support data (the SQLite database,
  its backups, the vector index or the log files) without the permissions of
  the user who runs the application.
- Escaping the parse sandbox (Landlock and seccomp around pdf and docx
  parsing).
- Disclosing a Help Scout credential, an AI provider key or another secret
  stored by the application, including through log files.
- Causing the loopback webhook listener to accept requests that do not come
  from the documented webhook path.
- Code execution through a crafted conversation, document, email attachment or
  other content that the application displays or parses.

## Out of scope

- Problems in Help Scout, an AI provider or another external service.
- An attacker who already can run code as your user or read your home
  directory.
- The absence of a screen lock, disk encryption or an operating-system update.
- Vulnerabilities in third-party crates that are already published in the
  RustSec database: these are tracked by the `cargo-deny` check in CI, and a
  report that helps update a dependency faster is still welcome.

## Safe handling

Research that stays within your own installation and your own test data, and
that reports what it finds as described above, is welcome. Please give the
maintainer reasonable time to fix a problem before making it public.
