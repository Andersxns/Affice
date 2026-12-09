//! The application window: menu bar, tab strip, toolbar, status bar and file handling.

use crate::backstage::{self, FileInfo, Page};
use crate::doc::DocTab;
use crate::icons::{self, Icon};
use crate::images::ImageCache;
use crate::pdf;
use crate::ribbon;
use crate::settings::Settings;
use crate::sheet::SheetTab;
use crate::slides::SlidesTab;
use crate::templates::{self, Kind};
use crate::theme::{self, pal, Palette};
use eframe::egui::{self, vec2, Align2, Color32, Key, KeyboardShortcut, Modifiers, Rect, RichText, Sense, Ui, Vec2};
use std::path::{Path, PathBuf};

pub enum Tab {
    Start,
    Doc(Box<DocTab>),
    Sheet(Box<SheetTab>),
    Slides(Box<SlidesTab>),
}

impl Tab {
    pub fn title(&self) -> String {
        match self {
            Tab::Start => "Start".into(),
            Tab::Doc(t) => t.title(),
            Tab::Sheet(t) => t.title(),
            Tab::Slides(t) => t.title(),
        }
    }
    pub fn dirty(&self) -> bool {
        match self {
            Tab::Start => false,
            Tab::Doc(t) => t.dirty,
            Tab::Sheet(t) => t.dirty,
            Tab::Slides(t) => t.dirty,
        }
    }
    fn path(&self) -> Option<&PathBuf> {
        match self {
            Tab::Start => None,
            Tab::Doc(t) => t.path.as_ref(),
            Tab::Sheet(t) => t.path.as_ref(),
            Tab::Slides(t) => t.path.as_ref(),
        }
    }
    fn can_undo(&self) -> bool {
        match self {
            Tab::Start => false,
            Tab::Doc(t) => t.can_undo(),
            Tab::Sheet(t) => t.can_undo(),
            Tab::Slides(t) => !t.undo.is_empty(),
        }
    }
    fn can_redo(&self) -> bool {
        match self {
            Tab::Start => false,
            Tab::Doc(t) => t.can_redo(),
            Tab::Sheet(t) => t.can_redo(),
            Tab::Slides(t) => !t.redo.is_empty(),
        }
    }
    fn undo(&mut self) {
        match self {
            Tab::Start => {}
            Tab::Doc(t) => t.undo(),
            Tab::Sheet(t) => t.undo(),
            Tab::Slides(t) => t.undo(),
        }
    }
    fn redo(&mut self) {
        match self {
            Tab::Start => {}
            Tab::Doc(t) => t.redo(),
            Tab::Sheet(t) => t.redo(),
            Tab::Slides(t) => t.redo(),
        }
    }
    fn kind(&self) -> Option<Kind> {
        match self {
            Tab::Start => None,
            Tab::Doc(_) => Some(Kind::Document),
            Tab::Sheet(_) => Some(Kind::Spreadsheet),
            Tab::Slides(_) => Some(Kind::Presentation),
        }
    }
}

enum AppDialog {
    None,
    About,
    Shortcuts,
    ConfirmClose { tab: usize, quit: bool },
    Message(String, String),
}

pub struct AfficeApp {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub settings: Settings,
    images: ImageCache,
    dialog: AppDialog,
    quitting: bool,
    allow_close: bool,
    notice: Option<(String, f64)>,
    pending_close: Vec<usize>,
    ribbon_tab: String,
    ribbon_collapsed: bool,
    /// The File view over the active document, and its page.
    backstage: Option<Page>,
    home_page: Page,
    /// Frame on which to give the editor back the keyboard after a ribbon click.
    refocus_at: Option<u64>,
    print: backstage::PrintView,
}

const DOC_EXT: &[&str] = &["docx", "odt", "rtf", "html", "md", "txt", "afdoc"];
const SHEET_EXT: &[&str] = &["xlsx", "ods", "csv", "tsv", "afsheet"];
const SLIDE_EXT: &[&str] = &["pptx", "odp", "afslides"];

fn export_items(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::Document => &[
            ("pdf", "PDF document (.pdf)"),
            ("docx", "Word document (.docx)"),
            ("odt", "OpenDocument text (.odt)"),
            ("rtf", "Rich text (.rtf)"),
            ("html", "Web page (.html)"),
            ("md", "Markdown (.md)"),
            ("txt", "Plain text (.txt)"),
        ],
        Kind::Spreadsheet => &[
            ("pdf", "PDF document (.pdf)"),
            ("xlsx", "Excel workbook (.xlsx)"),
            ("ods", "OpenDocument spreadsheet (.ods)"),
            ("csv", "CSV, current sheet (.csv)"),
            ("tsv", "Tab-separated, current sheet (.tsv)"),
            ("html", "Web page, current sheet (.html)"),
            ("md", "Markdown table (.md)"),
            ("json", "JSON, current sheet (.json)"),
        ],
        Kind::Presentation => &[
            ("pdf", "PDF document (.pdf)"),
            ("pptx", "PowerPoint presentation (.pptx)"),
            ("odp", "OpenDocument presentation (.odp)"),
            ("txt", "Outline as text (.txt)"),
        ],
    }
}

impl AfficeApp {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> AfficeApp {
        let settings = Settings::load();
        theme::install_fonts(&cc.egui_ctx);
        crate::spell::warm();
        theme::apply_style(&cc.egui_ctx, settings.dark);
        cc.egui_ctx.set_zoom_factor(settings.ui_scale.clamp(0.75, 2.0));
        let mut app = AfficeApp {
            tabs: vec![Tab::Start],
            active: 0,
            settings,
            images: ImageCache::default(),
            dialog: AppDialog::None,
            quitting: false,
            allow_close: false,
            notice: None,
            pending_close: vec![],
            ribbon_tab: "Home".into(),
            ribbon_collapsed: false,
            backstage: None,
            home_page: Page::Home,
            refocus_at: None,
            print: backstage::PrintView::default(),
        };
        for f in files {
            app.open_path(&f);
        }
        app
    }

    fn notify(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.notice = Some((msg.into(), ctx.input(|i| i.time)));
    }

    // ------------------------------------------------------------ new / open / save

    pub fn add_tab(&mut self, t: Tab) {
        self.tabs.push(t);
        self.active = self.tabs.len() - 1;
    }

    pub fn new_doc(&mut self, kind: Kind, template: Option<&str>) {
        let author = self.settings.author.clone();
        match kind {
            Kind::Document => {
                let mut d = template.map(templates::document).unwrap_or_else(templates::blank_document);
                if d.settings.author.is_empty() {
                    d.settings.author = author;
                }
                self.add_tab(Tab::Doc(Box::new(DocTab::new(d, None))));
            }
            Kind::Spreadsheet => {
                let w = template.map(templates::workbook).unwrap_or_else(templates::blank_workbook);
                self.add_tab(Tab::Sheet(Box::new(SheetTab::new(w, None))));
            }
            Kind::Presentation => {
                let mut p = template.map(templates::presentation).unwrap_or_else(templates::blank_presentation);
                if p.author.is_empty() {
                    p.author = author;
                }
                self.add_tab(Tab::Slides(Box::new(SlidesTab::new(p, None))));
            }
        }
    }

    pub fn open_dialog(&mut self) {
        let all: Vec<&str> = DOC_EXT
            .iter()
            .chain(SHEET_EXT)
            .chain(SLIDE_EXT)
            .chain(["xls", "xlsb", "xlsm", "docm", "pptm", "ppsx", "potx", "dotx", "htm", "markdown", "fods", "fodt", "fodp", "ott", "otp"].iter())
            .copied()
            .collect();
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("All supported files", &all)
            .add_filter("Documents", DOC_EXT)
            .add_filter("Spreadsheets", &[SHEET_EXT, &["xls", "xlsb", "xlsm"]].concat())
            .add_filter("Presentations", SLIDE_EXT)
            .add_filter("All files", &["*"])
            .pick_files()
        {
            for p in paths {
                self.open_path(&p);
            }
        }
    }

    pub fn open_path(&mut self, path: &Path) {
        if let Some(i) = self.tabs.iter().position(|t| t.path().map(|p| same_file(p, path)).unwrap_or(false)) {
            self.active = i;
            return;
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.dialog = AppDialog::Message("Could not open file".into(), format!("{}\n\n{e}", path.display()));
                return;
            }
        };
        let kind = Kind::from_ext(&ext).unwrap_or_else(|| sniff(&bytes));
        let res: Result<Tab, String> = match kind {
            Kind::Document => {
                affice_docs::io::open(&bytes, &ext).map(|d| Tab::Doc(Box::new(DocTab::new(d, Some(path.to_path_buf()))))).map_err(|e| e.to_string())
            }
            Kind::Spreadsheet => {
                affice_sheets::io::open(&bytes, &ext).map(|w| Tab::Sheet(Box::new(SheetTab::new(w, Some(path.to_path_buf()))))).map_err(|e| e.to_string())
            }
            Kind::Presentation => {
                affice_slides::io::open(&bytes, &ext).map(|p| Tab::Slides(Box::new(SlidesTab::new(p, Some(path.to_path_buf()))))).map_err(|e| e.to_string())
            }
        };
        match res {
            Ok(t) => {
                self.add_tab(t);
                self.settings.touch_recent(path);
            }
            Err(e) => self.dialog = AppDialog::Message("Could not open file".into(), format!("{}\n\n{e}", path.display())),
        }
    }

    /// Saves a tab. Returns false if the user cancelled or saving failed.
    pub fn save(&mut self, idx: usize, save_as: bool) -> bool {
        let Some(tab) = self.tabs.get(idx) else { return false };
        let Some(kind) = tab.kind() else { return false };
        let native_ok = |p: &PathBuf| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            match kind {
                Kind::Document => affice_docs::io::DocFormat::from_ext(&ext).is_some(),
                Kind::Spreadsheet => affice_sheets::io::SaveFormat::from_ext(&ext).is_some(),
                Kind::Presentation => affice_slides::io::SlidesFormat::from_ext(&ext).is_some() && ext != "txt" && ext != "md",
            }
        };
        let path = match tab.path().cloned() {
            Some(p) if !save_as && native_ok(&p) => p,
            other => {
                let (name, exts): (&str, &[&str]) = match kind {
                    Kind::Document => ("Document", DOC_EXT),
                    Kind::Spreadsheet => ("Spreadsheet", SHEET_EXT),
                    Kind::Presentation => ("Presentation", SLIDE_EXT),
                };
                let stem = other
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| tab.title().replace(['/', '\\'], "-"));
                let mut d = rfd::FileDialog::new().set_file_name(format!("{stem}.{}", exts[0]));
                for e in exts {
                    d = d.add_filter(format!("{name} (.{e})"), &[*e]);
                }
                if let Some(dir) = other.as_ref().and_then(|p| p.parent()) {
                    d = d.set_directory(dir);
                }
                match d.save_file() {
                    Some(mut p) => {
                        if p.extension().is_none() {
                            p.set_extension(exts[0]);
                        }
                        p
                    }
                    None => return false,
                }
            }
        };
        match self.write(idx, &path) {
            Ok(()) => {
                match &mut self.tabs[idx] {
                    Tab::Doc(t) => {
                        t.path = Some(path.clone());
                        t.dirty = false;
                    }
                    Tab::Sheet(t) => {
                        t.path = Some(path.clone());
                        t.dirty = false;
                    }
                    Tab::Slides(t) => {
                        t.path = Some(path.clone());
                        t.dirty = false;
                    }
                    Tab::Start => {}
                }
                self.settings.touch_recent(&path);
                true
            }
            Err(e) => {
                self.dialog = AppDialog::Message("Could not save".into(), format!("{}\n\n{e}", path.display()));
                false
            }
        }
    }

    fn write(&self, idx: usize, path: &Path) -> Result<(), String> {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let bytes = match &self.tabs[idx] {
            Tab::Doc(t) => {
                let f = affice_docs::io::DocFormat::from_ext(&ext).ok_or("Unsupported file type")?;
                affice_docs::io::save(&t.doc, f).map_err(|e| e.to_string())?
            }
            Tab::Sheet(t) => {
                let f = affice_sheets::io::SaveFormat::from_ext(&ext).ok_or("Unsupported file type")?;
                affice_sheets::io::save(&t.wb, f).map_err(|e| e.to_string())?
            }
            Tab::Slides(t) => {
                let f = affice_slides::io::SlidesFormat::from_ext(&ext).ok_or("Unsupported file type")?;
                affice_slides::io::save(&t.pres, f).map_err(|e| e.to_string())?
            }
            Tab::Start => return Ok(()),
        };
        let tmp = path.with_extension(format!("{ext}.tmp"));
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).or_else(|_| std::fs::write(path, &bytes)).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&tmp);
        Ok(())
    }

    /// The tab's printed pages for the given print choices.
    fn pdf_pages(&mut self, ctx: &egui::Context, idx: usize, o: &pdf::PrintOptions) -> Vec<pdf::Page> {
        let mut pages = match &mut self.tabs[idx] {
            Tab::Doc(t) => t.print_pages(ctx, &mut self.images),
            Tab::Sheet(t) => t.print_pages(ctx, o),
            Tab::Slides(t) => t.print_pages(ctx, &mut self.images, o),
            Tab::Start => Vec::new(),
        };
        if let Some((a, b)) = o.range {
            let n = pages.len();
            let (a, b) = (a.clamp(1, n.max(1)), b.clamp(1, n.max(1)));
            pages = pages.into_iter().skip(a - 1).take(b + 1 - a).collect();
        }
        pages
    }

    fn write_pdf(&mut self, ctx: &egui::Context, idx: usize, o: &pdf::PrintOptions, path: &Path) -> Result<(), String> {
        let pages = self.pdf_pages(ctx, idx, o);
        if pages.is_empty() {
            return Err("There is nothing to print.".into());
        }
        let bytes = pdf::write(&pages, &self.images, &self.tabs[idx].title());
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    }

    fn save_pdf_as(&mut self, ctx: &egui::Context, idx: usize, o: &pdf::PrintOptions) {
        let stem = self.tabs[idx].path().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| self.tabs[idx].title());
        if let Some(mut path) = rfd::FileDialog::new().set_file_name(format!("{stem}.pdf")).add_filter("PDF document", &["pdf"]).save_file() {
            if path.extension().is_none() {
                path.set_extension("pdf");
            }
            match self.write_pdf(ctx, idx, o, &path) {
                Ok(()) => self.notify(ctx, format!("Saved {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
                Err(e) => self.dialog = AppDialog::Message("Could not save the PDF".into(), e),
            }
        }
    }

    fn print_now(&mut self, ctx: &egui::Context) {
        let idx = self.active;
        let o = self.print.opts.clone();
        let printers = self.print.printers.clone().unwrap_or_default();
        if o.printer == printers.len() {
            self.save_pdf_as(ctx, idx, &o);
            return;
        }
        let path = std::env::temp_dir().join(format!("affice-print-{}-{}.pdf", std::process::id(), ctx.cumulative_frame_nr()));
        if let Err(e) = self.write_pdf(ctx, idx, &o, &path) {
            self.dialog = AppDialog::Message("Could not print".into(), e);
            return;
        }
        let result = if o.printer < printers.len() {
            pdf::send_to_printer(&path, &printers[o.printer], o.copies, None).map(|_| format!("Sent to {}", printers[o.printer]))
        } else {
            pdf::open_with_system(&path).map(|_| "Opened in your PDF viewer".to_string())
        };
        match result {
            Ok(msg) => {
                self.backstage = None;
                self.notify(ctx, msg);
            }
            Err(e) => self.dialog = AppDialog::Message("Could not print".into(), e),
        }
    }

    fn export(&mut self, ctx: &egui::Context, idx: usize, ext: &str, label: &str) {
        if ext == "pdf" {
            let o = pdf::PrintOptions { range: None, ..self.print.opts.clone() };
            self.save_pdf_as(ctx, idx, &o);
            return;
        }
        let stem = self.tabs[idx].path().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| self.tabs[idx].title());
        if let Some(mut path) = rfd::FileDialog::new().set_file_name(format!("{stem}.{ext}")).add_filter(label, &[ext]).save_file() {
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            if let Err(e) = self.write(idx, &path) {
                self.dialog = AppDialog::Message("Could not export".into(), e);
            }
        }
    }

    fn request_close(&mut self, idx: usize) {
        if idx == 0 || idx >= self.tabs.len() {
            return;
        }
        if self.tabs[idx].dirty() {
            self.active = idx;
            self.dialog = AppDialog::ConfirmClose { tab: idx, quit: false };
        } else {
            self.close_now(idx);
        }
    }

    fn close_now(&mut self, idx: usize) {
        if idx == 0 || idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.active >= idx && self.active > 0 {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len() - 1);
    }

    // ------------------------------------------------------------ title band

    fn band_palette(p: Palette) -> Palette {
        let mut wp = p;
        wp.text = Color32::WHITE;
        wp.accent = Color32::WHITE;
        wp.panel = theme::band();
        wp
    }

    /// The coloured strip at the top: quick-access buttons and the open files.
    fn band(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let band = theme::band();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, band);
        let wp = Self::band_palette(p);
        let hover = theme::mix(band, Color32::WHITE, 0.14);
        let mut close = None;
        let mut activate = None;
        let mut quick = None;
        let idx = self.active;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(6.0);
            let editable = !matches!(self.tabs[idx], Tab::Start);
            for (k, icon, tip, en) in [
                (0, Icon::Save, "Save (Ctrl+S)", editable),
                (1, Icon::Undo, "Undo (Ctrl+Z)", self.tabs[idx].can_undo()),
                (2, Icon::Redo, "Redo (Ctrl+Y)", self.tabs[idx].can_redo()),
            ] {
                let (r, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
                if en && resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, hover);
                }
                icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(16.0)), icon, &wp, en);
                if en && resp.on_hover_text(tip).clicked() {
                    quick = Some(k);
                }
            }
            let (r, _) = ui.allocate_exact_size(vec2(13.0, 28.0), Sense::hover());
            ui.painter().vline(r.center().x, r.y_range().shrink(7.0), theme::stroke(1.0, Color32::from_white_alpha(90)));
            egui::ScrollArea::horizontal().id_salt("tabs").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (i, t) in self.tabs.iter().enumerate() {
                        let active = i == self.active;
                        let title = if i == 0 { "Home".to_string() } else { format!("{}{}", t.title(), if t.dirty() { " •" } else { "" }) };
                        let font = egui::FontId::proportional(12.5);
                        let galley = ui.painter().layout_no_wrap(title, font, Color32::WHITE);
                        let icon_w = 20.0;
                        let close_w = if i == 0 { 0.0 } else { 20.0 };
                        let w = (galley.size().x + 20.0 + icon_w + close_w).clamp(60.0, 230.0);
                        let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
                        let painter = ui.painter();
                        if active {
                            painter.rect_filled(rect, 2.0, theme::mix(band, Color32::WHITE, 0.26));
                        } else if resp.hovered() {
                            painter.rect_filled(rect, 2.0, hover);
                        }
                        let kind_icon = match t {
                            Tab::Start => Icon::Home,
                            Tab::Doc(_) => Icon::Page,
                            Tab::Sheet(_) => Icon::Sheet,
                            Tab::Slides(_) => Icon::Present,
                        };
                        icons::paint(
                            painter,
                            Rect::from_min_size(egui::pos2(rect.left() + 8.0, rect.center().y - 7.0), Vec2::splat(14.0)),
                            kind_icon,
                            &wp,
                            true,
                        );
                        let text_pos = egui::pos2(rect.left() + 8.0 + icon_w, rect.center().y - galley.size().y / 2.0);
                        painter.with_clip_rect(rect.shrink2(vec2(4.0, 0.0)).with_max_x(rect.right() - close_w)).galley(text_pos, galley, Color32::WHITE);
                        if i > 0 {
                            let cr = Rect::from_center_size(egui::pos2(rect.right() - 13.0, rect.center().y), vec2(18.0, 18.0));
                            let cresp = ui.interact(cr, ui.id().with(("close", i)), Sense::click());
                            if cresp.hovered() {
                                ui.painter().rect_filled(cr, 2.0, theme::mix(band, Color32::BLACK, 0.2));
                            }
                            if active || resp.hovered() || cresp.hovered() {
                                let c = cr.center();
                                let s = 3.5;
                                let st = theme::stroke(1.2, Color32::WHITE);
                                ui.painter().line_segment([c - vec2(s, s), c + vec2(s, s)], st);
                                ui.painter().line_segment([c + vec2(-s, s), c + vec2(s, -s)], st);
                            }
                            if cresp.on_hover_text("Close").clicked() {
                                close = Some(i);
                            }
                        }
                        if resp.middle_clicked() && i > 0 {
                            close = Some(i);
                        } else if resp.clicked() {
                            activate = Some(i);
                        }
                        if let Some(path) = t.path().map(|p| p.display().to_string()) {
                            resp.on_hover_text(path);
                        }
                    }
                    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 2.0, hover);
                    }
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, "+", egui::FontId::proportional(18.0), Color32::WHITE);
                    if resp.on_hover_text("New").clicked() {
                        activate = Some(0);
                        self.home_page = Page::New;
                    }
                });
            });
        });
        match quick {
            Some(0) => {
                self.save(idx, false);
            }
            Some(1) => self.tabs[idx].undo(),
            Some(2) => self.tabs[idx].redo(),
            _ => {}
        }
        if let Some(i) = activate {
            if i != self.active {
                self.backstage = None;
            }
            self.active = i;
        }
        if let Some(i) = close {
            self.request_close(i);
        }
    }

    // ------------------------------------------------------------ ribbon

    fn ribbon_names(&self) -> Vec<(&'static str, bool)> {
        let mut v = match &self.tabs[self.active] {
            Tab::Doc(t) => t.ribbon_tabs(),
            Tab::Sheet(t) => t.ribbon_tabs(),
            Tab::Slides(t) => t.ribbon_tabs(),
            Tab::Start => vec![],
        };
        v.push(("Help", false));
        v
    }

    /// File, Home, Insert… drawn on the coloured band.
    fn ribbon_tab_row(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let band = theme::band();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, band);
        let names = self.ribbon_names();
        if !names.iter().any(|(n, _)| *n == self.ribbon_tab) {
            self.ribbon_tab = "Home".into();
        }
        let hover = theme::mix(band, Color32::WHITE, 0.14);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            ui.add_space(4.0);
            let tab = |ui: &mut Ui, label: &str, active: bool, contextual: bool| -> egui::Response {
                let font = egui::FontId::proportional(13.0);
                let color = if active { p.accent } else { Color32::WHITE };
                let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
                let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 22.0, full.height()), Sense::click());
                let r2 = r.with_min_y(r.top() + 2.0);
                if active {
                    ui.painter().rect_filled(r2, egui::CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, p.window);
                } else if contextual {
                    ui.painter().rect_filled(r2, 0.0, theme::mix(band, Color32::WHITE, if resp.hovered() { 0.3 } else { 0.2 }));
                } else if resp.hovered() {
                    ui.painter().rect_filled(r2, 0.0, hover);
                }
                ui.painter().galley(r2.center() - galley.size() / 2.0, galley, color);
                resp
            };
            if tab(ui, "File", false, false).on_hover_text("Open, save, export and options").clicked() {
                self.backstage = Some(Page::Info);
            }
            for (name, contextual) in &names {
                let active = *name == self.ribbon_tab && !self.ribbon_collapsed;
                let resp = tab(ui, name, active, *contextual);
                if resp.double_clicked() {
                    self.ribbon_collapsed = !self.ribbon_collapsed;
                } else if resp.clicked() {
                    self.ribbon_tab = name.to_string();
                    self.ribbon_collapsed = false;
                }
            }
        });
    }

    fn ribbon_body(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let full = ui.max_rect();
        let name = self.ribbon_tab.clone();
        egui::ScrollArea::horizontal().id_salt("ribbon").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(2.0);
                if name == "Help" {
                    self.help_ribbon(ui);
                } else {
                    let active = self.active;
                    match &mut self.tabs[active] {
                        Tab::Doc(t) => t.ribbon(ui, &name),
                        Tab::Sheet(t) => t.ribbon(ui, &name),
                        Tab::Slides(t) => t.ribbon(ui, &name),
                        Tab::Start => {}
                    }
                    if name == "View" {
                        self.window_group(ui);
                    }
                }
            });
        });
        // collapse button in the bottom-right corner
        let r = Rect::from_min_size(egui::pos2(full.right() - 22.0, full.bottom() - 20.0), vec2(18.0, 16.0));
        let resp = ui.interact(r, ui.id().with("collapse"), Sense::click()).on_hover_text("Collapse the ribbon (Ctrl+F1)");
        if resp.hovered() {
            ui.painter().rect_filled(r, 1.0, p.hover);
        }
        let c = r.center();
        ui.painter().line_segment([c + vec2(-4.0, 2.0), c + vec2(0.0, -2.0)], theme::stroke(1.2, p.text));
        ui.painter().line_segment([c + vec2(0.0, -2.0), c + vec2(4.0, 2.0)], theme::stroke(1.2, p.text));
        if resp.clicked() {
            self.ribbon_collapsed = true;
        }
    }

    fn window_group(&mut self, ui: &mut Ui) {
        ribbon::group(ui, "Display", |ui| {
            let ctx = ui.ctx().clone();
            if ribbon::big_toggle(ui, self.settings.dark, Icon::Moon, "Dark Mode", "Switch between the colorful and the dark theme").clicked() {
                self.settings.dark = !self.settings.dark;
                theme::apply_style(&ctx, self.settings.dark);
                self.settings.save();
            }
            let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            if ribbon::big_toggle(ui, fs, Icon::FullScreen, "Full Screen", "Full screen (F11)").clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
            }
            if ribbon::big_toggle(ui, self.settings.show_status_bar, Icon::StatusBar, "Status Bar", "Show or hide the status bar").clicked() {
                self.settings.show_status_bar = !self.settings.show_status_bar;
                self.settings.save();
            }
        });
    }

    fn help_ribbon(&mut self, ui: &mut Ui) {
        ribbon::group(ui, "Help", |ui| {
            if ribbon::big(ui, Icon::Keyboard, "Keyboard Shortcuts", "List the keyboard shortcuts").clicked() {
                self.dialog = AppDialog::Shortcuts;
            }
            if ribbon::big(ui, Icon::Info, "About", "Version, file formats and licences").clicked() {
                self.dialog = AppDialog::About;
            }
        });
        ribbon::group(ui, "Options", |ui| {
            if ribbon::big(ui, Icon::Gear, "Options", "Your name, theme and interface size").clicked() {
                self.backstage = Some(Page::Options);
            }
        });
    }

    fn file_info(&self) -> Option<FileInfo> {
        let t = &self.tabs[self.active];
        let kind = t.kind()?;
        let stats = match t {
            Tab::Doc(d) => {
                let (w, c) = d.doc.word_count();
                vec![("Words".into(), w.to_string()), ("Characters".into(), c.to_string()), ("Author".into(), d.doc.settings.author.clone())]
            }
            Tab::Sheet(s) => vec![("Sheets".into(), s.wb.sheets.len().to_string())],
            Tab::Slides(s) => vec![("Slides".into(), s.pres.slides.len().to_string()), ("Author".into(), s.pres.author.clone())],
            Tab::Start => vec![],
        };
        Some(FileInfo { title: t.title(), path: t.path().cloned(), kind, dirty: t.dirty(), stats, exports: export_items(kind) })
    }

    fn backstage_action(&mut self, ctx: &egui::Context, a: backstage::Action) {
        use backstage::Action as A;
        let n = self.tabs.len();
        match a {
            A::Back => self.backstage = None,
            A::New(k, tpl) => self.new_doc(k, tpl),
            A::Browse => self.open_dialog(),
            A::OpenPath(p) => {
                if p.exists() {
                    self.open_path(&p);
                } else {
                    self.settings.recent.retain(|r| r.path != p);
                    self.settings.save();
                    self.notify(ctx, "That file no longer exists");
                }
            }
            A::Forget(p) => {
                self.settings.recent.retain(|r| r.path != p);
                self.settings.save();
            }
            A::Save => {
                if self.save(self.active, false) {
                    self.backstage = None;
                }
            }
            A::SaveAs => {
                if self.save(self.active, true) {
                    self.backstage = None;
                }
            }
            A::Export(ext, label) => {
                self.export(ctx, self.active, ext, label);
            }
            A::Print => self.print_now(ctx),
            A::Close => {
                self.backstage = None;
                self.request_close(self.active);
            }
            A::Restyle => theme::apply_style(ctx, self.settings.dark),
            A::Shortcuts => self.dialog = AppDialog::Shortcuts,
        }
        if self.tabs.len() > n {
            self.backstage = None;
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let active = self.active;
        let notice = self.notice.clone().filter(|(_, t)| ui.ctx().input(|i| i.time) - t < 4.0);
        ui.horizontal_centered(|ui| {
            ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
            ui.visuals_mut().override_text_color = Some(p.muted);
            match &self.tabs[active] {
                Tab::Doc(t) => t.status(ui),
                Tab::Sheet(t) => t.status(ui),
                Tab::Slides(t) => t.status(ui),
                Tab::Start => {
                    ui.label("Ready");
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.visuals_mut().override_text_color = Some(p.text);
                match &mut self.tabs[active] {
                    Tab::Doc(t) => {
                        if let Some(z) = ribbon::zoom_slider(ui, t.zoom, &format!("{:.0}%", t.zoom * 100.0)) {
                            t.zoom = z.clamp(0.3, 3.0);
                        }
                    }
                    Tab::Sheet(t) => {
                        if let Some(z) = ribbon::zoom_slider(ui, t.zoom, &format!("{:.0}%", t.zoom * 100.0)) {
                            t.zoom = z.clamp(0.5, 3.0);
                        }
                    }
                    Tab::Slides(t) => {
                        let fit = t.zoom.is_none();
                        let (r, resp) = ui.allocate_exact_size(vec2(20.0, 18.0), Sense::click());
                        if resp.hovered() || fit {
                            ui.painter().rect_filled(r, 1.0, if fit { p.pressed } else { p.hover });
                        }
                        icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(14.0)), Icon::Fit, &p, true);
                        if resp.on_hover_text("Fit slide to window").clicked() {
                            t.zoom = None;
                        }
                        let z = t.zoom.unwrap_or(t.fit_zoom);
                        if let Some(z) = ribbon::zoom_slider(ui, z, &format!("{:.0}%", z * 100.0)) {
                            t.zoom = Some(z.clamp(0.1, 4.0));
                        }
                    }
                    Tab::Start => {}
                }
                if let Some((n, _)) = notice {
                    ui.add_space(12.0);
                    ui.label(RichText::new(n).color(p.muted));
                }
            });
        });
    }

    // ------------------------------------------------------------ shortcuts

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let sc = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if sc(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            self.save(self.active, true);
        } else if sc(Modifiers::COMMAND, Key::S) {
            self.save(self.active, false);
        }
        if sc(Modifiers::NONE, Key::F7) {
            if let Tab::Doc(t) = &mut self.tabs[self.active] {
                t.open_spelling();
            }
        }
        if sc(Modifiers::COMMAND, Key::P) && self.active > 0 {
            self.backstage = Some(Page::Print);
        }
        if sc(Modifiers::COMMAND, Key::O) {
            self.open_dialog();
        }
        if sc(Modifiers::COMMAND, Key::N) {
            let kind = self.tabs[self.active].kind().unwrap_or(Kind::Document);
            self.new_doc(kind, None);
        }
        if sc(Modifiers::COMMAND, Key::W) {
            self.request_close(self.active);
        }
        if sc(Modifiers::COMMAND, Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.backstage.is_some() && sc(Modifiers::NONE, Key::Escape) {
            self.backstage = None;
        }
        if sc(Modifiers::COMMAND, Key::F1) {
            self.ribbon_collapsed = !self.ribbon_collapsed;
        }
        if sc(Modifiers::NONE, Key::F11) {
            let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
        }
        if sc(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab) {
            self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
        } else if sc(Modifiers::COMMAND, Key::Tab) {
            self.active = (self.active + 1) % self.tabs.len();
        }
    }

    // ------------------------------------------------------------ dialogs

    fn app_dialogs(&mut self, ctx: &egui::Context) {
        let mut close = false;
        match &mut self.dialog {
            AppDialog::None => {}
            AppDialog::Message(title, msg) => {
                let (t, m) = (title.clone(), msg.clone());
                crate::doc::view::modal(ctx, &t, &mut close, |ui| {
                    ui.label(m);
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.button("OK").clicked()).inner
                })
                .then(|| close = true);
            }
            AppDialog::About => {
                crate::doc::view::modal(ctx, "About Affice", &mut close, |ui| {
                    ui.label(format!("Affice {}", env!("CARGO_PKG_VERSION")));
                    ui.label(RichText::new("Documents, spreadsheets and presentations.").color(pal(ui.ctx()).muted));
                    ui.add_space(6.0);
                    ui.label("Reads and writes .docx, .odt, .rtf, .html, .md, .txt, .xlsx, .ods, .csv, .pptx and .odp.");
                    ui.label("Fonts: Inter, Carlito, Caladea, Liberation Mono and DejaVu Sans (SIL OFL / free licences).");
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.button("Close").clicked()).inner
                })
                .then(|| close = true);
            }
            AppDialog::Shortcuts => {
                crate::doc::view::modal(ctx, "Keyboard Shortcuts", &mut close, |ui| {
                    egui::Grid::new("keys").num_columns(2).striped(true).spacing([24.0, 4.0]).show(ui, |ui| {
                        for (k, v) in [
                            ("Ctrl+N", "New (same kind as the current tab)"),
                            ("Ctrl+O", "Open"),
                            ("Ctrl+S / Ctrl+Shift+S", "Save / Save As"),
                            ("Ctrl+W", "Close tab"),
                            ("Ctrl+Tab", "Next tab"),
                            ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
                            ("Ctrl+F", "Find and replace"),
                            ("Ctrl+B / I / U", "Bold / italic / underline"),
                            ("Ctrl+K", "Insert link (documents)"),
                            ("Ctrl+Enter", "Page break (documents)"),
                            ("Ctrl+Alt+1…3", "Heading 1–3 (documents)"),
                            ("F2", "Edit cell (spreadsheets)"),
                            ("Ctrl+Arrow", "Jump to edge of data (spreadsheets)"),
                            ("Ctrl+P", "Print and PDF export"),
                            ("F7", "Spelling (documents)"),
                            ("Ctrl+Shift+L", "Filter (spreadsheets)"),
                            ("Ctrl+`", "Show formulas (spreadsheets)"),
                            ("F5 / Shift+F5", "Slide show from start / current slide"),
                            ("Alt+F5", "Presenter View"),
                            ("F11", "Full screen"),
                        ] {
                            ui.label(RichText::new(k).monospace());
                            ui.label(v);
                            ui.end_row();
                        }
                    });
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.button("Close").clicked()).inner
                })
                .then(|| close = true);
            }
            AppDialog::ConfirmClose { tab, quit } => {
                let (tab, quit) = (*tab, *quit);
                let name = self.tabs.get(tab).map(|t| t.title()).unwrap_or_default();
                let mut choice = 0;
                crate::doc::view::modal(ctx, "Save changes?", &mut close, |ui| {
                    ui.label(format!("“{name}” has unsaved changes."));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Don't Save").clicked() {
                            choice = 2;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new("Save").color(Color32::WHITE)).fill(pal(ui.ctx()).accent)).clicked() {
                                choice = 1;
                            }
                            if ui.button("Cancel").clicked() {
                                choice = 3;
                            }
                        });
                    });
                    false
                });
                if close {
                    self.quitting = false;
                }
                match choice {
                    1 => {
                        self.dialog = AppDialog::None;
                        if self.save(tab, false) {
                            self.close_now(tab);
                            if quit {
                                self.continue_quit(ctx);
                            }
                        } else {
                            self.quitting = false;
                        }
                    }
                    2 => {
                        self.dialog = AppDialog::None;
                        if let Some(t) = self.tabs.get_mut(tab) {
                            match t {
                                Tab::Doc(d) => d.dirty = false,
                                Tab::Sheet(d) => d.dirty = false,
                                Tab::Slides(d) => d.dirty = false,
                                Tab::Start => {}
                            }
                        }
                        self.close_now(tab);
                        if quit {
                            self.continue_quit(ctx);
                        }
                    }
                    3 => {
                        self.dialog = AppDialog::None;
                        self.quitting = false;
                    }
                    _ => {}
                }
            }
        }
        if close {
            self.dialog = AppDialog::None;
        }
    }

    fn continue_quit(&mut self, ctx: &egui::Context) {
        if let Some(i) = self.tabs.iter().position(|t| t.dirty()) {
            self.quitting = true;
            self.active = i;
            self.dialog = AppDialog::ConfirmClose { tab: i, quit: true };
        } else {
            self.quitting = false;
            self.allow_close = true;
            self.dialog = AppDialog::None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

fn sniff(bytes: &[u8]) -> Kind {
    if bytes.starts_with(b"AFFICE2\n") {
        // the kind is inside the compressed body; try each reader
        if affice_core::native::read::<affice_sheets::Workbook>("sheet", bytes).is_ok() {
            return Kind::Spreadsheet;
        }
        if affice_core::native::read::<affice_slides::model::Presentation>("presentation", bytes).is_ok() {
            return Kind::Presentation;
        }
        return Kind::Document;
    }
    if bytes.starts_with(b"PK") {
        let s = String::from_utf8_lossy(&bytes[..bytes.len().min(4000)]).to_string();
        if s.contains("ppt/") || s.contains("presentation") {
            return Kind::Presentation;
        }
        if s.contains("xl/") || s.contains("spreadsheet") {
            return Kind::Spreadsheet;
        }
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Kind::Spreadsheet;
    }
    Kind::Document
}

impl eframe::App for AfficeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.images.tick();
        // closing the window with unsaved work asks first
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.tabs.iter().any(|t| t.dirty()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if !self.quitting {
                    self.continue_quit(ctx);
                }
            }
        }
        // files dropped on the window
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for p in dropped {
            self.open_path(&p);
        }
        for i in std::mem::take(&mut self.pending_close) {
            self.request_close(i);
        }
        let in_show = matches!(&self.tabs[self.active], Tab::Slides(t) if t.showing());
        if !in_show && matches!(self.dialog, AppDialog::None) {
            self.shortcuts(ctx);
        }
        self.active = self.active.min(self.tabs.len() - 1);

        if in_show {
            if let Tab::Slides(t) = &mut self.tabs[self.active] {
                t.show_ui(ctx, &mut self.images);
            }
            return;
        }

        let active = self.active;
        if let Some(f) = self.refocus_at {
            if ctx.cumulative_frame_nr() >= f {
                self.refocus_at = None;
                if !ctx.wants_keyboard_input() {
                    match &mut self.tabs[active] {
                        Tab::Doc(t) => t.focus_next = true,
                        Tab::Sheet(t) => t.focus_next = true,
                        _ => {}
                    }
                }
            } else {
                ctx.request_repaint();
            }
        }
        let accent = match &self.tabs[active] {
            Tab::Start => theme::HOME_ACCENT,
            Tab::Doc(_) => theme::DOC_ACCENT,
            Tab::Sheet(_) => theme::SHEET_ACCENT,
            Tab::Slides(_) => theme::SLIDE_ACCENT,
        };
        theme::set_accent(ctx, accent, self.settings.dark);
        let p = pal(ctx);
        let on_start = matches!(self.tabs[active], Tab::Start);
        if on_start {
            self.backstage = None;
        }
        egui::TopBottomPanel::top("band").exact_height(32.0).frame(egui::Frame::new()).show_separator_line(false).show(ctx, |ui| {
            self.band(ui);
        });
        let in_backstage = on_start || self.backstage.is_some();
        if !in_backstage {
            egui::TopBottomPanel::top("ribbon-tabs").exact_height(28.0).frame(egui::Frame::new()).show_separator_line(false).show(ctx, |ui| {
                self.ribbon_tab_row(ui);
            });
            if !self.ribbon_collapsed {
                egui::TopBottomPanel::top("ribbon")
                    .exact_height(ribbon::BODY)
                    .frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin { left: 4, right: 4, top: 3, bottom: 0 }))
                    .show_separator_line(false)
                    .show(ctx, |ui| {
                        self.ribbon_body(ui);
                        // a click on a ribbon button takes the keyboard away from the page; give it
                        // back on the next frame unless a field in the ribbon took it
                        let over = ui.ctx().pointer_interact_pos().map(|pos| ui.max_rect().contains(pos)).unwrap_or(false);
                        if over && ui.input(|i| i.pointer.any_click()) {
                            self.refocus_at = Some(ui.ctx().cumulative_frame_nr() + 1);
                            ui.ctx().request_repaint();
                        }
                        let r = ui.max_rect().expand2(vec2(4.0, 0.0));
                        ui.painter().hline(r.x_range(), r.bottom() - 0.5, theme::stroke(1.0, p.hairline));
                    });
            } else {
                egui::TopBottomPanel::top("ribbon-line")
                    .exact_height(1.0)
                    .frame(egui::Frame::new().fill(p.hairline))
                    .show_separator_line(false)
                    .show(ctx, |_| {});
            }
            if self.settings.show_status_bar {
                egui::TopBottomPanel::bottom("status")
                    .exact_height(24.0)
                    .frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin::symmetric(10, 2)))
                    .show_separator_line(false)
                    .show(ctx, |ui| {
                        let r = ui.max_rect().expand2(vec2(10.0, 2.0));
                        ui.painter().hline(r.x_range(), r.top() + 0.5, theme::stroke(1.0, p.hairline));
                        self.status_bar(ui);
                    });
            }
            match &mut self.tabs[active] {
                Tab::Doc(t) => t.side_panels(ctx),
                Tab::Sheet(t) => t.side_panels(ctx),
                Tab::Slides(t) => t.side_panels(ctx, &mut self.images),
                Tab::Start => {}
            }
        }
        if self.backstage == Some(Page::Print) && !on_start {
            if self.print.printers.is_none() {
                let found = pdf::printers();
                self.print.opts.printer = if found.is_empty() { 1 } else { 0 };
                self.print.printers = Some(found);
            }
            let key = (active, pdf::PrintOptions { range: None, copies: 1, printer: 0, ..self.print.opts.clone() });
            if self.print.made_for.as_ref() != Some(&key) {
                self.print.pages = self.pdf_pages(ctx, active, &key.1);
                self.print.made_for = Some(key);
            }
        } else {
            self.print.made_for = None;
        }
        let mut bs_action = None;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(if in_backstage { p.panel } else { p.desk })).show(ctx, |ui| {
            if on_start {
                bs_action = backstage::show(ui, &mut self.home_page, &mut self.settings, None, &mut self.print);
            } else if let Some(mut page) = self.backstage {
                let info = self.file_info();
                bs_action = backstage::show(ui, &mut page, &mut self.settings, info.as_ref(), &mut self.print);
                if self.backstage.is_some() {
                    self.backstage = Some(page);
                }
            } else {
                match &mut self.tabs[active] {
                    Tab::Start => {}
                    Tab::Doc(t) => t.canvas(ui, &mut self.images),
                    Tab::Sheet(t) => t.central(ui),
                    Tab::Slides(t) => t.central(ui, &mut self.images),
                }
            }
        });
        if !in_backstage {
            match &mut self.tabs[active] {
                Tab::Doc(t) => t.dialogs(ctx),
                Tab::Sheet(t) => t.dialogs(ctx),
                Tab::Slides(t) => t.dialogs(ctx),
                Tab::Start => {}
            }
        }
        if let Some(a) = bs_action {
            self.backstage_action(ctx, a);
        }
        self.app_dialogs(ctx);
        let title = match &self.tabs[self.active] {
            Tab::Start => "Affice".to_string(),
            t => format!("{}{} — Affice", t.title(), if t.dirty() { " •" } else { "" }),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.settings.save();
    }
}
