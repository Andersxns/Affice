//! The application window: menu bar, tab strip, toolbar, status bar and file handling.

use crate::doc::DocTab;
use crate::images::ImageCache;
use crate::settings::Settings;
use crate::sheet::SheetTab;
use crate::slides::SlidesTab;
use crate::templates::{self, Kind};
use crate::theme::{self, pal};
use crate::widgets;
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, RichText, Sense, Stroke, Ui};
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
    Settings,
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
}

const DOC_EXT: &[&str] = &["docx", "odt", "rtf", "html", "md", "txt", "afdoc"];
const SHEET_EXT: &[&str] = &["xlsx", "ods", "csv", "tsv", "afsheet"];
const SLIDE_EXT: &[&str] = &["pptx", "odp", "afslides"];

impl AfficeApp {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>) -> AfficeApp {
        let settings = Settings::load();
        theme::install_fonts(&cc.egui_ctx);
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

    fn export(&mut self, idx: usize, ext: &str, label: &str) {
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

    // ------------------------------------------------------------ menu bar

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| self.file_menu(ui));
            let active = self.active;
            ui.menu_button("Edit", |ui| match &mut self.tabs[active] {
                Tab::Doc(t) => t.menu_edit(ui),
                Tab::Sheet(t) => t.menu_edit(ui),
                Tab::Slides(t) => t.menu_edit(ui),
                Tab::Start => {
                    ui.add_enabled(false, egui::Button::new("Undo"));
                    ui.add_enabled(false, egui::Button::new("Redo"));
                }
            });
            ui.menu_button("View", |ui| {
                match &mut self.tabs[active] {
                    Tab::Doc(t) => t.menu_view(ui),
                    Tab::Sheet(t) => t.menu_view(ui),
                    Tab::Slides(t) => t.menu_view(ui),
                    Tab::Start => {}
                }
                if !matches!(self.tabs[active], Tab::Start) {
                    ui.separator();
                }
                if ui.checkbox(&mut self.settings.show_status_bar, "Status Bar").changed() {
                    self.settings.save();
                }
                if ui.checkbox(&mut self.settings.dark, "Dark Theme").changed() {
                    theme::apply_style(ui.ctx(), self.settings.dark);
                    self.settings.save();
                }
                if ui.add(egui::Button::new("Full Screen").shortcut_text("F11")).clicked() {
                    let fs = ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
                }
            });
            ui.add_enabled_ui(!matches!(self.tabs[active], Tab::Start), |ui| {
                ui.menu_button("Insert", |ui| match &mut self.tabs[active] {
                    Tab::Doc(t) => t.menu_insert(ui),
                    Tab::Sheet(t) => t.menu_insert(ui),
                    Tab::Slides(t) => t.menu_insert(ui),
                    Tab::Start => {}
                });
                ui.menu_button("Format", |ui| match &mut self.tabs[active] {
                    Tab::Doc(t) => t.menu_format(ui),
                    Tab::Sheet(t) => t.menu_format(ui),
                    Tab::Slides(t) => t.menu_format(ui),
                    Tab::Start => {}
                });
            });
            ui.menu_button("Tools", |ui| {
                match &mut self.tabs[active] {
                    Tab::Doc(t) => t.menu_tools(ui),
                    Tab::Sheet(t) => t.menu_tools(ui),
                    Tab::Slides(t) => t.menu_tools(ui),
                    Tab::Start => {}
                }
                if !matches!(self.tabs[active], Tab::Start) {
                    ui.separator();
                }
                if ui.button("Settings…").clicked() {
                    self.dialog = AppDialog::Settings;
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("Keyboard Shortcuts").clicked() {
                    self.dialog = AppDialog::Shortcuts;
                }
                if ui.button("About Affice").clicked() {
                    self.dialog = AppDialog::About;
                }
            });
        });
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        ui.menu_button("New", |ui| {
            if ui.add(egui::Button::new("Document").shortcut_text("Ctrl+N")).clicked() {
                self.new_doc(Kind::Document, None);
            }
            if ui.button("Spreadsheet").clicked() {
                self.new_doc(Kind::Spreadsheet, None);
            }
            if ui.button("Presentation").clicked() {
                self.new_doc(Kind::Presentation, None);
            }
        });
        if ui.add(egui::Button::new("Open…").shortcut_text("Ctrl+O")).clicked() {
            ui.close();
            self.open_dialog();
        }
        let recent: Vec<PathBuf> = self.settings.recent.iter().take(10).map(|r| r.path.clone()).collect();
        ui.add_enabled_ui(!recent.is_empty(), |ui| {
            ui.menu_button("Open Recent", |ui| {
                for p in recent {
                    let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    if ui.button(name).on_hover_text(p.display().to_string()).clicked() {
                        self.open_path(&p);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Clear List").clicked() {
                    self.settings.recent.clear();
                    self.settings.save();
                }
            });
        });
        ui.separator();
        let idx = self.active;
        let editable = !matches!(self.tabs[idx], Tab::Start);
        if ui.add_enabled(editable, egui::Button::new("Save").shortcut_text("Ctrl+S")).clicked() {
            ui.close();
            self.save(idx, false);
        }
        if ui.add_enabled(editable, egui::Button::new("Save As…").shortcut_text("Ctrl+Shift+S")).clicked() {
            ui.close();
            self.save(idx, true);
        }
        ui.add_enabled_ui(editable, |ui| {
            ui.menu_button("Export", |ui| {
                let items: &[(&str, &str)] = match self.tabs[idx] {
                    Tab::Doc(_) => &[
                        ("docx", "Word document (.docx)"),
                        ("odt", "OpenDocument text (.odt)"),
                        ("rtf", "Rich text (.rtf)"),
                        ("html", "Web page (.html)"),
                        ("md", "Markdown (.md)"),
                        ("txt", "Plain text (.txt)"),
                    ],
                    Tab::Sheet(_) => &[
                        ("xlsx", "Excel workbook (.xlsx)"),
                        ("ods", "OpenDocument spreadsheet (.ods)"),
                        ("csv", "CSV, current sheet (.csv)"),
                        ("tsv", "Tab-separated, current sheet (.tsv)"),
                        ("html", "Web page, current sheet (.html)"),
                        ("md", "Markdown table (.md)"),
                        ("json", "JSON, current sheet (.json)"),
                    ],
                    Tab::Slides(_) => &[("pptx", "PowerPoint (.pptx)"), ("odp", "OpenDocument presentation (.odp)"), ("txt", "Outline as text (.txt)")],
                    Tab::Start => &[],
                };
                for (ext, label) in items {
                    if ui.button(*label).clicked() {
                        ui.close();
                        self.export(idx, ext, label);
                    }
                }
            });
        });
        ui.separator();
        if ui.add_enabled(editable, egui::Button::new("Close Tab").shortcut_text("Ctrl+W")).clicked() {
            self.request_close(idx);
        }
        if ui.add(egui::Button::new("Quit").shortcut_text("Ctrl+Q")).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    // ------------------------------------------------------------ tab strip

    fn tab_strip(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let mut close = None;
        let mut activate = None;
        egui::ScrollArea::horizontal().id_salt("tabs").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (i, t) in self.tabs.iter().enumerate() {
                    let active = i == self.active;
                    let title = format!("{}{}", t.title(), if t.dirty() { " •" } else { "" });
                    let font = egui::FontId::proportional(12.5);
                    let galley = ui.painter().layout_no_wrap(title, font, if active { p.text } else { p.muted });
                    let close_w = if i == 0 { 0.0 } else { 18.0 };
                    let w = (galley.size().x + 24.0 + close_w).clamp(70.0, 240.0);
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 28.0), Sense::click());
                    let painter = ui.painter();
                    if active {
                        painter.rect_filled(rect, 0.0, p.panel);
                        painter.hline(rect.x_range(), rect.top() + 0.5, crate::theme::stroke(2.0, p.accent));
                        painter.vline(rect.left(), rect.y_range(), crate::theme::stroke(1.0, p.hairline));
                        painter.vline(rect.right(), rect.y_range(), crate::theme::stroke(1.0, p.hairline));
                    } else if resp.hovered() {
                        painter.rect_filled(rect, 0.0, p.hover);
                    }
                    let text_pos = egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0);
                    painter.with_clip_rect(rect.shrink2(egui::vec2(4.0, 0.0))).galley(text_pos, galley, p.text);
                    if i > 0 {
                        let cr = egui::Rect::from_center_size(egui::pos2(rect.right() - 13.0, rect.center().y), egui::vec2(16.0, 16.0));
                        let cresp = ui.interact(cr, ui.id().with(("close", i)), Sense::click());
                        if cresp.hovered() {
                            ui.painter().rect_filled(cr, 2.0, p.hover.gamma_multiply(1.2));
                        }
                        if active || resp.hovered() || cresp.hovered() {
                            let c = cr.center();
                            let s = 3.5;
                            let st = crate::theme::stroke(1.2, p.muted);
                            ui.painter().line_segment([c - egui::vec2(s, s), c + egui::vec2(s, s)], st);
                            ui.painter().line_segment([c + egui::vec2(-s, s), c + egui::vec2(s, -s)], st);
                        }
                        if cresp.clicked() {
                            close = Some(i);
                        }
                    }
                    if resp.middle_clicked() && i > 0 {
                        close = Some(i);
                    } else if resp.clicked() {
                        activate = Some(i);
                    }
                    let path = t.path().map(|p| p.display().to_string());
                    if let Some(path) = path {
                        resp.on_hover_text(path);
                    }
                }
            });
        });
        if let Some(i) = activate {
            self.active = i;
        }
        if let Some(i) = close {
            self.request_close(i);
        }
    }

    // ------------------------------------------------------------ shortcuts

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let sc = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if sc(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            self.save(self.active, true);
        } else if sc(Modifiers::COMMAND, Key::S) {
            self.save(self.active, false);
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
                            ("F5 / Shift+F5", "Slide show from start / current slide"),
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
            AppDialog::Settings => {
                let s = &mut self.settings;
                let mut changed = false;
                let mut restyle = false;
                crate::doc::view::modal(ctx, "Settings", &mut close, |ui| {
                    egui::Grid::new("settings").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                        widgets::row(ui, "Author name", |ui| {
                            changed |= ui.add(egui::TextEdit::singleline(&mut s.author).desired_width(200.0)).changed();
                        });
                        widgets::row(ui, "Theme", |ui| {
                            if ui.radio_value(&mut s.dark, false, "Light").changed() || ui.radio_value(&mut s.dark, true, "Dark").changed() {
                                restyle = true;
                            }
                        });
                        widgets::row(ui, "Interface size", |ui| {
                            for (v, l) in [(0.9, "Small"), (1.0, "Normal"), (1.15, "Large"), (1.3, "Larger")] {
                                if ui.radio((s.ui_scale - v as f32).abs() < 0.01, l).clicked() {
                                    s.ui_scale = v;
                                    ui.ctx().set_zoom_factor(v);
                                    changed = true;
                                }
                            }
                        });
                        widgets::row(ui, "", |ui| {
                            changed |= ui.checkbox(&mut s.show_status_bar, "Show status bar").changed();
                        });
                    });
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.button("Close").clicked()).inner
                })
                .then(|| close = true);
                if restyle {
                    theme::apply_style(ctx, s.dark);
                    changed = true;
                }
                if changed {
                    s.save();
                }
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
        let p = pal(ctx);

        if in_show {
            if let Tab::Slides(t) = &mut self.tabs[self.active] {
                t.show_ui(ctx, &mut self.images);
            }
            return;
        }

        egui::TopBottomPanel::top("menu").frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin::symmetric(6, 2))).show(ctx, |ui| {
            self.menu_bar(ui);
        });
        egui::TopBottomPanel::top("tabs").exact_height(28.0).frame(egui::Frame::new().fill(p.window).stroke(Stroke::NONE)).show(ctx, |ui| {
            self.tab_strip(ui);
            let r = ui.max_rect();
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, crate::theme::stroke(1.0, p.hairline));
        });
        let active = self.active;
        if !matches!(self.tabs[active], Tab::Start) {
            egui::TopBottomPanel::top("toolbar").exact_height(32.0).frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(6, 3))).show(
                ctx,
                |ui| {
                    // toolbar buttons and menus stay flat until hovered
                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                    match &mut self.tabs[active] {
                        Tab::Doc(t) => t.toolbar(ui),
                        Tab::Sheet(t) => t.toolbar(ui),
                        Tab::Slides(t) => t.toolbar(ui),
                        Tab::Start => {}
                    }
                    let r = ui.max_rect().expand2(egui::vec2(6.0, 3.0));
                    ui.painter().hline(r.x_range(), r.bottom() - 0.5, crate::theme::stroke(1.0, p.hairline));
                },
            );
        }
        if self.settings.show_status_bar {
            let notice = self.notice.clone().filter(|(_, t)| ctx.input(|i| i.time) - t < 4.0);
            egui::TopBottomPanel::bottom("status")
                .exact_height(24.0)
                .frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin::symmetric(10, 2)))
                .show(ctx, |ui| {
                    let r = ui.max_rect().expand2(egui::vec2(10.0, 2.0));
                    ui.painter().hline(r.x_range(), r.top() + 0.5, crate::theme::stroke(1.0, p.hairline));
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
                        if let Some((n, _)) = notice {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(n);
                            });
                        }
                    });
                });
        }
        match &mut self.tabs[active] {
            Tab::Doc(t) => t.side_panels(ctx),
            Tab::Sheet(t) => t.side_panels(ctx),
            Tab::Slides(t) => t.side_panels(ctx, &mut self.images),
            Tab::Start => {}
        }
        let mut start_action = None;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(if matches!(self.tabs[active], Tab::Start) { p.panel } else { p.desk })).show(ctx, |ui| {
            match &mut self.tabs[active] {
                Tab::Start => start_action = crate::start::show(ui, &self.settings),
                Tab::Doc(t) => t.canvas(ui, &mut self.images),
                Tab::Sheet(t) => t.central(ui),
                Tab::Slides(t) => t.central(ui, &mut self.images),
            }
        });
        match &mut self.tabs[active] {
            Tab::Doc(t) => t.dialogs(ctx),
            Tab::Sheet(t) => t.dialogs(ctx),
            Tab::Slides(t) => t.dialogs(ctx),
            Tab::Start => {}
        }
        if let Some(a) = start_action {
            match a {
                crate::start::Action::New(k, tpl) => self.new_doc(k, tpl),
                crate::start::Action::Open => self.open_dialog(),
                crate::start::Action::OpenPath(p) => {
                    if p.exists() {
                        self.open_path(&p);
                    } else {
                        self.settings.recent.retain(|r| r.path != p);
                        self.settings.save();
                        self.notify(ctx, "That file no longer exists");
                    }
                }
                crate::start::Action::Forget(p) => {
                    self.settings.recent.retain(|r| r.path != p);
                    self.settings.save();
                }
            }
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
