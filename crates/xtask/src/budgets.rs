use std::fs;
use std::path::Path;

use anyhow::{Result, bail};

use crate::unwrap_policy::{
    collect_rs_files, detect_regions, in_region, match_brace, rel_display, split_lines,
    strip_for_analysis,
};

#[path = "budgets_baseline.rs"]
mod baseline;

use baseline::{DISCARDS, LONG_FUNCTIONS};

const LONG_FUNCTION_LINES: usize = 100;
const SCOPED_CRATES: &[&str] = &["core", "app-shell"];
const BASELINE_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/budgets_baseline.rs");

struct LongFunction {
    file: &'static str,
    name: &'static str,
    lines: usize,
}

struct Discard {
    file: &'static str,
    text: &'static str,
    why: &'static str,
}

struct FunctionSite {
    rel: String,
    lineno: usize,
    name: String,
    lines: usize,
}

struct DiscardSite {
    rel: String,
    lineno: usize,
    text: String,
    statement: String,
}

struct Measurement {
    functions: Vec<FunctionSite>,
    discards: Vec<DiscardSite>,
}

struct Report {
    violations: Vec<String>,
    hints: Vec<String>,
}

struct Source {
    rel: String,
    raw_lines: Vec<String>,
    analysis: String,
    lines: Vec<String>,
    regions: Vec<(usize, usize)>,
}

pub fn run(root: &Path) -> Result<()> {
    let measurement = measure(root);
    let report = compare(&measurement, LONG_FUNCTIONS, DISCARDS);
    if !report.violations.is_empty() {
        eprintln!("budgets: FAIL");
        for v in &report.violations {
            eprintln!("  {v}");
        }
        eprintln!(
            "\nThe budgets ratchet the two structural findings of the 2026-12 audit:\n\
             a production function may not exceed {LONG_FUNCTION_LINES} lines unless it is in the\n\
             baseline, and a production statement may not discard a call result unless\n\
             the discard is a justified baseline entry. Fix: split the function along\n\
             its phases, or convert the discard with `log_failure(expr, \"what failed\")`.\n\
             When the tree improved, refresh the baseline with\n\
             `cargo run -p supportos-plus-xtask -- budgets --write-baseline`."
        );
        bail!("budgets: {} violation(s) found", report.violations.len());
    }
    let longest = measurement
        .functions
        .iter()
        .max_by_key(|f| f.lines)
        .map_or_else(
            || "none".to_string(),
            |f| format!("{} lines at {}:{} {}", f.lines, f.rel, f.lineno, f.name),
        );
    let long = measurement
        .functions
        .iter()
        .filter(|f| f.lines > LONG_FUNCTION_LINES)
        .count();
    println!(
        "budgets: clean ({} function(s) over {LONG_FUNCTION_LINES} lines, longest {longest}; \
         {} discarded result(s) allow-listed)",
        long,
        measurement.discards.len()
    );
    for hint in &report.hints {
        println!("  note: {hint}");
    }
    Ok(())
}

pub fn write_baseline(root: &Path) -> Result<()> {
    let measurement = measure(root);
    let mut out = String::from(
        "use super::{Discard, LongFunction};\n\npub(super) const LONG_FUNCTIONS: &[LongFunction] = &[\n",
    );
    for site in measurement
        .functions
        .iter()
        .filter(|f| f.lines > LONG_FUNCTION_LINES)
    {
        out.push_str(&format!(
            "    LongFunction {{ file: {:?}, name: {:?}, lines: {} }},\n",
            site.rel, site.name, site.lines
        ));
    }
    out.push_str("];\n\npub(super) const DISCARDS: &[Discard] = &[\n");
    let mut uncategorised = Vec::new();
    for site in &measurement.discards {
        let Some(why) = discard_reason(&site.statement) else {
            uncategorised.push(format!(
                "  {}:{}: {} :: {}",
                site.rel,
                site.lineno,
                site.text,
                site.statement.chars().take(160).collect::<String>()
            ));
            continue;
        };
        out.push_str(&format!(
            "    Discard {{ file: {:?}, text: {:?}, why: {:?} }},\n",
            site.rel, site.text, why
        ));
    }
    if !uncategorised.is_empty() {
        bail!(
            "{} uncategorised discarded result(s) — convert each with log_failure or add \
             a category to discard_reason in crates/xtask/src/budgets.rs:\n{}",
            uncategorised.len(),
            uncategorised.join("\n")
        );
    }
    out.push_str("];\n");
    fs::write(BASELINE_FILE, out)?;
    println!(
        "budgets: baseline written to {BASELINE_FILE} ({} long function(s), {} discarded \
         result(s)); run cargo fmt --all",
        measurement
            .functions
            .iter()
            .filter(|f| f.lines > LONG_FUNCTION_LINES)
            .count(),
        measurement.discards.len()
    );
    Ok(())
}

fn measure(root: &Path) -> Measurement {
    let mut files = Vec::new();
    for name in SCOPED_CRATES {
        collect_rs_files(&root.join("crates").join(name).join("src"), &mut files);
    }
    files.sort();
    let mut sources = Vec::new();
    let mut test_modules: Vec<String> = Vec::new();
    for path in &files {
        let Ok(raw) = fs::read_to_string(path) else {
            continue;
        };
        let rel = rel_display(path, root);
        let analysis = strip_for_analysis(&raw);
        let lines = split_lines(&analysis);
        let (regions, externals) = detect_regions(&lines, path.parent().unwrap_or(path));
        for external in externals {
            test_modules.push(rel_display(&external, root));
        }
        sources.push(Source {
            rel,
            raw_lines: split_lines(&raw),
            analysis,
            lines,
            regions,
        });
    }
    let mut functions = Vec::new();
    let mut discards = Vec::new();
    for source in &sources {
        if test_modules.contains(&source.rel) {
            continue;
        }
        collect_functions(source, &mut functions);
        collect_discards(source, &mut discards);
    }
    Measurement {
        functions,
        discards,
    }
}

fn compare(measurement: &Measurement, long: &[LongFunction], discards: &[Discard]) -> Report {
    let mut report = Report {
        violations: Vec::new(),
        hints: Vec::new(),
    };
    let mut used_long = vec![false; long.len()];
    for site in measurement
        .functions
        .iter()
        .filter(|f| f.lines > LONG_FUNCTION_LINES)
    {
        match long
            .iter()
            .enumerate()
            .find(|(i, e)| !used_long[*i] && e.file == site.rel && e.name == site.name)
        {
            Some((i, entry)) => {
                used_long[i] = true;
                if site.lines > entry.lines {
                    report.violations.push(format!(
                        "long function grew: {}:{} {} is now {} lines, budget {}",
                        site.rel, site.lineno, site.name, site.lines, entry.lines
                    ));
                } else if site.lines < entry.lines {
                    report.hints.push(format!(
                        "{} {} shrank to {} lines (baseline {}): refresh the baseline",
                        site.rel, site.name, site.lines, entry.lines
                    ));
                }
            }
            None => report.violations.push(format!(
                "new long function: {}:{} {} is {} lines (limit {LONG_FUNCTION_LINES}); \
                 split it along its phases",
                site.rel, site.lineno, site.name, site.lines
            )),
        }
    }
    for (i, entry) in long.iter().enumerate() {
        if !used_long[i] {
            report.violations.push(format!(
                "stale baseline entry (function no longer over the limit): {} {}",
                entry.file, entry.name
            ));
        }
    }
    let mut used_discards = vec![false; discards.len()];
    for site in &measurement.discards {
        match discards
            .iter()
            .enumerate()
            .find(|(i, e)| !used_discards[*i] && e.file == site.rel && e.text == site.text)
        {
            Some((i, _)) => used_discards[i] = true,
            None => report.violations.push(format!(
                "new discarded result: {}:{}: {} — convert it with log_failure or refresh \
                 the baseline with a written reason",
                site.rel, site.lineno, site.text
            )),
        }
    }
    for (i, entry) in discards.iter().enumerate() {
        if !used_discards[i] {
            report.violations.push(format!(
                "stale baseline entry (discard no longer present): {} {} — {}",
                entry.file, entry.text, entry.why
            ));
        }
    }
    report
}

fn collect_functions(source: &Source, out: &mut Vec<FunctionSite>) {
    for (idx, line) in source.lines.iter().enumerate() {
        if in_region(&source.regions, idx) {
            continue;
        }
        let mut from = 0usize;
        while let Some(pos) = find_fn_keyword(line, from) {
            from = pos + 2;
            let Some(name_start) = skip_ws(line, pos + 2) else {
                continue;
            };
            let Some((name, name_end)) = identifier_at(line, name_start) else {
                continue;
            };
            let Some((open_line, open_col)) = find_body_open(&source.lines, idx, name_end) else {
                continue;
            };
            let Some(close_line) = match_brace(&source.lines, open_line, open_col) else {
                continue;
            };
            out.push(FunctionSite {
                rel: source.rel.clone(),
                lineno: idx + 1,
                name: name.trim_start_matches("r#").to_string(),
                lines: close_line - idx + 1,
            });
        }
    }
}

fn find_fn_keyword(line: &str, from: usize) -> Option<usize> {
    let b = line.as_bytes();
    let mut i = from;
    while i + 1 < b.len() {
        if b[i] == b'f' && b[i + 1] == b'n' {
            let before_ok = i == 0 || !is_ident_byte(b[i - 1]) || b[i - 1] == b'#';
            let after_ok = i + 2 == b.len() || b[i + 2].is_ascii_whitespace();
            if before_ok && after_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn skip_ws(line: &str, from: usize) -> Option<usize> {
    let b = line.as_bytes();
    let mut i = from;
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    (i < b.len()).then_some(i)
}

fn identifier_at(line: &str, start: usize) -> Option<(&str, usize)> {
    let b = line.as_bytes();
    let mut i = start;
    if b[i] == b'r' && i + 2 < b.len() && b[i + 1] == b'#' {
        i += 2;
    }
    let begin = i;
    while i < b.len() && is_ident_byte(b[i]) {
        i += 1;
    }
    (i > begin).then(|| (&line[start..i], i))
}

fn find_body_open(lines: &[String], start_line: usize, start_col: usize) -> Option<(usize, usize)> {
    let mut depth = 0i32;
    for (li, line) in lines.iter().enumerate().skip(start_line) {
        let b = line.as_bytes();
        let from = if li == start_line { start_col } else { 0 };
        for (col, &c) in b.iter().enumerate().skip(from) {
            match c {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b'{' if depth == 0 => return Some((li, col)),
                b';' if depth == 0 => return None,
                _ => {}
            }
        }
    }
    None
}

fn is_ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn collect_discards(source: &Source, out: &mut Vec<DiscardSite>) {
    let mut offsets = Vec::with_capacity(source.lines.len() + 1);
    let mut pos = 0usize;
    for line in &source.lines {
        offsets.push(pos);
        pos += line.len() + 1;
    }
    offsets.push(pos);
    for stmt in statements(&source.analysis) {
        let span = &source.analysis[stmt.start..stmt.semi];
        let text_start = stmt.start + (span.len() - span.trim_start().len());
        let line_idx = offsets.partition_point(|&o| o <= stmt.semi) - 1;
        let first_line = offsets.partition_point(|&o| o <= text_start) - 1;
        if in_region(&source.regions, line_idx) || in_region(&source.regions, first_line) {
            continue;
        }
        let statement_masked = span.trim();
        let is_let_underscore =
            statement_masked.starts_with("let _ =") || statement_masked.starts_with("let _=");
        if !is_let_underscore && statement_masked.starts_with("let ") {
            continue;
        }
        if !is_let_underscore && !statement_masked.ends_with(".ok()") {
            continue;
        }
        if !is_let_underscore && is_assignment(statement_masked) {
            continue;
        }
        let Some(raw_first) = source.raw_lines.get(first_line) else {
            continue;
        };
        let raw_statement: String = source.raw_lines[first_line..=line_idx]
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        let raw_statement = match raw_statement.rfind(';') {
            Some(cut) => raw_statement[..cut].to_string(),
            None => raw_statement,
        };
        out.push(DiscardSite {
            rel: source.rel.clone(),
            lineno: first_line + 1,
            text: raw_first.trim().to_string(),
            statement: raw_statement.trim().to_string(),
        });
    }
}

struct StatementSpan {
    start: usize,
    semi: usize,
}

fn statements(analysis: &str) -> Vec<StatementSpan> {
    let b = analysis.as_bytes();
    let mut pending: Vec<usize> = vec![0];
    let mut out = Vec::new();
    let mut paren = 0usize;
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'(' | b'[' => paren += 1,
            b')' | b']' => paren = paren.saturating_sub(1),
            b'{' => pending.push(i + 1),
            b'}' => {
                if pending.len() > 1 {
                    pending.pop();
                    if !continues_expression(&analysis[i + 1..])
                        && let Some(top) = pending.last_mut()
                    {
                        *top = i + 1;
                    }
                }
            }
            b';' if paren == 0 => {
                if let Some(&start) = pending.last() {
                    out.push(StatementSpan { start, semi: i });
                    if let Some(top) = pending.last_mut() {
                        *top = i + 1;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn continues_expression(rest: &str) -> bool {
    let rest = rest.trim_start();
    if rest.is_empty() {
        return false;
    }
    let Some(first) = rest.chars().next() else {
        return false;
    };
    if first == '#' {
        return false;
    }
    if !(first.is_ascii_alphanumeric() || first == '_') {
        return true;
    }
    let word: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    matches!(word.as_str(), "else" | "as" | "await")
}

fn is_assignment(statement: &str) -> bool {
    let Some(head) = statement.split_whitespace().next() else {
        return false;
    };
    if !head
        .bytes()
        .all(|c| is_ident_byte(c) || c == b'.' || c == b'[' || c == b']')
    {
        return false;
    }
    let rest = statement[head.len()..].trim_start();
    rest.starts_with("=") && !rest.starts_with("==")
        || rest.starts_with("+=")
        || rest.starts_with("-=")
        || rest.starts_with("|=")
        || rest.starts_with("?=")
}

fn discard_reason(statement: &str) -> Option<&'static str> {
    let body = statement
        .trim()
        .strip_prefix("let _ =")
        .unwrap_or(statement.trim())
        .trim();
    let body = body.strip_suffix(';').unwrap_or(body).trim();
    if body.starts_with("unsafe {") {
        return Some("raw FFI return code, not a Result");
    }
    if body.contains(".send(") {
        return Some("channel send: a dropped receiver is an expected shutdown");
    }
    if body.contains(".join()") {
        return Some("thread join after the worker stored its own result");
    }
    let socket_ops = [
        "set_read_timeout(",
        "set_write_timeout(",
        "shutdown(",
        "write_all(",
        "flush(",
    ];
    if body.contains("TcpStream::connect((")
        || (body.contains("stream.") && socket_ops.iter().any(|op| body.contains(op)))
    {
        return Some("loopback client socket: a vanished peer is not an error");
    }
    if body.contains("tokio::time::timeout") || body.ends_with(".await") {
        return Some("timed wait: the timeout is an expected outcome");
    }
    if body.contains("FILTER.set(") || body.contains("handle.modify(") {
        return Some("logging internals: the logger cannot report its own failure");
    }
    if body.contains("file.write_all(line.as_bytes())") {
        return Some("crash log write: the last-resort writer has nowhere else to report");
    }
    if body.contains("Command::new(\"notify-send\")") {
        return Some("desktop notification on the fatal path: best effort");
    }
    if body.contains("ui.add_enabled(") || body.contains("ui.advance_cursor_after_rect(") {
        return Some("egui response, not a Result");
    }
    if body.contains("write!(") {
        return Some("write! into a String is infallible");
    }
    if body.ends_with('?') {
        return Some("Result propagated with `?`; the value left over is ()");
    }
    if body.contains(".ensure_collection(")
        || body.contains("ix.upsert(")
        || body.contains(".drop_collection()")
    {
        return Some("vector index maintenance returning a bool flag, not a Result");
    }
    if body.starts_with("reconcile_recipient_states(") {
        return Some("tuple of recipient counts, not a Result");
    }
    if body.starts_with("skip_ineligible_recipients(") {
        return Some("count of skipped recipients, not a Result");
    }
    if body.starts_with("get_qa(") {
        return Some("optional read: None is a valid answer, not a failure");
    }
    if body.starts_with("self.finish_resource(") {
        return Some("per-resource sync summary struct, not a Result");
    }
    if body.starts_with('(')
        && body.ends_with(')')
        && !body[1..body.len().saturating_sub(1)].contains(['(', ')'])
    {
        return Some("tuple of plain values, not a Result");
    }
    if body.ends_with("::new()") {
        return Some("infallible constructor");
    }
    if !body.contains('(') {
        return Some("plain value without a call, not a Result");
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn source(rel: &str, src: &str) -> Source {
        let analysis = strip_for_analysis(src);
        let lines = split_lines(&analysis);
        let (regions, _) = detect_regions(&lines, Path::new("/nonexistent"));
        Source {
            rel: rel.to_string(),
            raw_lines: split_lines(src),
            analysis,
            lines,
            regions,
        }
    }

    fn long_src(body_lines: usize) -> String {
        let mut src = String::from("pub fn long_fn(conn: &Connection) -> Result<()> {\n");
        for i in 0..body_lines {
            src.push_str(&format!("    let v{i} = {i};\n"));
        }
        src.push_str("    Ok(())\n}\n");
        src
    }

    #[test]
    fn function_length_runs_from_the_signature_to_the_closing_brace() {
        let functions = {
            let mut out = Vec::new();
            collect_functions(&source("crates/core/src/a.rs", &long_src(120)), &mut out);
            out
        };
        assert_eq!(functions.len(), 1);
        assert_eq!(functions[0].name, "long_fn");
        assert_eq!(functions[0].lines, 123);
        assert_eq!(functions[0].lineno, 1);
    }

    #[test]
    fn declarations_without_a_body_are_not_functions() {
        let src = "trait Shape {\n    fn area(&self) -> f64;\n    fn name(&self) -> &'static str {\n        \"shape\"\n    }\n}\n";
        let mut out = Vec::new();
        collect_functions(&source("crates/core/src/a.rs", src), &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "name");
        assert_eq!(out[0].lines, 3);
    }

    #[test]
    fn fn_inside_strings_comments_and_test_regions_is_ignored() {
        let src = "fn prod() {\n    let s = \"fn fake() {}\";\n    // fn commented() {}\n}\n#[cfg(test)]\nmod tests {\n    fn helper() {}\n}\n";
        let mut out = Vec::new();
        collect_functions(&source("crates/core/src/a.rs", src), &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "prod");
    }

    #[test]
    fn fn_types_and_closures_do_not_count_as_functions() {
        let src = "fn prod() {\n    let f: fn(i32) -> i32 = |x| x;\n    let g = move |y: i32| y + 1;\n    call(f, g);\n}\n";
        let mut out = Vec::new();
        collect_functions(&source("crates/core/src/a.rs", src), &mut out);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn discards_are_counted_once_per_statement() {
        let src = "fn f() {\n    let _ = a();\n    b()\n        .ok();\n    let _ = c()\n        .ok();\n    let x = d().ok();\n    self.v = e().ok();\n    g();\n    let _ = h;\n    if k() {\n        let _ = m();\n    }\n}\n";
        let mut out = Vec::new();
        collect_discards(&source("crates/core/src/a.rs", src), &mut out);
        let texts: Vec<&str> = out.iter().map(|d| d.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "let _ = a();",
                "b()",
                "let _ = c()",
                "let _ = h;",
                "let _ = m();"
            ]
        );
    }

    #[test]
    fn discards_inside_test_regions_are_not_counted() {
        let src = "fn prod() {\n    let _ = a();\n}\n#[cfg(test)]\nmod tests {\n    fn t() {\n        let _ = b();\n    }\n}\n";
        let mut out = Vec::new();
        collect_discards(&source("crates/core/src/a.rs", src), &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].text, "let _ = a();");
    }

    #[test]
    fn every_discard_category_is_recognised() {
        for stmt in [
            "let _ = unsafe { libc::flock(fd, libc::LOCK_UN) };",
            "let _ = tx.send(result);",
            "let _ = thread.join();",
            "let _ = stream.shutdown(Shutdown::Write);",
            "let _ = tokio::time::timeout(d, n.notified()).await;",
            "let _ = FILTER.set(h);",
            "let _ = file.write_all(line.as_bytes());",
            "let _ = Command::new(\"notify-send\").status();",
            "let _ = ui.add_enabled(false, b);",
            "let _ = write!(out, \"x\");",
            "let _ = (a, b, c);",
            "let _ = HashMap::new();",
            "let _ = id;",
        ] {
            assert!(discard_reason(stmt).is_some(), "uncategorised: {stmt}");
        }
        assert_eq!(
            discard_reason("let _ = conn.execute(\"DELETE FROM t\", []);"),
            None
        );
        assert_eq!(
            discard_reason("crate::jobs::log_error(&conn, \"a\", \"b\").ok();"),
            None
        );
    }

    #[test]
    fn new_sites_violate_and_stale_entries_violate() {
        let src = format!(
            "{}fn small() {{\n    let _ = tx.send(1);\n}}\n",
            long_src(120)
        );
        let mut functions = Vec::new();
        let mut discards = Vec::new();
        let data = source("crates/core/src/a.rs", &src);
        collect_functions(&data, &mut functions);
        collect_discards(&data, &mut discards);
        let measurement = Measurement {
            functions,
            discards,
        };
        let empty = compare(&measurement, &[], &[]);
        assert_eq!(empty.violations.len(), 2);
        let tables = [LongFunction {
            file: "crates/core/src/a.rs",
            name: "long_fn",
            lines: 123,
        }];
        let discards_table = [Discard {
            file: "crates/core/src/a.rs",
            text: "let _ = tx.send(1);",
            why: "test",
        }];
        let clean = compare(&measurement, &tables, &discards_table);
        assert!(clean.violations.is_empty(), "{:?}", clean.violations);
        let grown = [LongFunction {
            file: "crates/core/src/a.rs",
            name: "long_fn",
            lines: 100,
        }];
        assert_eq!(
            compare(&measurement, &grown, &discards_table)
                .violations
                .len(),
            1
        );
        let stale = [
            LongFunction {
                file: "crates/core/src/a.rs",
                name: "long_fn",
                lines: 123,
            },
            LongFunction {
                file: "crates/core/src/a.rs",
                name: "gone",
                lines: 400,
            },
        ];
        let report = compare(&measurement, &stale, &discards_table);
        assert_eq!(report.violations.len(), 1);
        assert!(report.violations[0].contains("stale"));
    }

    #[test]
    fn the_baseline_matches_the_live_tree() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let measurement = measure(&root);
        let report = compare(&measurement, LONG_FUNCTIONS, DISCARDS);
        assert!(report.violations.is_empty(), "{:#?}", report.violations);
    }
}
