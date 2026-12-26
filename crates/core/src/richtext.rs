use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpanStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub quote: bool,
    pub heading: Option<u8>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: SpanStyle,
}

impl Span {
    fn plain(text: &str) -> Self {
        Self {
            text: text.to_string(),
            style: SpanStyle::default(),
        }
    }

    fn styled(text: &str, style: SpanStyle) -> Self {
        Self {
            text: text.to_string(),
            style,
        }
    }
}

pub fn html_to_spans(html: &str) -> Vec<Span> {
    let clean = sanitize(html);
    Parser::new(&clean).run()
}

pub(crate) fn strip_html(html: &str) -> String {
    html_to_spans(html)
        .iter()
        .map(|s| s.text.as_str())
        .collect::<String>()
        .trim()
        .to_string()
}

#[must_use]
pub fn sanitize_html(html: &str) -> String {
    sanitize(html)
}

fn escape_md_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

#[must_use]
pub fn markdown_to_html(md: &str) -> String {
    let mut blocks: Vec<String> = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let mut list: Vec<String> = Vec::new();
    for line in md.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !list.is_empty() {
                blocks.push(format!("<ul>{}</ul>", list.join("")));
                list.clear();
            }
            if !para.is_empty() {
                blocks.push(format!("<p>{}</p>", para.join("<br>")));
                para.clear();
            }
        } else if let Some(item) = trimmed.strip_prefix("- ") {
            if !para.is_empty() {
                blocks.push(format!("<p>{}</p>", para.join("<br>")));
                para.clear();
            }
            list.push(format!("<li>{}</li>", md_inline(item)));
        } else {
            para.push(md_inline(trimmed));
        }
    }
    if !list.is_empty() {
        blocks.push(format!("<ul>{}</ul>", list.join("")));
    }
    if !para.is_empty() {
        blocks.push(format!("<p>{}</p>", para.join("<br>")));
    }
    sanitize(&blocks.join(""))
}

#[must_use]
pub fn markdown_to_plain(md: &str) -> String {
    strip_html(&markdown_to_html(md))
}

fn md_inline(line: &str) -> String {
    let escaped = escape_md_html(line);
    let mut out = String::new();
    let mut rest = escaped.as_str();
    while let Some(pos) = rest.find('`') {
        let (before, after) = rest.split_at(pos);
        out.push_str(&md_emphasis(before));
        match after[1..].find('`') {
            Some(end) if end > 0 => {
                out.push_str("<code>");
                out.push_str(&after[1..1 + end]);
                out.push_str("</code>");
                rest = &after[1 + end + 1..];
            }
            _ => {
                out.push('`');
                rest = &after[1..];
            }
        }
    }
    out.push_str(&md_emphasis(rest));
    out
}

fn md_emphasis(escaped: &str) -> String {
    let mut out = String::new();
    let mut rest = escaped;
    loop {
        let open = rest.find('[');
        let mid = rest.find("](");
        match (open, mid) {
            (Some(open), Some(mid)) if mid > open => {
                let Some(close_off) = rest[mid..].find(')') else {
                    out.push_str(&md_bold_italic(rest));
                    break;
                };
                let close = mid + close_off;
                let label = &rest[open + 1..mid];
                let url = &rest[mid + 2..close];
                out.push_str(&md_bold_italic(&rest[..open]));
                out.push_str("<a href=\"");
                out.push_str(url);
                out.push_str("\">");
                out.push_str(&md_bold_italic(label));
                out.push_str("</a>");
                rest = &rest[close + 1..];
            }
            _ => {
                out.push_str(&md_bold_italic(rest));
                break;
            }
        }
    }
    out
}

fn md_bold_italic(escaped: &str) -> String {
    let mut bolded = String::new();
    let mut rest = escaped;
    while let Some(pos) = rest.find("**") {
        match rest[pos + 2..].find("**") {
            Some(end) if end > 0 => {
                bolded.push_str(&rest[..pos]);
                bolded.push_str("<strong>");
                bolded.push_str(&rest[pos + 2..pos + 2 + end]);
                bolded.push_str("</strong>");
                rest = &rest[pos + 2 + end + 2..];
            }
            _ => {
                bolded.push_str(&rest[..pos + 2]);
                rest = &rest[pos + 2..];
            }
        }
    }
    bolded.push_str(rest);
    let mut out = String::new();
    let mut rest = bolded.as_str();
    while let Some(pos) = rest.find('*') {
        match rest[pos + 1..].find('*') {
            Some(end) if end > 0 => {
                out.push_str(&rest[..pos]);
                out.push_str("<em>");
                out.push_str(&rest[pos + 1..pos + 1 + end]);
                out.push_str("</em>");
                rest = &rest[pos + 1 + end + 1..];
            }
            _ => {
                out.push_str(&rest[..pos + 1]);
                rest = &rest[pos + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn break_long_tokens(s: &str, max: usize) -> String {
    if max == 0 {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + s.len() / max.max(1));
    let mut run = 0usize;
    for c in s.chars() {
        if c.is_whitespace() {
            run = 0;
            out.push(c);
        } else {
            if run == max {
                out.push('\u{200b}');
                run = 0;
            }
            out.push(c);
            run += 1;
        }
    }
    out
}

fn sanitize(html: &str) -> String {
    let mut tags = HashSet::new();
    for t in [
        "a",
        "b",
        "blockquote",
        "br",
        "code",
        "del",
        "div",
        "em",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "i",
        "li",
        "ol",
        "p",
        "pre",
        "s",
        "span",
        "strike",
        "strong",
        "u",
        "ul",
    ] {
        tags.insert(t);
    }
    let mut a_attrs = HashSet::new();
    a_attrs.insert("href");
    let mut tag_attributes = HashMap::new();
    tag_attributes.insert("a", a_attrs);
    let mut schemes = HashSet::new();
    schemes.insert("https");
    schemes.insert("http");
    schemes.insert("mailto");

    let mut builder = ammonia::Builder::new();
    builder
        .tags(tags)
        .tag_attributes(tag_attributes)
        .add_clean_content_tags([
            "title", "textarea", "noscript", "iframe", "object", "embed", "svg", "math", "form",
            "input", "button", "select", "option", "template",
        ])
        .url_schemes(schemes)
        .link_rel(None);
    builder.clean(html).to_string()
}

struct ListState {
    ordered: bool,
    index: u64,
}

struct Parser<'a> {
    reader: Reader<&'a [u8]>,
    style: SpanStyle,
    stack: Vec<SpanStyle>,
    buf: String,
    pending_sep: usize,
    list_stack: Vec<ListState>,
    preserve_ws: bool,
    out: Vec<Span>,
}

impl<'a> Parser<'a> {
    fn new(clean: &'a str) -> Self {
        let mut reader = Reader::from_str(clean);
        reader.config_mut().trim_text(false);
        Self {
            reader,
            style: SpanStyle::default(),
            stack: Vec::new(),
            buf: String::new(),
            pending_sep: 0,
            list_stack: Vec::new(),
            preserve_ws: false,
            out: Vec::new(),
        }
    }

    fn run(mut self) -> Vec<Span> {
        loop {
            match self.reader.read_event() {
                Ok(Event::Start(e)) => {
                    let href = e.try_get_attribute("href").ok().flatten().and_then(|a| {
                        a.normalized_value(XmlVersion::Implicit1_0)
                            .ok()
                            .map(Cow::into_owned)
                    });
                    self.handle_start(e.name().0, href.as_deref());
                }
                Ok(Event::Empty(e)) => {
                    if e.name().0 == "br" {
                        self.line_break();
                    }
                }
                Ok(Event::End(e)) => {
                    self.handle_end(e.name().0);
                }
                Ok(Event::Text(t)) => {
                    let content = t.xml10_content();
                    self.append_text(&content);
                }
                Ok(Event::GeneralRef(r)) => {
                    if let Some(c) = decode_entity(r.as_ref()) {
                        self.push_char(c);
                    }
                }
                Ok(Event::CData(c)) => {
                    self.append_text(c.as_ref());
                }
                Ok(Event::Eof) => break,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        self.flush();
        self.out
    }

    fn handle_start(&mut self, name: &str, href: Option<&str>) {
        match name {
            "b" | "strong" => {
                self.flush();
                self.stack.push(self.style.clone());
                self.style.bold = true;
            }
            "i" | "em" => {
                self.flush();
                self.stack.push(self.style.clone());
                self.style.italic = true;
            }
            "u" => {
                self.flush();
                self.stack.push(self.style.clone());
                self.style.underline = true;
            }
            "s" | "del" | "strike" => {
                self.flush();
                self.stack.push(self.style.clone());
                self.style.strikethrough = true;
            }
            "code" => {
                self.flush();
                self.stack.push(self.style.clone());
                self.style.code = true;
            }
            "pre" => {
                self.flush();
                self.stack.push(self.style.clone());
                self.style.code = true;
                self.preserve_ws = true;
                self.block_sep(2);
            }
            "blockquote" => {
                self.flush();
                self.stack.push(self.style.clone());
                self.style.quote = true;
                self.block_sep(2);
            }
            "a" => {
                self.flush();
                self.stack.push(self.style.clone());
                if let Some(href) = href {
                    self.style.link = Some(href.to_string());
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                self.stack.push(self.style.clone());
                self.style.heading = name[1..].parse::<u8>().ok().filter(|n| (1..=6).contains(n));
                self.block_sep(2);
            }
            "p" | "div" | "span" => {
                self.stack.push(self.style.clone());
                if name != "span" {
                    self.block_sep(2);
                }
            }
            "ul" | "ol" => {
                self.stack.push(self.style.clone());
                self.list_stack.push(ListState {
                    ordered: name == "ol",
                    index: 0,
                });
                self.block_sep(2);
            }
            "li" => {
                self.stack.push(self.style.clone());
                self.block_sep(1);
                let prefix = self.list_stack.last_mut().map(|l| {
                    l.index += 1;
                    if l.ordered {
                        format!("{}. ", l.index)
                    } else {
                        "\u{2022} ".to_string()
                    }
                });
                if let Some(prefix) = prefix {
                    self.buf.push_str(&prefix);
                }
            }
            "br" => self.line_break(),
            _ => {
                self.stack.push(self.style.clone());
            }
        }
    }

    fn handle_end(&mut self, name: &str) {
        match name {
            "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" => {
                self.flush();
                self.pop_style();
                self.block_sep(2);
            }
            "pre" => {
                self.flush();
                self.pop_style();
                self.preserve_ws = false;
                self.block_sep(2);
            }
            "code" | "b" | "strong" | "i" | "em" | "u" | "s" | "del" | "strike" | "a" | "span"
            | "ul" | "ol" => {
                self.flush();
                self.pop_style();
                if name == "ul" || name == "ol" {
                    self.list_stack.pop();
                    self.block_sep(2);
                }
            }
            "li" => {
                self.flush();
                self.pop_style();
                self.block_sep(1);
            }
            "br" => self.line_break(),
            _ => {
                self.flush();
                self.pop_style();
            }
        }
    }

    fn pop_style(&mut self) {
        if let Some(prev) = self.stack.pop() {
            self.style = prev;
        }
    }

    fn line_break(&mut self) {
        self.flush();
        self.pending_sep = self.pending_sep.max(1);
    }

    fn block_sep(&mut self, newlines: usize) {
        self.flush();
        if self.out.is_empty() && self.buf.is_empty() {
            return;
        }
        self.pending_sep = self.pending_sep.max(newlines);
    }

    fn append_text(&mut self, text: &str) {
        if self.preserve_ws {
            self.buf.push_str(text);
            return;
        }
        let collapsed = collapse_ws(text);
        if collapsed.is_empty() {
            return;
        }
        if collapsed.chars().all(char::is_whitespace)
            && self.buf.is_empty()
            && (self.pending_sep > 0 || self.out.is_empty())
        {
            return;
        }
        let start = if self.buf.is_empty() && self.pending_sep > 0 {
            collapsed.trim_start()
        } else {
            collapsed.as_str()
        };
        if !start.is_empty() {
            self.buf.push_str(start);
        }
    }

    fn push_char(&mut self, c: char) {
        self.buf.push(c);
    }

    fn flush(&mut self) {
        if !self.buf.is_empty() {
            if self.pending_sep > 0 {
                self.out.push(Span::plain(&"\n".repeat(self.pending_sep)));
                self.pending_sep = 0;
            }
            self.out.push(Span::styled(&self.buf, self.style.clone()));
            self.buf.clear();
        }
    }
}

fn collapse_ws(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_ws = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\r' | '\n') {
            in_ws = true;
        } else {
            if in_ws {
                out.push(' ');
                in_ws = false;
            }
            out.push(c);
        }
    }
    if in_ws {
        out.push(' ');
    }
    out
}

fn decode_entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" | "nbsp" => Some('\u{a0}'),
        numeric => {
            let n = numeric
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| {
                    numeric
                        .strip_prefix('#')
                        .and_then(|d| d.parse::<u32>().ok())
                });
            n.and_then(char::from_u32)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_to_html_covers_the_composer_marker_set() {
        let html = markdown_to_html("**bold** and *soft* and `x = 1`");
        assert_eq!(
            html,
            "<p><strong>bold</strong> and <em>soft</em> and <code>x = 1</code></p>"
        );
    }

    #[test]
    fn markdown_links_become_anchors() {
        let html = markdown_to_html("see [the guide](https://example.com/a) now");
        assert!(
            html.contains("<a href=\"https://example.com/a\">the guide</a>"),
            "{html}"
        );
    }

    #[test]
    fn markdown_lists_and_paragraphs() {
        let html = markdown_to_html("first\n\n- one\n- two\n\nafter");
        assert!(html.contains("<p>first</p>"), "{html}");
        assert!(html.contains("<ul><li>one</li><li>two</li></ul>"), "{html}");
        assert!(html.contains("<p>after</p>"), "{html}");
    }

    #[test]
    fn markdown_output_is_sanitized() {
        let html = markdown_to_html("hello <script>alert(1)</script> & *world*");
        assert!(!html.contains("<script>"), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(html.contains("<em>world</em>"), "{html}");
    }

    #[test]
    fn markdown_urls_outside_the_allowlist_are_stripped() {
        let html = markdown_to_html("[click](javascript:alert(1))");
        assert!(!html.contains("javascript"), "{html}");
    }

    #[test]
    fn markdown_to_plain_strips_all_markers() {
        let plain = markdown_to_plain("**b** *i* `c` [L](https://x.example)\n- item");
        assert_eq!(plain, "b i c L\n\n• item");
    }

    fn bold() -> SpanStyle {
        SpanStyle {
            bold: true,
            ..SpanStyle::default()
        }
    }

    fn code() -> SpanStyle {
        SpanStyle {
            code: true,
            ..SpanStyle::default()
        }
    }

    fn link(url: &str) -> SpanStyle {
        SpanStyle {
            link: Some(url.to_string()),
            ..SpanStyle::default()
        }
    }

    fn heading(n: u8) -> SpanStyle {
        SpanStyle {
            heading: Some(n),
            ..SpanStyle::default()
        }
    }

    #[test]
    fn plain_text_passes_through() {
        let spans = html_to_spans("just some text");
        assert_eq!(
            spans,
            vec![Span::styled("just some text", SpanStyle::default())]
        );
    }

    #[test]
    fn empty_input_yields_no_spans() {
        assert!(html_to_spans("").is_empty());
        assert!(html_to_spans("   \n\t ").is_empty());
    }

    #[test]
    fn inline_styles_and_nesting() {
        let spans = html_to_spans("<p>Hello <b>bold <i>both</i></b> world</p>");
        assert_eq!(
            spans,
            vec![
                Span::styled("Hello ", SpanStyle::default()),
                Span::styled("bold ", bold()),
                Span::styled(
                    "both",
                    SpanStyle {
                        bold: true,
                        italic: true,
                        ..SpanStyle::default()
                    }
                ),
                Span::styled(" world", SpanStyle::default()),
            ]
        );
    }

    #[test]
    fn paragraphs_separator_is_two_newlines() {
        let spans = html_to_spans("<p>one</p><p>two</p>");
        assert_eq!(
            spans,
            vec![
                Span::styled("one", SpanStyle::default()),
                Span::plain("\n\n"),
                Span::styled("two", SpanStyle::default()),
            ]
        );
    }

    #[test]
    fn br_is_single_newline_inside_style() {
        let spans = html_to_spans("<b>first<br/>second</b>");
        assert_eq!(
            spans,
            vec![
                Span::styled("first", bold()),
                Span::plain("\n"),
                Span::styled("second", bold()),
            ]
        );
    }

    #[test]
    fn entities_are_decoded() {
        let spans = html_to_spans("<p>a &amp; b &lt;c&gt; &#39;q&#39; &quot;d&quot;</p>");
        assert_eq!(
            spans,
            vec![Span::styled("a & b <c> 'q' \"d\"", SpanStyle::default())]
        );
    }

    #[test]
    fn link_href_is_captured() {
        let spans =
            html_to_spans("<p>see <a href=\"https://example.test/x?y=1&amp;z=2\">docs</a> now</p>");
        assert_eq!(
            spans,
            vec![
                Span::styled("see ", SpanStyle::default()),
                Span::styled("docs", link("https://example.test/x?y=1&z=2")),
                Span::styled(" now", SpanStyle::default()),
            ]
        );
    }

    #[test]
    fn javascript_href_is_stripped() {
        let spans = html_to_spans("<a href=\"javascript:alert(1)\">click</a>");
        assert_eq!(spans, vec![Span::styled("click", SpanStyle::default())]);
    }

    #[test]
    fn script_content_is_dropped() {
        let spans = html_to_spans("<p>ok</p><script>alert(1)</script>");
        assert_eq!(spans, vec![Span::styled("ok", SpanStyle::default())]);
    }

    #[test]
    fn headings_carry_level() {
        let spans = html_to_spans("<h2>Title</h2>");
        assert_eq!(spans, vec![Span::styled("Title", heading(2))]);
    }

    #[test]
    fn code_and_pre() {
        let spans = html_to_spans("<pre>line1\n  line2</pre>");
        assert_eq!(spans, vec![Span::styled("line1\n  line2", code())]);
    }

    #[test]
    fn inline_code_keeps_spaces() {
        let spans = html_to_spans("<p>run <code>cargo test</code> now</p>");
        assert_eq!(
            spans,
            vec![
                Span::styled("run ", SpanStyle::default()),
                Span::styled("cargo test", code()),
                Span::styled(" now", SpanStyle::default()),
            ]
        );
    }

    #[test]
    fn unordered_list_items_are_bulleted() {
        let spans = html_to_spans("<ul><li>one</li><li>two</li></ul>");
        assert_eq!(
            spans,
            vec![
                Span::styled("\u{2022} one", SpanStyle::default()),
                Span::plain("\n"),
                Span::styled("\u{2022} two", SpanStyle::default()),
            ]
        );
    }

    #[test]
    fn ordered_list_items_are_numbered() {
        let spans = html_to_spans("<ol><li>first</li><li>second</li></ol>");
        assert_eq!(
            spans,
            vec![
                Span::styled("1. first", SpanStyle::default()),
                Span::plain("\n"),
                Span::styled("2. second", SpanStyle::default()),
            ]
        );
    }

    #[test]
    fn blockquote_sets_quote_style() {
        let spans = html_to_spans("<blockquote>quoted words</blockquote>");
        assert_eq!(
            spans,
            vec![Span::styled(
                "quoted words",
                SpanStyle {
                    quote: true,
                    ..SpanStyle::default()
                }
            )]
        );
    }

    #[test]
    fn whitespace_between_blocks_collapses() {
        let spans = html_to_spans("<p>a</p>\n   <p>b</p>\n");
        assert_eq!(
            spans,
            vec![
                Span::styled("a", SpanStyle::default()),
                Span::plain("\n\n"),
                Span::styled("b", SpanStyle::default()),
            ]
        );
    }

    #[test]
    fn unknown_tag_degrades_to_plain_text() {
        let spans = html_to_spans("<marquee>hi</marquee>");
        assert_eq!(spans, vec![Span::styled("hi", SpanStyle::default())]);
    }

    #[test]
    fn strikethrough_and_underline() {
        let spans = html_to_spans("<u>under</u> <s>gone</s> <del>gone2</del>");
        assert_eq!(
            spans,
            vec![
                Span::styled(
                    "under",
                    SpanStyle {
                        underline: true,
                        ..SpanStyle::default()
                    }
                ),
                Span::styled(" ", SpanStyle::default()),
                Span::styled(
                    "gone",
                    SpanStyle {
                        strikethrough: true,
                        ..SpanStyle::default()
                    }
                ),
                Span::styled(" ", SpanStyle::default()),
                Span::styled(
                    "gone2",
                    SpanStyle {
                        strikethrough: true,
                        ..SpanStyle::default()
                    }
                ),
            ]
        );
    }

    #[test]
    fn pre_separator_after_block_is_lazy_no_trailing_newline() {
        let spans = html_to_spans("<p>only</p>");
        assert_eq!(spans, vec![Span::styled("only", SpanStyle::default())]);
    }

    #[test]
    fn audit63_title_and_textarea_content_no_longer_leaks_visible() {
        fn plain_text(html: &str) -> String {
            let spans = html_to_spans(html);
            spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>()
                .join("")
        }
        assert!(
            !plain_text("<p>ok</p><title>Page title</title>").contains("Page title"),
            "a pasted <title> must not render its text"
        );
        assert!(
            !plain_text("<p>ok</p><textarea>user typed draft</textarea>").contains("user typed"),
            "a pasted <textarea> must not render its text"
        );
        assert!(
            !plain_text("<p>ok</p><noscript>enable js</noscript>").contains("enable js"),
            "noscript content is dropped with its subtree"
        );
        assert!(
            !plain_text("<p>ok</p><select><option>opt</option></select>").contains("opt"),
            "select/option content is dropped with the subtree"
        );
        assert!(
            plain_text("<p>ok</p><textarea>draft</textarea><p>after</p>").contains("after"),
            "content after the dropped subtree survives"
        );
    }

    #[test]
    fn strip_html_plain_text_passes_through() {
        assert_eq!(strip_html(""), "");
        assert_eq!(strip_html("just some text"), "just some text");
    }

    #[test]
    fn strip_html_blocks_and_breaks_become_newlines() {
        assert_eq!(strip_html("<p>one</p><p>two</p>"), "one\n\ntwo");
        assert_eq!(
            strip_html("Hey there,<br><br>Thanks so much"),
            "Hey there,\nThanks so much"
        );
    }

    #[test]
    fn strip_html_never_leaks_markup_or_script_content() {
        let out = strip_html("<br><br>When I opened the link in a private Safari tab");
        assert_eq!(out, "When I opened the link in a private Safari tab");
        assert!(!out.contains('<'), "no angle bracket may survive: {out:?}");
        let out = strip_html("<p>Hey there, <p>what's Thursday, and my");
        assert!(!out.contains('<'), "no angle bracket may survive: {out:?}");
        assert!(out.contains("Hey there,"));
        assert!(out.contains("what's Thursday"));
        assert_eq!(strip_html("<p>ok</p><script>alert(1)</script>"), "ok");
        assert_eq!(strip_html("<p>a &amp; b</p>"), "a & b");
    }

    #[test]
    fn break_long_tokens_short_text_unchanged() {
        assert_eq!(break_long_tokens("", 40), "");
        assert_eq!(
            break_long_tokens("short tokens only here", 40),
            "short tokens only here"
        );
        assert_eq!(
            break_long_tokens("exactly-forty-characters-are-fine-ok!", 40),
            "exactly-forty-characters-are-fine-ok!"
        );
    }

    #[test]
    fn break_long_tokens_splits_long_runs_every_max() {
        let s = "a".repeat(100);
        let broken = break_long_tokens(&s, 40);
        assert_eq!(broken.chars().filter(|c| *c == '\u{200b}').count(), 2);
        assert_eq!(broken.replace('\u{200b}', ""), s);
        for run in broken.split('\u{200b}') {
            assert!(run.chars().count() <= 40);
        }
    }

    #[test]
    fn break_long_tokens_wraps_a_live_url() {
        let url = "https://stealthseminarapp.com/?qa=2.216478160.73549554.1792024737-fb4c0a7b8d9e0f1a2b3c4d5e6f7a8b9c";
        let broken = break_long_tokens(url, 40);
        assert!(broken.contains('\u{200b}'));
        assert_eq!(broken.replace('\u{200b}', ""), url);
        let line = format!("see {url} today");
        let broken = break_long_tokens(&line, 40);
        assert_eq!(broken.replace('\u{200b}', ""), line);
        assert!(broken.contains("see "));
        assert!(broken.ends_with(" today"));
    }

    #[test]
    fn break_long_tokens_zero_max_is_noop() {
        let s = "a".repeat(100);
        assert_eq!(break_long_tokens(&s, 0), s);
    }

    #[test]
    fn audit63_script_and_style_subtrees_stay_removed() {
        fn plain_text(html: &str) -> String {
            html_to_spans(html)
                .iter()
                .map(|s| s.text.as_str())
                .collect::<Vec<_>>()
                .join("")
        }
        assert!(!plain_text("<p>a</p><script>alert(1)</script>").contains("alert"));
        assert!(!plain_text("<p>a</p><style>p{color:red}</style>").contains("color"));
    }
}
