pub mod budgets;
pub mod gate;
pub mod healthcheck;
pub mod icons;
pub mod package;
pub mod strip;
pub mod unwrap_policy;

#[cfg(test)]
mod hygiene {

    use std::path::{Path, PathBuf};

    const SKIP_DIRS: &[&str] = &[".git", "target", "node_modules", "dist"];

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .canonicalize()
            .expect("repo root must resolve from the xtask crate")
    }

    fn find_files_named(dir: &Path, name: &str, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if path.is_dir() {
                if !SKIP_DIRS.contains(&file_name) {
                    find_files_named(&path, name, out);
                }
            } else if file_name == name {
                out.push(path);
            }
        }
    }

    #[test]
    fn no_secret_key_artifacts_anywhere_in_the_repo() {
        let mut hits = Vec::new();
        find_files_named(&repo_root(), "secrets.key", &mut hits);
        assert!(
            hits.is_empty(),
            "FIND-003 regression: secret-envelope key material must never be \
             tracked or left in the tree; found {hits:?}"
        );
    }

    const VERSION_MARKERS: &[&str] = &[
        "releases/download/v",
        "releases/tag/v",
        "release-v",
        "softwareVersion\": \"",
        "**Version ",
        "supportos-plus_",
        "SupportOS-Plus-",
        "shipped in v",
        "Download v",
        "for this manual: **v",
        "for example `v",
    ];

    fn is_version_token(token: &str) -> bool {
        let parts: Vec<&str> = token.split('.').collect();
        parts.len() == 3
            && parts
                .iter()
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    }

    fn versions_after<'a>(text: &'a str, marker: &str) -> Vec<&'a str> {
        let mut found = Vec::new();
        let mut cursor = text;
        while let Some(start) = cursor.find(marker) {
            let tail = &cursor[start + marker.len()..];
            let end = tail
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(tail.len());
            let token = &tail[..end];
            if is_version_token(token) {
                found.push(token);
            }
            cursor = tail;
        }
        found
    }

    #[test]
    fn install_documents_name_the_workspace_version() {
        let current = env!("CARGO_PKG_VERSION");
        let mut stale = Vec::new();
        for rel in ["README.md", "docs/index.html", "docs/USER_MANUAL.md"] {
            let text = std::fs::read_to_string(repo_root().join(rel))
                .expect("install documents must be readable from the repo root");
            for marker in VERSION_MARKERS.iter().copied() {
                for found in versions_after(&text, marker) {
                    if found != current {
                        stale.push(format!(
                            "{rel}: `{marker}{found}` names a version other than {current}"
                        ));
                    }
                }
            }
        }
        assert!(
            stale.is_empty(),
            "install documents must point at the released version: {stale:?}"
        );
    }

    #[test]
    fn gitignore_keeps_the_secrets_key_never_track_rule() {
        let ignore = std::fs::read_to_string(repo_root().join(".gitignore"))
            .expect(".gitignore must exist at the repo root");
        assert!(
            ignore.lines().any(|l| l.trim() == "secrets.key"),
            "FIND-003 regression: .gitignore must keep the `secrets.key` rule"
        );
    }
}
