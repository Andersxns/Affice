//! Rich Text Format reader and writer.

use crate::model::*;
use affice_core::Color;

#[derive(Clone, Default)]
struct State {
    fmt: CharFmt,
    skip: bool,
    dest: Dest,
    uc: usize,
    font_idx: Option<i32>,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Dest {
    #[default]
    Body,
    FontTable,
    ColorTable,
    StyleSheet,
    Info(InfoField),
    Pict,
    FieldInst,
    FieldResult,
    ListText,
    Header,
    Footer,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum InfoField {
    #[default]
    None,
    Title,
    Author,
    Subject,
}

struct Parser {
    fonts: Vec<(i32, String)>,
    colors: Vec<Option<Color>>,
    styles: Vec<(i32, String)>,
    blocks: Vec<Block>,
    para: Paragraph,
    pending_style: Option<i32>,
    // tables
    in_table: bool,
    row: Vec<TableCell>,
    cell: Vec<Paragraph>,
    table: Option<Table>,
    // fields
    field_inst: String,
    field_link: Option<String>,
    // pictures
    pict_hex: String,
    pict_size: (f32, f32),
    pict_scale: (f32, f32),
    // other destinations
    font_name: String,
    color_cur: [Option<u8>; 3],
    style_name: String,
    style_idx: i32,
    info: (String, String, String),
    listtext: String,
    header: String,
    footer: String,
    list_level: Option<u8>,
}

impl Parser {
    fn emit(&mut self, s: &str, st: &State) {
        match st.dest {
            Dest::Body | Dest::FieldResult => {
                let mut f = st.fmt.clone();
                if let Some(fi) = st.font_idx {
                    if let Some((_, name)) = self.fonts.iter().find(|(i, _)| *i == fi) {
                        f.font = Some(super::html::map_font(name));
                    }
                }
                if st.dest == Dest::FieldResult {
                    f.link = self.field_link.clone();
                }
                let n = self.para.len();
                self.para.insert(n, s, &f);
            }
            Dest::FontTable => self.font_name.push_str(s),
            Dest::StyleSheet => self.style_name.push_str(s),
            Dest::Info(InfoField::Title) => self.info.0.push_str(s),
            Dest::Info(InfoField::Author) => self.info.1.push_str(s),
            Dest::Info(InfoField::Subject) => self.info.2.push_str(s),
            Dest::FieldInst => self.field_inst.push_str(s),
            Dest::Pict => self.pict_hex.push_str(s),
            Dest::ListText => self.listtext.push_str(s),
            Dest::Header => self.header.push_str(s),
            Dest::Footer => self.footer.push_str(s),
            _ => {}
        }
    }
    fn end_para(&mut self) {
        let mut p = std::mem::take(&mut self.para);
        let tmpl = p.clone_format();
        if let Some(s) = self.pending_style {
            if let Some((_, name)) = self.styles.iter().find(|(i, _)| *i == s) {
                if let Some(ps) = ParaStyle::from_name(name) {
                    p.style = ps;
                }
            }
        }
        if let Some(level) = self.list_level {
            let lt = self.listtext.trim();
            let kind = if lt.chars().any(|c| c.is_ascii_alphanumeric()) { ListKind::Number } else { ListKind::Bullet };
            p.list = Some(ListInfo { kind, level });
        }
        self.listtext.clear();
        if self.in_table {
            self.cell.push(p);
        } else {
            self.flush_table();
            self.blocks.push(Block::Para(p));
        }
        self.para = Paragraph { runs: vec![], page_break_before: false, ..tmpl };
    }
    fn flush_table(&mut self) {
        if let Some(mut t) = self.table.take() {
            t.normalize();
            self.blocks.push(Block::Table(t));
        }
    }
}

pub fn read(src: &str) -> Document {
    let b = src.as_bytes();
    let mut p = Parser {
        fonts: vec![],
        colors: vec![],
        styles: vec![],
        blocks: vec![],
        para: Paragraph::default(),
        pending_style: None,
        in_table: false,
        row: vec![],
        cell: vec![],
        table: None,
        field_inst: String::new(),
        field_link: None,
        pict_hex: String::new(),
        pict_size: (0.0, 0.0),
        pict_scale: (100.0, 100.0),
        font_name: String::new(),
        color_cur: [None; 3],
        style_name: String::new(),
        style_idx: 0,
        info: Default::default(),
        listtext: String::new(),
        header: String::new(),
        footer: String::new(),
        list_level: None,
    };
    let mut stack: Vec<State> = Vec::new();
    let mut st = State { uc: 1, ..Default::default() };
    let mut i = 0;
    let mut skip_chars = 0usize;
    let mut text = String::new();
    let mut doc = Document { blocks: vec![], ..Default::default() };
    let mut pending_dest_star = false;
    macro_rules! flush_text {
        () => {
            if !text.is_empty() {
                if !st.skip {
                    let t = std::mem::take(&mut text);
                    p.emit(&t, &st);
                } else {
                    text.clear();
                }
            }
        };
    }
    while i < b.len() {
        let c = b[i];
        match c {
            b'{' => {
                flush_text!();
                stack.push(st.clone());
                i += 1;
            }
            b'}' => {
                flush_text!();
                // closing a destination
                match st.dest {
                    Dest::FontTable if !p.font_name.is_empty() => {
                        let name = p.font_name.trim().trim_end_matches(';').trim().to_string();
                        if let Some(idx) = st.font_idx {
                            p.fonts.push((idx, name));
                        }
                        p.font_name.clear();
                    }
                    Dest::StyleSheet if !p.style_name.is_empty() => {
                        let name = p.style_name.trim().trim_end_matches(';').trim().to_string();
                        p.styles.push((p.style_idx, name));
                        p.style_name.clear();
                        p.style_idx = 0;
                    }
                    Dest::Pict => {
                        if stack.last().is_none_or(|s| s.dest != Dest::Pict) {
                            let hex: String = p.pict_hex.chars().filter(|c| c.is_ascii_hexdigit()).collect();
                            let data: Vec<u8> = (0..hex.len() / 2).filter_map(|k| u8::from_str_radix(&hex[k * 2..k * 2 + 2], 16).ok()).collect();
                            if Image::natural_size(&data).is_some() {
                                let mut img = Image::from_bytes(data, 468.0);
                                if p.pict_size.0 > 0.0 {
                                    img.width = p.pict_size.0 / 20.0 * p.pict_scale.0 / 100.0;
                                    img.height = p.pict_size.1 / 20.0 * p.pict_scale.1 / 100.0;
                                }
                                if !p.para.is_empty() {
                                    p.end_para();
                                }
                                p.flush_table();
                                p.blocks.push(Block::Image(img));
                            }
                            p.pict_hex.clear();
                            p.pict_size = (0.0, 0.0);
                            p.pict_scale = (100.0, 100.0);
                        }
                    }
                    Dest::FieldInst => {
                        if stack.last().is_none_or(|s| s.dest != Dest::FieldInst) {
                            let inst = p.field_inst.trim().to_string();
                            if let Some(rest) = inst.strip_prefix("HYPERLINK") {
                                let url = rest.trim().trim_start_matches("\\l").trim().trim_matches('"').split('"').next().unwrap_or("").to_string();
                                p.field_link = Some(url);
                            } else if inst.starts_with("PAGE") {
                                p.field_link = None;
                            }
                            p.field_inst.clear();
                        }
                    }
                    Dest::FieldResult => {
                        if stack.last().is_none_or(|s| s.dest != Dest::FieldResult) {
                            p.field_link = None;
                        }
                    }
                    _ => {}
                }
                if let Some(prev) = stack.pop() {
                    st = prev;
                }
                i += 1;
            }
            b'\\' => {
                flush_text!();
                i += 1;
                if i >= b.len() {
                    break;
                }
                let c2 = b[i];
                if c2.is_ascii_alphabetic() {
                    let ws = i;
                    while i < b.len() && b[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = &src[ws..i];
                    let ns = i;
                    if i < b.len() && (b[i] == b'-' || b[i].is_ascii_digit()) {
                        i += 1;
                        while i < b.len() && b[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let param: Option<i32> = src[ns..i].parse().ok();
                    if i < b.len() && b[i] == b' ' {
                        i += 1;
                    }
                    if skip_chars > 0 && word != "u" {
                        skip_chars -= 1;
                        continue;
                    }
                    let star = std::mem::take(&mut pending_dest_star);
                    control(word, param, star, &mut st, &mut p, &mut text, &mut skip_chars);
                } else {
                    i += 1;
                    match c2 {
                        b'\'' => {
                            if i + 2 <= b.len() {
                                if let Ok(v) = u8::from_str_radix(&src[i..i + 2], 16) {
                                    if skip_chars > 0 {
                                        skip_chars -= 1;
                                    } else {
                                        text.push(super::text::cp1252(v));
                                    }
                                }
                                i += 2;
                            }
                        }
                        b'*' => {
                            pending_dest_star = true;
                        }
                        b'~' => text.push('\u{a0}'),
                        b'_' => text.push('‑'),
                        b'-' => {}
                        b'\n' | b'\r' => {
                            if st.dest == Dest::Body || st.dest == Dest::FieldResult {
                                p.end_para();
                            }
                        }
                        other => text.push(other as char),
                    }
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                if pending_dest_star {
                    // an unknown \* destination: skip the group
                    pending_dest_star = false;
                }
                // UTF-8 safe: take a full char
                let ch = src[i..].chars().next().unwrap();
                if skip_chars > 0 {
                    skip_chars -= 1;
                } else {
                    text.push(ch);
                }
                i += ch.len_utf8();
            }
        }
    }
    flush_text!();
    if !p.para.is_empty() {
        p.end_para();
    }
    p.flush_table();
    doc.blocks = p.blocks;
    doc.settings.title = p.info.0.trim().into();
    doc.settings.author = p.info.1.trim().into();
    doc.settings.subject = p.info.2.trim().into();
    let hf = |s: &str| {
        let parts: Vec<&str> = s.trim().split('\t').collect();
        match parts.len() {
            0 | 1 => HeaderFooter { center: s.trim().into(), ..Default::default() },
            2 => HeaderFooter { left: parts[0].trim().into(), right: parts[1].trim().into(), ..Default::default() },
            _ => HeaderFooter { left: parts[0].trim().into(), center: parts[1].trim().into(), right: parts[2].trim().into() },
        }
    };
    if !p.header.trim().is_empty() {
        doc.settings.header = hf(&p.header);
    }
    if !p.footer.trim().is_empty() {
        doc.settings.footer = hf(&p.footer);
    }
    doc.ensure_editable();
    doc
}

fn control(word: &str, param: Option<i32>, star: bool, st: &mut State, p: &mut Parser, text: &mut String, skip_chars: &mut usize) {
    let on = param != Some(0);
    let body = matches!(st.dest, Dest::Body | Dest::FieldResult);
    match word {
        // destinations
        "fonttbl" => st.dest = Dest::FontTable,
        "colortbl" => {
            st.dest = Dest::ColorTable;
            p.colors.clear();
        }
        "stylesheet" => st.dest = Dest::StyleSheet,
        "info" => st.dest = Dest::Info(InfoField::None),
        "title" if matches!(st.dest, Dest::Info(_)) => st.dest = Dest::Info(InfoField::Title),
        "author" if matches!(st.dest, Dest::Info(_)) => st.dest = Dest::Info(InfoField::Author),
        "subject" if matches!(st.dest, Dest::Info(_)) => st.dest = Dest::Info(InfoField::Subject),
        "pict" => {
            st.dest = Dest::Pict;
            st.skip = false;
        }
        "shppict" => {
            st.skip = false;
        }
        "nonshppict" => st.skip = true,
        "fldinst" => st.dest = Dest::FieldInst,
        "fldrslt" => st.dest = Dest::FieldResult,
        "listtext" | "pntext" => st.dest = Dest::ListText,
        "header" | "headerr" => st.dest = Dest::Header,
        "footer" | "footerr" => st.dest = Dest::Footer,
        "headerl" | "headerf" | "footerl" | "footerf" | "footnote" | "annotation" | "object" | "bkmkstart" | "bkmkend" | "themedata" | "colorschememapping"
        | "latentstyles" | "datastore" | "xmlnstbl" | "listtable" | "listoverridetable" | "rsidtbl" | "generator" | "mmathPr" | "pgdsctbl" | "operator"
        | "company" | "creatim" | "revtim" | "printim" | "buptim" | "doccomm" | "keywords" | "category" | "manager" | "hlinkbase" | "userprops" | "docvar"
        | "fchars" | "lchars" | "pnseclvl" | "wgrffmtfilter" | "blipuid" | "sp" | "sn" | "sv" | "shpinst" => {
            st.skip = true;
            st.dest = Dest::Body;
            if word == "shpinst" {
                // pictures inside shapes are still pictures
                st.skip = false;
                st.dest = Dest::Body;
            }
        }
        _ if star && !matches!(word, "shppict" | "fldinst" | "listtext" | "pn") => {
            st.skip = true;
        }
        // tables in the destinations
        "f" if st.dest == Dest::FontTable => st.font_idx = param,
        "f" if body => st.font_idx = param,
        "red" if st.dest == Dest::ColorTable => p.color_cur[0] = param.map(|v| v as u8),
        "green" if st.dest == Dest::ColorTable => p.color_cur[1] = param.map(|v| v as u8),
        "blue" if st.dest == Dest::ColorTable => p.color_cur[2] = param.map(|v| v as u8),
        "s" if st.dest == Dest::StyleSheet => p.style_idx = param.unwrap_or(0),
        "s" if body => p.pending_style = param,
        // pictures
        "picwgoal" => p.pict_size.0 = param.unwrap_or(0) as f32,
        "pichgoal" => p.pict_size.1 = param.unwrap_or(0) as f32,
        "picscalex" => p.pict_scale.0 = param.unwrap_or(100) as f32,
        "picscaley" => p.pict_scale.1 = param.unwrap_or(100) as f32,
        "bin" => {
            *skip_chars = param.unwrap_or(0).max(0) as usize;
        }
        // characters
        "par" | "sect" if body => p.end_para(),
        "line" if body => p.end_para(),
        "page" if body => {
            if !p.para.is_empty() {
                p.end_para();
            }
            p.flush_table();
            p.para.page_break_before = true;
        }
        "pagebb" => p.para.page_break_before = true,
        "tab" => text.push('\t'),
        "emdash" => text.push('—'),
        "endash" => text.push('–'),
        "bullet" => text.push('•'),
        "lquote" => text.push('‘'),
        "rquote" => text.push('’'),
        "ldblquote" => text.push('“'),
        "rdblquote" => text.push('”'),
        "u" => {
            if let Some(v) = param {
                let v = if v < 0 { v + 65536 } else { v } as u32;
                if let Some(c) = char::from_u32(v) {
                    text.push(c);
                }
                *skip_chars = st.uc;
            }
        }
        "uc" => st.uc = param.unwrap_or(1).max(0) as usize,
        "chpgn" => text.push_str("{PAGE}"),
        // character formatting
        "plain" => {
            st.fmt = CharFmt::default();
            st.font_idx = None;
        }
        "b" => st.fmt.bold = on,
        "i" => st.fmt.italic = on,
        "ul" | "uld" | "uldb" | "ulw" | "ulth" => st.fmt.underline = on,
        "ulnone" => st.fmt.underline = false,
        "strike" | "striked" => st.fmt.strike = on,
        "super" => st.fmt.script = 1,
        "sub" => st.fmt.script = -1,
        "nosupersub" => st.fmt.script = 0,
        "fs" => st.fmt.size = param.map(|v| v as f32 / 2.0).filter(|s| *s != 12.0 && *s != 11.0),
        "cf" => st.fmt.color = param.and_then(|v| p.colors.get(v as usize).copied().flatten()).filter(|c| *c != Color::BLACK),
        "highlight" | "cb" | "chcbpat" => st.fmt.highlight = param.and_then(|v| p.colors.get(v as usize).copied().flatten()).filter(|c| *c != Color::WHITE),
        // paragraph formatting
        "pard" => {
            p.para = Paragraph { runs: std::mem::take(&mut p.para.runs), ..Default::default() };
            p.pending_style = None;
            p.list_level = None;
            p.in_table = false;
        }
        "ql" => p.para.align = Some(Align::Left),
        "qc" => p.para.align = Some(Align::Center),
        "qr" => p.para.align = Some(Align::Right),
        "qj" => p.para.align = Some(Align::Justify),
        "li" => p.para.indent = param.unwrap_or(0) as f32 / 20.0,
        "fi" => p.para.first_line = param.unwrap_or(0) as f32 / 20.0,
        "sb" => p.para.space_before = Some(param.unwrap_or(0) as f32 / 20.0),
        "sa" => p.para.space_after = Some(param.unwrap_or(0) as f32 / 20.0),
        "ls" => p.list_level = Some(p.list_level.unwrap_or(0)),
        "ilvl" => p.list_level = Some(param.unwrap_or(0).clamp(0, 8) as u8),
        // tables
        "trowd" => {
            if p.table.is_none() {
                p.table = Some(Table::new(0, 0));
            }
        }
        "intbl" => p.in_table = true,
        "cell" => {
            if !p.para.is_empty() || p.cell.is_empty() {
                p.end_para();
            }
            let paras = std::mem::take(&mut p.cell);
            p.row.push(TableCell { paras, ..Default::default() });
        }
        "row" => {
            let row = std::mem::take(&mut p.row);
            p.table.get_or_insert_with(|| Table::new(0, 0)).rows.push(row);
            p.in_table = false;
        }
        _ => {}
    }
    // color table entries end with ';' which arrives as text; handled in emit via colortbl text
    if st.dest == Dest::ColorTable && word == "blue" {
        let [r, g, b] = p.color_cur;
        p.colors.push(Some(Color::rgb(r.unwrap_or(0), g.unwrap_or(0), b.unwrap_or(0))));
        p.color_cur = [None; 3];
    }
}

// ------------------------------------------------------------------ writing

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '{' => o.push_str("\\{"),
            '}' => o.push_str("\\}"),
            '\t' => o.push_str("\\tab "),
            '\n' => o.push_str("\\line "),
            c if (c as u32) < 128 => o.push(c),
            c => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    o.push_str(&format!("\\u{}?", *u as i16));
                }
            }
        }
    }
    o
}

pub fn write(doc: &Document) -> String {
    let mut fonts: Vec<String> = vec![doc.settings.style_set.def(ParaStyle::Normal).font];
    let mut colors: Vec<Color> = vec![];
    let font_idx = |fonts: &mut Vec<String>, f: &str| -> usize {
        match fonts.iter().position(|x| x == f) {
            Some(i) => i,
            None => {
                fonts.push(f.into());
                fonts.len() - 1
            }
        }
    };
    let color_idx = |colors: &mut Vec<Color>, c: Color| -> usize {
        match colors.iter().position(|x| *x == c) {
            Some(i) => i + 1,
            None => {
                colors.push(c);
                colors.len()
            }
        }
    };
    let set = doc.settings.style_set;
    let mut body = String::new();
    let nums = doc.list_numbers();
    let para = |p: &Paragraph, idx: Option<usize>, fonts: &mut Vec<String>, colors: &mut Vec<Color>, body: &mut String, in_cell: bool| {
        let d = set.def(p.style);
        body.push_str("\\pard\\plain");
        if in_cell {
            body.push_str("\\intbl");
        }
        if let Some(l) = p.style.heading_level() {
            body.push_str(&format!("\\s{l}\\outlinelevel{}", l - 1));
        }
        match p.align.unwrap_or(d.align) {
            Align::Center => body.push_str("\\qc"),
            Align::Right => body.push_str("\\qr"),
            Align::Justify => body.push_str("\\qj"),
            Align::Left => {}
        }
        let list_indent = p.list.map(|l| 36.0 * (l.level as f32 + 1.0)).unwrap_or(0.0);
        let li = p.indent + list_indent + if p.style == ParaStyle::Quote { 36.0 } else { 0.0 };
        if li != 0.0 {
            body.push_str(&format!("\\li{}", (li * 20.0) as i32));
        }
        let fi = if p.list.is_some() { -18.0 } else { p.first_line };
        if fi != 0.0 {
            body.push_str(&format!("\\fi{}", (fi * 20.0) as i32));
        }
        body.push_str(&format!("\\sb{}\\sa{}", (p.space_before.unwrap_or(d.before) * 20.0) as i32, (p.space_after.unwrap_or(d.after) * 20.0) as i32));
        body.push_str(&format!("\\sl{}\\slmult1", (p.line_height.unwrap_or(d.line) * 240.0) as i32));
        if p.page_break_before {
            body.push_str("\\pagebb");
        }
        if let Some(l) = p.list {
            let label = idx.and_then(|i| nums.get(i).cloned().flatten()).unwrap_or_else(|| "•".into());
            body.push_str(&format!("\\ls1\\ilvl{} {{\\listtext {}\\tab}}", l.level, esc(&label)));
        }
        body.push(' ');
        if let Some(c) = p.checked {
            body.push_str(if c { "\\u9746?\\u32? " } else { "\\u9744?\\u32? " });
        }
        for r in &p.runs {
            let f = &r.fmt;
            let font = f.font.clone().unwrap_or(d.font.clone());
            let mut ctl = format!("\\f{}\\fs{}", font_idx(fonts, &font), (f.size.unwrap_or(d.size) * 2.0).round() as i32);
            if f.bold || d.bold {
                ctl.push_str("\\b");
            }
            if f.italic || d.italic {
                ctl.push_str("\\i");
            }
            if f.underline || f.link.is_some() {
                ctl.push_str("\\ul");
            }
            if f.strike {
                ctl.push_str("\\strike");
            }
            if f.script > 0 {
                ctl.push_str("\\super");
            } else if f.script < 0 {
                ctl.push_str("\\sub");
            }
            let color = f.color.or(if f.link.is_some() {
                Some(Color::rgb(5, 99, 193))
            } else if d.color != Color::BLACK {
                Some(d.color)
            } else {
                None
            });
            if let Some(c) = color {
                ctl.push_str(&format!("\\cf{}", color_idx(colors, c)));
            }
            if let Some(h) = f.highlight {
                ctl.push_str(&format!("\\chcbpat{}", color_idx(colors, h)));
            }
            let text = esc(&r.text).replace("{PAGE\\}", "{\\field{\\*\\fldinst PAGE}{\\fldrslt 1}}");
            match &f.link {
                Some(l) => body.push_str(&format!("{{\\field{{\\*\\fldinst HYPERLINK \"{}\"}}{{\\fldrslt {{{ctl} {text}}}}}}}", esc(l))),
                None => body.push_str(&format!("{{{ctl} {text}}}")),
            }
        }
        if !in_cell {
            body.push_str("\\par\n");
        }
    };
    for (i, b) in doc.blocks.iter().enumerate() {
        match b {
            Block::Para(p) => para(p, Some(i), &mut fonts, &mut colors, &mut body, false),
            Block::Table(t) => {
                let cols = t.cols().max(1);
                let cw = doc.settings.page.content_width_pt();
                let widths: Vec<f32> = if t.col_widths.len() == cols { t.col_widths.clone() } else { vec![cw / cols as f32; cols] };
                for (ri, r) in t.rows.iter().enumerate() {
                    body.push_str("\\trowd\\trgaph108");
                    let mut x = 0.0;
                    for (ci, c) in r.iter().enumerate() {
                        x += widths.get(ci).copied().unwrap_or(72.0);
                        if t.borders {
                            body.push_str("\\clbrdrt\\brdrs\\brdrw10\\clbrdrl\\brdrs\\brdrw10\\clbrdrb\\brdrs\\brdrw10\\clbrdrr\\brdrs\\brdrw10");
                        }
                        if let Some(f) = c.fill {
                            body.push_str(&format!("\\clcbpat{}", color_idx(&mut colors, f)));
                        }
                        body.push_str(&format!("\\cellx{}", (x * 20.0) as i32));
                    }
                    body.push('\n');
                    for c in r {
                        for (k, p) in c.paras.iter().enumerate() {
                            let mut p = p.clone();
                            if t.header && ri == 0 {
                                for r in &mut p.runs {
                                    r.fmt.bold = true;
                                }
                            }
                            p.list = None;
                            para(&p, None, &mut fonts, &mut colors, &mut body, true);
                            if k + 1 < c.paras.len() {
                                body.push_str("\\par ");
                            }
                        }
                        body.push_str("\\cell ");
                    }
                    body.push_str("\\row\n");
                }
                body.push_str("\\pard\n");
            }
            Block::Image(img) => {
                let kind = if img.mime() == "image/jpeg" { "jpegblip" } else { "pngblip" };
                if kind == "pngblip" && img.mime() != "image/png" {
                    continue;
                }
                let (nw, nh) = Image::natural_size(&img.data).unwrap_or((1, 1));
                let align = match img.align {
                    Align::Center => "\\qc",
                    Align::Right => "\\qr",
                    _ => "",
                };
                body.push_str(&format!(
                    "\\pard{align}{{\\pict\\{kind}\\picw{nw}\\pich{nh}\\picwgoal{}\\pichgoal{}\n",
                    (img.width * 20.0) as i32,
                    (img.height * 20.0) as i32
                ));
                for chunk in img.data.chunks(64) {
                    for byte in chunk {
                        body.push_str(&format!("{byte:02x}"));
                    }
                    body.push('\n');
                }
                body.push_str("}\\par\n");
            }
            Block::PageBreak => body.push_str("\\page\n"),
            Block::Rule => body.push_str("\\pard\\brdrb\\brdrs\\brdrw10\\brsp20 \\par\n"),
        }
    }
    let st = &doc.settings;
    let (pw, ph) = st.page.dims_pt();
    let m = st.page.margins;
    let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1\n{\\fonttbl");
    for (i, f) in fonts.iter().enumerate() {
        out.push_str(&format!("{{\\f{i}\\fnil {};}}", esc(f)));
    }
    out.push_str("}\n{\\colortbl;");
    for c in &colors {
        out.push_str(&format!("\\red{}\\green{}\\blue{};", c.r, c.g, c.b));
    }
    out.push_str("}\n{\\stylesheet{\\s0 Normal;}");
    for l in 1..=6 {
        out.push_str(&format!("{{\\s{l} heading {l};}}"));
    }
    out.push_str("}\n");
    out.push_str(&format!("{{\\info{{\\title {}}}{{\\author {}}}{{\\subject {}}}}}\n", esc(&st.title), esc(&st.author), esc(&st.subject)));
    out.push_str(&format!(
        "\\paperw{}\\paperh{}\\margl{}\\margr{}\\margt{}\\margb{}{}\n",
        (pw * 20.0) as i32,
        (ph * 20.0) as i32,
        (m.left * 1440.0) as i32,
        (m.right * 1440.0) as i32,
        (m.top * 1440.0) as i32,
        (m.bottom * 1440.0) as i32,
        if st.page.landscape { "\\landscape" } else { "" }
    ));
    let hf = |h: &HeaderFooter| {
        let t = if h.left.is_empty() && h.right.is_empty() { h.center.clone() } else { format!("{}\t{}\t{}", h.left, h.center, h.right) };
        esc(&t).replace("{PAGE\\}", "\\chpgn ")
    };
    if !st.header.is_empty() {
        out.push_str(&format!("{{\\header\\pard\\qc\\fs18 {}\\par}}\n", hf(&st.header)));
    }
    if !st.footer.is_empty() {
        out.push_str(&format!("{{\\footer\\pard\\qc\\fs18 {}\\par}}\n", hf(&st.footer)));
    }
    out.push_str(&body);
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut d = super::super::markdown::read(
            "# Heading\n\nPlain **bold** *it* café [link](https://example.com)\n\n- a\n- b\n\n| H1 | H2 |\n| --- | --- |\n| 1 | 2 |\n\nend\n",
        );
        d.settings.title = "Rtf doc".into();
        let out = write(&d);
        let back = read(&out);
        assert_eq!(back.settings.title, "Rtf doc");
        assert_eq!(back.blocks[0].para().unwrap().style, ParaStyle::H1);
        let p = back.blocks[1].para().unwrap();
        assert_eq!(p.text(), "Plain bold it café link");
        assert!(p.runs.iter().any(|r| r.fmt.bold && r.text == "bold"));
        assert!(p.runs.iter().any(|r| r.fmt.link.as_deref() == Some("https://example.com")));
        assert_eq!(back.blocks[2].para().unwrap().list.map(|l| l.kind), Some(ListKind::Bullet));
        assert!(matches!(&back.blocks[4], Block::Table(t) if t.rows.len() == 2 && t.rows[1][1].paras[0].text() == "2"), "{:?}", back.blocks[4]);
        assert_eq!(back.blocks[5].para().unwrap().text(), "end");
    }
}
