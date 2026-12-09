//! References ▸ Table of Contents: a borderless two-column table of the headings and the pages
//! they start on, rebuilt by Update Table.

use super::layout::{self, PRef};
use super::{DocTab, EditKind, Pos};
use affice_docs::model::{Align, Block, CharFmt, Paragraph, Run, Table, TableCell};
use eframe::egui;

impl DocTab {
    /// Headings (levels 1 to `depth`) with the page each starts on, from the current layout.
    fn toc_entries(&mut self, ctx: &egui::Context, depth: u8) -> Vec<(u8, String, usize)> {
        self.layout_now(ctx);
        let l = self.lay();
        let mut out = Vec::new();
        for (i, r) in self.refs.iter().enumerate() {
            let PRef::Block(b) = r else { continue };
            let Some(Block::Para(p)) = self.doc.blocks.get(*b) else { continue };
            let Some(level) = p.style.heading_level() else { continue };
            if level == 0 || level > depth || p.text().trim().is_empty() {
                continue;
            }
            let page = l.paras.get(i).and_then(|pb| pb.frags.first()).map(|f| f.page + 1).unwrap_or(1);
            out.push((level, p.text().trim().to_string(), page));
        }
        out
    }

    fn toc_table(&self, entries: &[(u8, String, usize)]) -> Table {
        let width = self.doc.settings.page.content_width_pt();
        let mut t = Table::new(0, 0);
        t.borders = false;
        t.toc = true;
        t.col_widths = vec![width - 48.0, 48.0];
        let cell = |p: Paragraph| TableCell { paras: vec![p], ..Default::default() };
        let mut title = Paragraph::default();
        title.runs = vec![Run {
            text: "Contents".into(),
            fmt: CharFmt { bold: true, size: Some(16.0), color: Some(affice_core::Color::rgb(0x2f, 0x54, 0x96)), ..Default::default() },
        }];
        title.space_after = Some(6.0);
        t.rows.push(vec![cell(title), cell(Paragraph::default())]);
        if entries.is_empty() {
            let mut p = Paragraph::new("No headings found. Use the Heading styles on the Home tab, then choose Update Table.");
            p.runs[0].fmt.italic = true;
            t.rows.push(vec![cell(p), cell(Paragraph::default())]);
        }
        for (level, text, page) in entries {
            let mut p = Paragraph::new(text);
            p.indent = (*level as f32 - 1.0) * 11.0;
            p.space_after = Some(if *level == 1 { 4.0 } else { 2.0 });
            if *level == 1 {
                p.runs[0].fmt.bold = true;
            }
            let mut n = Paragraph::new(&page.to_string());
            n.align = Some(Align::Right);
            n.space_after = p.space_after;
            t.rows.push(vec![cell(p), cell(n)]);
        }
        t
    }

    fn toc_block(&self) -> Option<usize> {
        self.doc.blocks.iter().position(|b| matches!(b, Block::Table(t) if t.toc))
    }

    /// Inserts a table of contents at the caret, or rebuilds the existing one.
    pub fn insert_toc(&mut self, ctx: &egui::Context, depth: u8) {
        if self.toc_block().is_some() {
            self.update_toc(ctx, depth);
            return;
        }
        let entries = self.toc_entries(ctx, depth);
        let t = self.toc_table(&entries);
        self.insert_block(Block::Table(t));
        // the table itself can push headings to later pages
        self.update_toc(ctx, depth);
    }

    /// References ▸ Update Table: refreshes the headings and page numbers.
    pub fn update_toc(&mut self, ctx: &egui::Context, depth: u8) -> bool {
        let Some(b) = self.toc_block() else { return false };
        self.snapshot(EditKind::Other);
        let caret = self.caret;
        for _ in 0..2 {
            let entries = self.toc_entries(ctx, depth);
            let t = self.toc_table(&entries);
            self.doc.blocks[b] = Block::Table(t);
            self.refs = layout::refs(&self.doc);
            self.changed();
        }
        self.caret = Pos { p: caret.p.min(self.refs.len().saturating_sub(1)), ch: 0 };
        self.anchor = self.caret;
        true
    }

    pub fn remove_toc(&mut self) {
        if let Some(b) = self.toc_block() {
            self.snapshot(EditKind::Other);
            self.doc.blocks.remove(b);
            if self.doc.blocks.is_empty() {
                self.doc.blocks.push(Block::Para(Paragraph::default()));
            }
            self.refs = layout::refs(&self.doc);
            self.caret = Pos { p: self.caret.p.min(self.refs.len().saturating_sub(1)), ch: 0 };
            self.anchor = self.caret;
            self.changed();
        }
    }

    pub fn has_toc(&self) -> bool {
        self.toc_block().is_some()
    }
}
