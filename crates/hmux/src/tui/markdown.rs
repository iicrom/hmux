use crate::tui::theme::Theme;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use regex::Regex;
use std::sync::OnceLock;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

fn ansi_escape_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\x1b(?:\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|P[^\x1b]*\x1b\\|[@-Z\\-_])")
            .expect("valid ANSI regex")
    })
}

/// Strip raw ANSI escape sequences, `\r`, and control characters (keeping `\n`)
/// and expand `\t` into 4 spaces so terminal cell widths never desync inside `tmux`.
pub fn sanitize_terminal_text(raw: &str) -> String {
    let stripped = ansi_escape_regex().replace_all(raw, "");
    let mut out = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        match ch {
            '\r' => {}
            '\t' => out.push_str("    "),
            '\n' => out.push('\n'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

pub fn wrap_plain_text(raw: &str, width: usize) -> Vec<String> {
    let max_w = width.max(1);
    let clean = sanitize_terminal_text(raw);
    let mut out = Vec::new();
    for raw_line in clean.split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut cur_w = 0usize;
        for ch in raw_line.chars() {
            let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
            if cur_w + cw > max_w && cur_w > 0 {
                out.push(std::mem::take(&mut cur));
                cur_w = 0;
            }
            cur.push(ch);
            cur_w += cw;
        }
        out.push(cur);
    }
    out
}

pub fn truncate_to_width(raw: &str, max_width: usize) -> String {
    let clean = sanitize_terminal_text(raw).replace('\n', " ");
    if UnicodeWidthStr::width(clean.as_str()) <= max_width {
        return clean;
    }
    if max_width == 0 {
        return String::new();
    }
    if max_width == 1 {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut w = 0usize;
    for ch in clean.chars() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if w + cw + 1 > max_width {
            out.push('…');
            break;
        }
        out.push(ch);
        w += cw;
    }
    out
}

pub fn wrap_styled_spans(
    spans: Vec<Span<'static>>,
    width: usize,
    first_prefix: Option<Span<'static>>,
    cont_prefix: Option<Span<'static>>,
) -> Vec<Line<'static>> {
    let max_w = width.max(1);
    let first_w = first_prefix
        .as_ref()
        .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
        .unwrap_or(0);
    let cont_w = cont_prefix
        .as_ref()
        .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
        .unwrap_or(0);

    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut cur_spans: Vec<Span<'static>> = Vec::new();
    let mut cur_w = 0usize;

    let start_line = |is_first: bool,
                      cur_spans: &mut Vec<Span<'static>>,
                      cur_w: &mut usize| {
        cur_spans.clear();
        if is_first {
            if let Some(p) = &first_prefix {
                cur_spans.push(p.clone());
                *cur_w = first_w;
                return;
            }
        } else if let Some(p) = &cont_prefix {
            cur_spans.push(p.clone());
            *cur_w = cont_w;
            return;
        }
        *cur_w = 0;
    };

    start_line(true, &mut cur_spans, &mut cur_w);

    for span in spans {
        let style = span.style;
        let text = sanitize_terminal_text(span.content.as_ref());
        let mut first_segment = true;
        for segment in text.split('\n') {
            if !first_segment {
                lines.push(Line::from(std::mem::take(&mut cur_spans)));
                start_line(false, &mut cur_spans, &mut cur_w);
            }
            first_segment = false;

            let mut chunk = String::new();
            for ch in segment.chars() {
                let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
                if cur_w + cw > max_w && cur_w > if lines.is_empty() { first_w } else { cont_w } {
                    if !chunk.is_empty() {
                        cur_spans.push(Span::styled(std::mem::take(&mut chunk), style));
                    }
                    lines.push(Line::from(std::mem::take(&mut cur_spans)));
                    start_line(false, &mut cur_spans, &mut cur_w);
                }
                chunk.push(ch);
                cur_w += cw;
            }
            if !chunk.is_empty() {
                cur_spans.push(Span::styled(chunk, style));
            }
        }
    }

    if !cur_spans.is_empty() || lines.is_empty() {
        lines.push(Line::from(cur_spans));
    }

    lines
}

#[derive(Debug, Clone)]
enum ListKind {
    Unordered,
    Ordered(u64),
}

struct TableBuilder {
    alignments: Vec<Alignment>,
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    current_row: Vec<String>,
    current_cell: String,
    in_head: bool,
}

impl TableBuilder {
    fn new(alignments: Vec<Alignment>) -> Self {
        Self {
            alignments,
            headers: Vec::new(),
            rows: Vec::new(),
            current_row: Vec::new(),
            current_cell: String::new(),
            in_head: false,
        }
    }

    fn render(self, max_width: usize, theme: &Theme) -> Vec<Line<'static>> {
        let col_count = self
            .headers
            .len()
            .max(self.rows.iter().map(|r| r.len()).max().unwrap_or(0));
        if col_count == 0 {
            return Vec::new();
        }

        let mut col_widths = vec![1usize; col_count];
        for (i, h) in self.headers.iter().enumerate() {
            col_widths[i] = col_widths[i].max(UnicodeWidthStr::width(h.as_str()));
        }
        for row in &self.rows {
            for (i, cell) in row.iter().enumerate() {
                col_widths[i] = col_widths[i].max(UnicodeWidthStr::width(cell.as_str()));
            }
        }

        // Shrink columns proportionally if wider than viewport.
        let overhead = 1 + col_count * 3;
        let available = max_width.saturating_sub(overhead).max(col_count * 3);
        let total_w: usize = col_widths.iter().sum();
        if total_w > available {
            for w in &mut col_widths {
                let scaled = (*w * available / total_w).max(3);
                *w = scaled;
            }
        }

        let border_style = Style::default().fg(theme.border_subtle);
        let header_style = Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD);
        let cell_style = Style::default().fg(theme.text_primary);

        let make_rule = |left: &str, mid: &str, right: &str| -> Line<'static> {
            let mut s = String::from(left);
            for (i, w) in col_widths.iter().enumerate() {
                s.push_str(&"─".repeat(*w + 2));
                if i + 1 < col_count {
                    s.push_str(mid);
                }
            }
            s.push_str(right);
            Line::from(Span::styled(s, border_style))
        };

        let format_row = |cells: &[String], style: Style| -> Line<'static> {
            let mut spans = Vec::new();
            spans.push(Span::styled("│", border_style));
            for (i, &w) in col_widths.iter().enumerate() {
                let raw = cells.get(i).map(|s| s.as_str()).unwrap_or("");
                let clipped = truncate_to_width(raw, w);
                let cw = UnicodeWidthStr::width(clipped.as_str());
                let pad = w.saturating_sub(cw);
                let align = self.alignments.get(i).copied().unwrap_or(Alignment::None);
                let formatted = match align {
                    Alignment::Right => format!(" {}{} ", " ".repeat(pad), clipped),
                    Alignment::Center => {
                        let lp = pad / 2;
                        let rp = pad - lp;
                        format!(" {}{}{} ", " ".repeat(lp), clipped, " ".repeat(rp))
                    }
                    _ => format!(" {}{} ", clipped, " ".repeat(pad)),
                };
                spans.push(Span::styled(formatted, style));
                spans.push(Span::styled("│", border_style));
            }
            Line::from(spans)
        };

        let mut out = Vec::new();
        out.push(make_rule("┌", "┬", "┐"));
        if !self.headers.is_empty() {
            out.push(format_row(&self.headers, header_style));
            out.push(make_rule("├", "┼", "┤"));
        }
        for row in &self.rows {
            out.push(format_row(row, cell_style));
        }
        out.push(make_rule("└", "┴", "┘"));
        out
    }
}

pub fn render_markdown(md: &str, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let clean_md = sanitize_terminal_text(md);
    let max_w = width.max(12);
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(&clean_md, options);

    let mut out: Vec<Line<'static>> = Vec::new();
    let mut style_stack: Vec<Style> = vec![Style::default().fg(theme.text_primary)];
    let mut cur_spans: Vec<Span<'static>> = Vec::new();

    let mut in_code_block = false;
    let mut code_lang = String::new();
    let mut code_buf = String::new();
    let mut blockquote_depth = 0usize;
    let mut list_stack: Vec<ListKind> = Vec::new();
    let mut pending_list_prefix: Option<String> = None;
    let mut heading_level: Option<HeadingLevel> = None;
    let mut link_url_stack: Vec<String> = Vec::new();
    let mut table_builder: Option<TableBuilder> = None;

    let current_style = |stack: &[Style]| -> Style {
        stack.last().copied().unwrap_or_default()
    };

    let flush_paragraph = |cur_spans: &mut Vec<Span<'static>>,
                           out: &mut Vec<Line<'static>>,
                           blockquote_depth: usize,
                           pending_prefix: &mut Option<String>,
                           list_depth: usize,
                           theme: &Theme| {
        if cur_spans.is_empty() {
            return;
        }
        let spans = std::mem::take(cur_spans);
        let mut first_prefix_str = String::new();
        let mut cont_prefix_str = String::new();
        if blockquote_depth > 0 {
            let bar = "│ ".repeat(blockquote_depth);
            first_prefix_str.push_str(&bar);
            cont_prefix_str.push_str(&bar);
        }
        if let Some(prefix) = pending_prefix.take() {
            let indent = "  ".repeat(list_depth.saturating_sub(1));
            first_prefix_str.push_str(&indent);
            first_prefix_str.push_str(&prefix);
            let pw = UnicodeWidthStr::width(prefix.as_str());
            cont_prefix_str.push_str(&indent);
            cont_prefix_str.push_str(&" ".repeat(pw));
        } else if list_depth > 0 {
            let indent = "  ".repeat(list_depth);
            first_prefix_str.push_str(&indent);
            cont_prefix_str.push_str(&indent);
        }

        let p_style = if blockquote_depth > 0 {
            Style::default().fg(theme.accent)
        } else {
            Style::default().fg(theme.text_muted)
        };
        let first_prefix = if first_prefix_str.is_empty() {
            None
        } else {
            Some(Span::styled(first_prefix_str, p_style))
        };
        let cont_prefix = if cont_prefix_str.is_empty() {
            None
        } else {
            Some(Span::styled(cont_prefix_str, p_style))
        };

        out.extend(wrap_styled_spans(spans, max_w, first_prefix, cont_prefix));
    };

    for event in parser {
        if let Some(tb) = table_builder.as_mut() {
            match event {
                Event::Start(Tag::TableHead) => {
                    tb.in_head = true;
                    tb.current_row.clear();
                }
                Event::End(TagEnd::TableHead) => {
                    tb.headers = std::mem::take(&mut tb.current_row);
                    tb.in_head = false;
                }
                Event::Start(Tag::TableRow) => {
                    tb.current_row.clear();
                }
                Event::End(TagEnd::TableRow) => {
                    if !tb.in_head {
                        tb.rows.push(std::mem::take(&mut tb.current_row));
                    }
                }
                Event::Start(Tag::TableCell) => {
                    tb.current_cell.clear();
                }
                Event::End(TagEnd::TableCell) => {
                    tb.current_row.push(std::mem::take(&mut tb.current_cell));
                }
                Event::Text(t) | Event::Code(t) => {
                    tb.current_cell.push_str(&t);
                }
                Event::SoftBreak | Event::HardBreak => {
                    tb.current_cell.push(' ');
                }
                Event::End(TagEnd::Table) => {
                    let finished = table_builder.take().unwrap();
                    out.extend(finished.render(max_w, theme));
                    out.push(Line::default());
                }
                _ => {}
            }
            continue;
        }

        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {}
                Tag::Heading { level, .. } => {
                    heading_level = Some(level);
                    let marker = match level {
                        HeadingLevel::H1 => "# ",
                        HeadingLevel::H2 => "## ",
                        HeadingLevel::H3 => "### ",
                        _ => "#### ",
                    };
                    let style = Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD);
                    style_stack.push(style);
                    cur_spans.push(Span::styled(marker.to_string(), style));
                }
                Tag::BlockQuote(_) => {
                    blockquote_depth += 1;
                    let base = current_style(&style_stack).fg(theme.text_secondary).add_modifier(Modifier::ITALIC);
                    style_stack.push(base);
                }
                Tag::CodeBlock(kind) => {
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                    in_code_block = true;
                    code_buf.clear();
                    code_lang = match kind {
                        CodeBlockKind::Fenced(lang) => lang.trim().to_string(),
                        CodeBlockKind::Indented => "text".to_string(),
                    };
                }
                Tag::List(start) => {
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                    match start {
                        Some(n) => list_stack.push(ListKind::Ordered(n)),
                        None => list_stack.push(ListKind::Unordered),
                    }
                }
                Tag::Item => {
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                    if let Some(last) = list_stack.last_mut() {
                        match last {
                            ListKind::Unordered => {
                                pending_list_prefix = Some("• ".to_string());
                            }
                            ListKind::Ordered(n) => {
                                pending_list_prefix = Some(format!("{n}. "));
                                *n += 1;
                            }
                        }
                    }
                }
                Tag::Table(alignments) => {
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                    table_builder = Some(TableBuilder::new(alignments));
                }
                Tag::Emphasis => {
                    style_stack.push(current_style(&style_stack).add_modifier(Modifier::ITALIC));
                }
                Tag::Strong => {
                    style_stack.push(current_style(&style_stack).add_modifier(Modifier::BOLD));
                }
                Tag::Strikethrough => {
                    style_stack.push(
                        current_style(&style_stack)
                            .add_modifier(Modifier::CROSSED_OUT)
                            .fg(theme.text_muted),
                    );
                }
                Tag::Link { dest_url, .. } => {
                    link_url_stack.push(dest_url.to_string());
                    style_stack.push(
                        current_style(&style_stack)
                            .fg(theme.accent_secondary)
                            .add_modifier(Modifier::UNDERLINED),
                    );
                }
                _ => {}
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::Paragraph => {
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                    if list_stack.is_empty() {
                        out.push(Line::default());
                    }
                }
                TagEnd::Heading(_) => {
                    style_stack.pop();
                    heading_level = None;
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                    out.push(Line::default());
                }
                TagEnd::BlockQuote(_) => {
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                    blockquote_depth = blockquote_depth.saturating_sub(1);
                    style_stack.pop();
                    if blockquote_depth == 0 {
                        out.push(Line::default());
                    }
                }
                TagEnd::CodeBlock => {
                    in_code_block = false;
                    let lang_label = if code_lang.is_empty() {
                        "code"
                    } else {
                        code_lang.as_str()
                    };
                    let header_w = max_w.saturating_sub(4);
                    let label_w = UnicodeWidthStr::width(lang_label);
                    let bar = "─".repeat(header_w.saturating_sub(label_w + 2));
                    out.push(Line::from(vec![
                        Span::styled("┌─ ", Style::default().fg(theme.border_subtle)),
                        Span::styled(
                            lang_label.to_uppercase(),
                            Style::default()
                                .fg(theme.accent_secondary)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(format!(" {bar}┐"), Style::default().fg(theme.border_subtle)),
                    ]));

                    let code_bg = theme.bg_code;
                    let code_fg = if matches!(theme.mode, crate::tui::theme::ThemeMode::Light) {
                        ratatui::style::Color::Indexed(252)
                    } else {
                        theme.text_primary
                    };
                    let code_style = Style::default().fg(code_fg).bg(code_bg);
                    let border_style = Style::default().fg(theme.border_subtle);
                    let inner_w = max_w.saturating_sub(4).max(8);

                    let trimmed = code_buf.trim_end_matches('\n');
                    for raw_line in trimmed.split('\n') {
                        for wrapped in wrap_plain_text(raw_line, inner_w) {
                            let w = UnicodeWidthStr::width(wrapped.as_str());
                            let pad = " ".repeat(inner_w.saturating_sub(w));
                            out.push(Line::from(vec![
                                Span::styled("│ ", border_style),
                                Span::styled(format!("{wrapped}{pad}"), code_style),
                                Span::styled(" │", border_style),
                            ]));
                        }
                    }

                    out.push(Line::from(Span::styled(
                        format!("└{}┘", "─".repeat(max_w.saturating_sub(2))),
                        border_style,
                    )));
                    out.push(Line::default());
                    code_buf.clear();
                    code_lang.clear();
                }
                TagEnd::List(_) => {
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                    list_stack.pop();
                    if list_stack.is_empty() {
                        out.push(Line::default());
                    }
                }
                TagEnd::Item => {
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                }
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                    style_stack.pop();
                }
                TagEnd::Link => {
                    style_stack.pop();
                    if let Some(url) = link_url_stack.pop()
                        && !url.is_empty()
                    {
                        cur_spans.push(Span::styled(
                            format!(" ({url})"),
                            Style::default().fg(theme.text_muted),
                        ));
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
                if in_code_block {
                    code_buf.push_str(&text);
                } else {
                    let style = if heading_level.is_some() {
                        current_style(&style_stack)
                    } else {
                        current_style(&style_stack)
                    };
                    cur_spans.push(Span::styled(text.to_string(), style));
                }
            }
            Event::Code(code) => {
                if in_code_block {
                    code_buf.push_str(&code);
                } else {
                    cur_spans.push(Span::styled(
                        format!("`{code}`"),
                        Style::default()
                            .fg(theme.accent_secondary)
                            .bg(theme.bg_surface),
                    ));
                }
            }
            Event::TaskListMarker(checked) => {
                let mark = if checked { "[✓] " } else { "[ ] " };
                let color = if checked {
                    theme.status_idle
                } else {
                    theme.text_muted
                };
                cur_spans.push(Span::styled(
                    mark.to_string(),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ));
            }
            Event::SoftBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    cur_spans.push(Span::styled(" ", current_style(&style_stack)));
                }
            }
            Event::HardBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    flush_paragraph(
                        &mut cur_spans,
                        &mut out,
                        blockquote_depth,
                        &mut pending_list_prefix,
                        list_stack.len(),
                        theme,
                    );
                }
            }
            Event::Rule => {
                flush_paragraph(
                    &mut cur_spans,
                    &mut out,
                    blockquote_depth,
                    &mut pending_list_prefix,
                    list_stack.len(),
                    theme,
                );
                out.push(Line::from(Span::styled(
                    "─".repeat(max_w.min(64)),
                    Style::default().fg(theme.border_subtle),
                )));
                out.push(Line::default());
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                if in_code_block {
                    code_buf.push_str(&html);
                } else {
                    cur_spans.push(Span::styled(
                        html.to_string(),
                        Style::default().fg(theme.text_muted),
                    ));
                }
            }
            Event::InlineMath(m) | Event::DisplayMath(m) => {
                cur_spans.push(Span::styled(m.to_string(), current_style(&style_stack)));
            }
            Event::FootnoteReference(f) => {
                cur_spans.push(Span::styled(
                    format!("[^{f}]"),
                    Style::default().fg(theme.accent),
                ));
            }
        }
    }

    flush_paragraph(
        &mut cur_spans,
        &mut out,
        blockquote_depth,
        &mut pending_list_prefix,
        list_stack.len(),
        theme,
    );

    while out.last().is_some_and(|l| l.spans.is_empty()) {
        out.pop();
    }
    if out.is_empty() {
        out.push(Line::default());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::theme::{ColorProfile, ThemeMode};

    #[test]
    fn sanitizes_ansi_tabs_and_cr() {
        let dirty = "\x1b[31mError\x1b[0m\tline1\r\n\x1b]0;title\x07ok";
        assert_eq!(sanitize_terminal_text(dirty), "Error    line1\nok");
    }

    #[test]
    fn renders_gfm_table_and_code_block() {
        let theme = Theme::from_mode(ThemeMode::Dark, ColorProfile::Ansi256);
        let md = "# 标题\n\n| Name | Status |\n| --- | --- |\n| Claude | ok |\n\n```rust\nfn main() {}\n```\n";
        let lines = render_markdown(md, 48, &theme);
        let joined: String = lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("# 标题"));
        assert!(joined.contains("┌"));
        assert!(joined.contains("Claude"));
        assert!(joined.contains("RUST"));
        assert!(joined.contains("fn main() {}"));
    }
}
