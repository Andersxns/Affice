//! Markdown (CommonMark subset plus GFM tables, task lists and strikethrough).

use crate::model::*;

pub fn read(src: &str) -> Document {
    let src = src.replace("\r\n", "\n");
    let lines: Vec<&str> = src.split('\n').collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0;
    let mut para: Vec<String> = Vec::new();
    let flush = |para: &mut Vec<String>, blocks: &mut Vec<Block>| {
        if !para.is_empty() {
            let text = para.join(" ");
            let mut p = Paragraph::default();
            p.runs = inline(text.trim());
            blocks.push(Block::Para(p));
            para.clear();
        }
    };
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_end();
        let trimmed = t.trim_start();
        let indent = t.len() - trimmed.len();
        if trimmed.is_empty() {
            flush(&mut para, &mut blocks);
            i += 1;
            continue;
        }
        // fenced code
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            flush(&mut para, &mut blocks);
            let fence = &trimmed[..3];
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) {
                blocks.push(Block::Para(Paragraph::styled(ParaStyle::Code, lines[i])));
                i += 1;
            }
            i += 1;
            continue;
        }
        // headings
        if let Some(level) = heading_level(trimmed) {
            flush(&mut para, &mut blocks);
            let text = trimmed[level as usize..].trim().trim_end_matches('#').trim();
            let mut p = Paragraph::styled(ParaStyle::heading(level), "");
            p.runs = inline(text);
            blocks.push(Block::Para(p));
            i += 1;
            continue;
        }
        // setext headings
        if !para.is_empty() && (trimmed.chars().all(|c| c == '=') || trimmed.chars().all(|c| c == '-')) && trimmed.len() >= 2 {
            let text = para.join(" ");
            para.clear();
            let mut p = Paragraph::styled(if trimmed.starts_with('=') { ParaStyle::H1 } else { ParaStyle::H2 }, "");
            p.runs = inline(&text);
            blocks.push(Block::Para(p));
            i += 1;
            continue;
        }
        // rules
        let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.len() >= 3 && (compact.chars().all(|c| c == '-') || compact.chars().all(|c| c == '*') || compact.chars().all(|c| c == '_')) {
            flush(&mut para, &mut blocks);
            blocks.push(Block::Rule);
            i += 1;
            continue;
        }
        // tables
        if trimmed.starts_with('|') && i + 1 < lines.len() && is_table_sep(lines[i + 1]) {
            flush(&mut para, &mut blocks);
            let mut t = Table { header: true, ..Table::new(0, 0) };
            t.rows.push(table_row(trimmed));
            i += 2;
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                t.rows.push(table_row(lines[i].trim()));
                i += 1;
            }
            t.normalize();
            blocks.push(Block::Table(t));
            continue;
        }
        // block quote
        if let Some(q) = trimmed.strip_prefix('>') {
            flush(&mut para, &mut blocks);
            let mut p = Paragraph::styled(ParaStyle::Quote, "");
            p.runs = inline(q.trim());
            blocks.push(Block::Para(p));
            i += 1;
            continue;
        }
        // lists
        if let Some((kind, rest)) = list_item(trimmed) {
            flush(&mut para, &mut blocks);
            let mut p = Paragraph::default();
            let mut rest = rest;
            if let Some(r) = rest.strip_prefix("[ ] ") {
                p.checked = Some(false);
                rest = r;
            } else if let Some(r) = rest.strip_prefix("[x] ").or_else(|| rest.strip_prefix("[X] ")) {
                p.checked = Some(true);
                rest = r;
            }
            p.list = Some(ListInfo { kind, level: (indent / 2).min(8) as u8 });
            p.runs = inline(rest);
            blocks.push(Block::Para(p));
            i += 1;
            continue;
        }
        // images on their own line
        if trimmed.starts_with("![") {
            if let Some(img) = image_line(trimmed) {
                flush(&mut para, &mut blocks);
                blocks.push(img);
                i += 1;
                continue;
            }
        }
        if indent >= 4 && para.is_empty() {
            blocks.push(Block::Para(Paragraph::styled(ParaStyle::Code, &line[4.min(line.len())..])));
            i += 1;
            continue;
        }
        para.push(trimmed.to_string());
        if t.ends_with("  ") {
            flush(&mut para, &mut blocks);
        }
        i += 1;
    }
    flush(&mut para, &mut blocks);
    let mut d = Document { blocks, ..Default::default() };
    d.ensure_editable();
    d
}

fn heading_level(t: &str) -> Option<u8> {
    let n = t.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&n) && (t.len() == n || t[n..].starts_with(' ')) {
        Some(n as u8)
    } else {
        None
    }
}

fn is_table_sep(l: &str) -> bool {
    let t = l.trim();
    t.starts_with('|') && t.contains('-') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

fn table_row(l: &str) -> Vec<TableCell> {
    let inner = l.trim().trim_start_matches('|').trim_end_matches('|');
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            cur.push('|');
            chars.next();
        } else if c == '|' {
            cells.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    cells.push(cur);
    cells
        .into_iter()
        .map(|c| {
            let mut p = Paragraph::default();
            p.runs = inline(c.trim());
            TableCell { paras: vec![p], ..Default::default() }
        })
        .collect()
}

fn list_item(t: &str) -> Option<(ListKind, &str)> {
    for m in ["- ", "* ", "+ "] {
        if let Some(r) = t.strip_prefix(m) {
            return Some((ListKind::Bullet, r));
        }
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < 10 {
        let r = &t[digits..];
        if let Some(r) = r.strip_prefix(". ").or_else(|| r.strip_prefix(") ")) {
            return Some((ListKind::Number, r));
        }
    }
    None
}

fn image_line(t: &str) -> Option<Block> {
    let close = t.find("](")?;
    let alt = &t[2..close];
    let end = t[close..].find(')')? + close;
    let url = t[close + 2..end].split_whitespace().next().unwrap_or("");
    let data = super::html::data_uri(url)?;
    let mut img = Image::from_bytes(data, 468.0);
    img.alt = alt.into();
    Some(Block::Image(img))
}

/// Parses inline markup: emphasis, strong, code, strike, links.
pub fn inline(s: &str) -> Vec<Run> {
    let mut p = Paragraph::default();
    let mut fmt = CharFmt::default();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut buf = String::new();
    macro_rules! flush {
        () => {
            if !buf.is_empty() {
                let n = p.len();
                p.insert(n, &buf, &fmt);
                buf.clear();
            }
        };
    }
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            '\\' if next.is_some_and(|n| n.is_ascii_punctuation()) => {
                buf.push(next.unwrap());
                i += 2;
            }
            '`' => {
                if let Some(end) = chars[i + 1..].iter().position(|&x| x == '`') {
                    flush!();
                    let code: String = chars[i + 1..i + 1 + end].iter().collect();
                    let n = p.len();
                    p.insert(n, &code, &CharFmt { code: true, font: Some("Liberation Mono".into()), ..fmt.clone() });
                    i += end + 2;
                } else {
                    buf.push(c);
                    i += 1;
                }
            }
            '*' | '_' if next == Some(c) => {
                flush!();
                fmt.bold = !fmt.bold;
                i += 2;
            }
            '*' | '_' => {
                // underscores inside words are literal
                let word_inside = c == '_' && i > 0 && chars[i - 1].is_alphanumeric() && next.is_some_and(|n| n.is_alphanumeric());
                let opens = next.is_some_and(|n| !n.is_whitespace());
                let closes = i > 0 && !chars[i - 1].is_whitespace();
                if !word_inside && ((fmt.italic && closes) || (!fmt.italic && opens)) {
                    flush!();
                    fmt.italic = !fmt.italic;
                } else {
                    buf.push(c);
                }
                i += 1;
            }
            '~' if next == Some('~') => {
                flush!();
                fmt.strike = !fmt.strike;
                i += 2;
            }
            '[' => {
                // [text](url)
                let rest: String = chars[i..].iter().collect();
                if let Some(close) = rest.find("](") {
                    if let Some(end) = rest[close..].find(')') {
                        let label = &rest[1..close];
                        let url = rest[close + 2..close + end].split_whitespace().next().unwrap_or("").to_string();
                        flush!();
                        let mut lf = fmt.clone();
                        lf.link = Some(url);
                        for r in inline(label) {
                            let n = p.len();
                            let mut f = r.fmt;
                            f.link = lf.link.clone();
                            f.bold |= fmt.bold;
                            f.italic |= fmt.italic;
                            p.insert(n, &r.text, &f);
                        }
                        i += rest[..close + end + 1].chars().count();
                        continue;
                    }
                }
                buf.push(c);
                i += 1;
            }
            '<' => {
                let rest: String = chars[i..].iter().collect();
                if let Some(end) = rest.find('>') {
                    let inner = &rest[1..end];
                    if inner.starts_with("http") || inner.contains('@') && !inner.contains(' ') {
                        flush!();
                        let n = p.len();
                        p.insert(
                            n,
                            inner,
                            &CharFmt {
                                link: Some(if inner.contains('@') && !inner.starts_with("http") { format!("mailto:{inner}") } else { inner.into() }),
                                ..fmt.clone()
                            },
                        );
                        i += end + 1;
                        continue;
                    }
                }
                buf.push(c);
                i += 1;
            }
            _ => {
                buf.push(c);
                i += 1;
            }
        }
    }
    flush!();
    p.runs
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '*' | '_' | '`' | '[' | ']' | '\\' | '<') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn runs_md(runs: &[Run]) -> String {
    let mut out = String::new();
    for r in runs {
        if r.text.is_empty() {
            continue;
        }
        let f = &r.fmt;
        let text = r.text.replace('\n', "  \n");
        let lead = text.len() - text.trim_start().len();
        let trail = text.len() - text.trim_end().len();
        let core = text.trim();
        if core.is_empty() {
            out.push_str(&text);
            continue;
        }
        let mut s = if f.code { format!("`{core}`") } else { escape(core) };
        if f.strike {
            s = format!("~~{s}~~");
        }
        if f.italic {
            s = format!("*{s}*");
        }
        if f.bold {
            s = format!("**{s}**");
        }
        if let Some(l) = &f.link {
            s = format!("[{s}]({})", l.replace(' ', "%20"));
        }
        out.push_str(&text[..lead]);
        out.push_str(&s);
        out.push_str(&text[text.len() - trail..]);
    }
    out
}

pub fn write(doc: &Document) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut prev_list = false;
    let mut prev_code = false;
    let mut top_kind: Option<ListKind> = None;
    let nums = doc.list_numbers();
    for (bi, b) in doc.blocks.iter().enumerate() {
        match b {
            Block::Para(p) => {
                if prev_code && p.style != ParaStyle::Code {
                    out.push("```".into());
                    out.push(String::new());
                }
                let body = runs_md(&p.runs);
                match (p.style, p.list) {
                    (ParaStyle::Code, _) => {
                        if !prev_code {
                            out.push("```".into());
                        }
                        out.push(p.text());
                        prev_code = true;
                        prev_list = false;
                        continue;
                    }
                    (_, Some(l)) => {
                        let ind = "  ".repeat(l.level as usize);
                        let marker = match l.kind {
                            ListKind::Bullet => "-".to_string(),
                            ListKind::Number => format!("{}.", nums[bi].as_deref().unwrap_or("1.").trim_end_matches('.').parse::<u32>().unwrap_or(1)),
                        };
                        let check = match p.checked {
                            Some(true) => "[x] ",
                            Some(false) => "[ ] ",
                            None => "",
                        };
                        out.push(format!("{ind}{marker} {check}{body}"));
                        prev_list = true;
                        prev_code = false;
                        if l.level == 0 {
                            top_kind = Some(l.kind);
                        }
                        let next_list = doc.blocks.get(bi + 1).and_then(|b| b.para()).and_then(|p| p.list);
                        let kind_switch = matches!((top_kind, next_list), (Some(k), Some(n)) if n.level == 0 && n.kind != k);
                        if next_list.is_none() || kind_switch {
                            out.push(String::new());
                            prev_list = false;
                        }
                        continue;
                    }
                    (ParaStyle::Title, _) | (ParaStyle::H1, _) => out.push(format!("# {body}")),
                    (s, _) if s.heading_level().is_some() => out.push(format!("{} {body}", "#".repeat(s.heading_level().unwrap() as usize))),
                    (ParaStyle::Subtitle, _) => out.push(format!("*{}*", body)),
                    (ParaStyle::Quote, _) => out.push(format!("> {body}")),
                    _ => {
                        if body.trim().is_empty() {
                            prev_code = false;
                            continue;
                        }
                        out.push(body)
                    }
                }
                prev_code = false;
                prev_list = false;
                out.push(String::new());
            }
            other => {
                if prev_code {
                    out.push("```".into());
                    out.push(String::new());
                    prev_code = false;
                }
                if prev_list {
                    out.push(String::new());
                    prev_list = false;
                }
                match other {
                    Block::Table(t) => {
                        let cell = |c: &TableCell| c.paras.iter().map(|p| runs_md(&p.runs).replace('|', "\\|")).collect::<Vec<_>>().join("<br>");
                        for (ri, r) in t.rows.iter().enumerate() {
                            out.push(format!("| {} |", r.iter().map(cell).collect::<Vec<_>>().join(" | ")));
                            if ri == 0 {
                                out.push(format!("|{}|", vec![" --- "; r.len()].join("|")));
                            }
                        }
                        out.push(String::new());
                    }
                    Block::Image(img) => {
                        use base64::Engine;
                        out.push(format!("![{}](data:{};base64,{})", img.alt, img.mime(), base64::engine::general_purpose::STANDARD.encode(&img.data)));
                        out.push(String::new());
                    }
                    Block::PageBreak | Block::Rule => {
                        out.push("---".into());
                        out.push(String::new());
                    }
                    Block::Para(_) => {}
                }
            }
        }
    }
    if prev_code {
        out.push("```".into());
    }
    let mut s = out.join("\n");
    while s.ends_with("\n\n") {
        s.pop();
    }
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let src = "# Title here\n\nSome **bold** and *italic* text with `code` and a [link](https://x.org).\n\n- one\n- two\n  - nested\n\n1. first\n2. second\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n```\nlet x = 1;\n```\n";
        let d = read(src);
        let p = d.blocks[1].para().unwrap();
        assert!(p.runs.iter().any(|r| r.fmt.bold && r.text == "bold"));
        assert!(p.runs.iter().any(|r| r.fmt.link.as_deref() == Some("https://x.org")));
        assert_eq!(d.blocks[4].para().unwrap().list.unwrap().level, 1);
        assert!(matches!(d.blocks[7], Block::Table(_)));
        let out = write(&d);
        assert_eq!(out, src);
    }
}
