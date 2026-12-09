//! The File view (backstage) and the Home screen: a coloured rail of commands on the left, and
//! pages for starting new files, opening recent ones, file info, export, options and about.

use crate::icons::{self, Icon};
use crate::pdf::{self, Fit, Paper, PrintOptions, SheetScope, SlideLayout};
use crate::settings::{when, Settings};
use crate::templates::{Kind, TEMPLATES};
use crate::theme::{self, pal, ui_bold, Palette, DOC_ACCENT, SHEET_ACCENT, SLIDE_ACCENT};
use eframe::egui::{self, vec2, Align2, Color32, CursorIcon, FontId, Rect, RichText, Sense, Ui, Vec2};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    New,
    Open,
    Info,
    Print,
    Export,
    Options,
    About,
}

pub enum Action {
    Back,
    New(Kind, Option<&'static str>),
    Browse,
    OpenPath(PathBuf),
    Forget(PathBuf),
    Save,
    SaveAs,
    Export(&'static str, &'static str),
    Print,
    Close,
    Restyle,
    Shortcuts,
}

/// What the backstage knows about the file in the active tab.
pub struct FileInfo {
    pub title: String,
    pub path: Option<PathBuf>,
    pub kind: Kind,
    pub dirty: bool,
    pub stats: Vec<(String, String)>,
    pub exports: &'static [(&'static str, &'static str)],
}

/// The Print page's state: the choices, the printers found, and the pages made from them.
#[derive(Default)]
pub struct PrintView {
    pub opts: PrintOptions,
    pub printers: Option<Vec<String>>,
    pub pages: Vec<pdf::Page>,
    pub shown: usize,
    /// The options and tab the pages were made for.
    pub made_for: Option<(usize, PrintOptions)>,
    pub custom_range: bool,
}

impl PrintView {
    /// Where the Print button sends the file: a printer, or one of the two extra choices.
    pub fn destinations(&self) -> Vec<String> {
        let mut v = self.printers.clone().unwrap_or_default();
        v.push("Save as PDF".into());
        v.push("Open in PDF viewer".into());
        v
    }
}

pub fn kind_accent(k: Kind) -> Color32 {
    match k {
        Kind::Document => DOC_ACCENT,
        Kind::Spreadsheet => SHEET_ACCENT,
        Kind::Presentation => SLIDE_ACCENT,
    }
}

/// The rail and the selected page. `file` is None on the Home screen.
pub fn show(ui: &mut Ui, page: &mut Page, settings: &mut Settings, file: Option<&FileInfo>, print: &mut PrintView) -> Option<Action> {
    let p = pal(ui.ctx());
    let band = theme::band();
    let full = ui.max_rect();
    let rail = Rect::from_min_size(full.min, vec2(196.0, full.height()));
    let content = Rect::from_min_max(egui::pos2(rail.right(), full.top()), full.max);
    ui.painter().rect_filled(rail, 0.0, band);
    ui.painter().rect_filled(content, 0.0, p.panel);
    let mut action = None;

    // ---- rail
    ui.scope_builder(egui::UiBuilder::new().max_rect(rail.shrink2(vec2(0.0, 8.0))), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let on = |ui: &mut Ui, icon: Option<Icon>, label: &str, selected: bool| -> bool {
            let (r, resp) = ui.allocate_exact_size(vec2(rail.width(), 40.0), Sense::click());
            let fill = if selected {
                Some(theme::mix(band, Color32::BLACK, 0.25))
            } else if resp.hovered() {
                Some(theme::mix(band, Color32::WHITE, 0.15))
            } else {
                None
            };
            if let Some(f) = fill {
                ui.painter().rect_filled(r, 0.0, f);
            }
            let mut wp = p;
            wp.text = Color32::WHITE;
            wp.accent = Color32::WHITE;
            wp.panel = band;
            let mut x = r.left() + 22.0;
            if let Some(i) = icon {
                icons::paint(ui.painter(), Rect::from_min_size(egui::pos2(x, r.center().y - 9.0), Vec2::splat(18.0)), i, &wp, true);
                x += 30.0;
            }
            ui.painter().text(egui::pos2(x, r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), Color32::WHITE);
            resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
        };
        if file.is_some() && on(ui, Some(Icon::Back), "", false) {
            action = Some(Action::Back);
        }
        ui.add_space(4.0);
        if on(ui, Some(Icon::Home), "Home", *page == Page::Home) {
            *page = Page::Home;
        }
        if on(ui, Some(Icon::Page), "New", *page == Page::New) {
            *page = Page::New;
        }
        if on(ui, Some(Icon::Folder), "Open", *page == Page::Open) {
            *page = Page::Open;
        }
        if let Some(f) = file {
            rail_sep(ui, rail.width());
            if on(ui, None, "Info", *page == Page::Info) {
                *page = Page::Info;
            }
            if on(ui, None, "Save", false) {
                action = Some(Action::Save);
            }
            if on(ui, None, "Save As", false) {
                action = Some(Action::SaveAs);
            }
            if on(ui, None, "Print", *page == Page::Print) {
                *page = Page::Print;
            }
            if !f.exports.is_empty() && on(ui, None, "Export", *page == Page::Export) {
                *page = Page::Export;
            }
            if on(ui, None, "Close", false) {
                action = Some(Action::Close);
            }
        }
        // bottom items
        let rest = ui.available_height();
        ui.add_space((rest - 3.0 * 40.0 - 8.0).max(8.0));
        if on(ui, None, "Keyboard Shortcuts", false) {
            action = Some(Action::Shortcuts);
        }
        if on(ui, None, "About", *page == Page::About) {
            *page = Page::About;
        }
        if on(ui, None, "Options", *page == Page::Options) {
            *page = Page::Options;
        }
    });

    // ---- page
    let inner = content.shrink2(vec2(44.0, 0.0));
    if let (Page::Print, Some(f)) = (*page, file) {
        print_page(ui, inner, f, print, &mut action);
        return action;
    }
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        egui::ScrollArea::vertical().id_salt(("bs", *page as u8)).auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(28.0);
            match *page {
                Page::Home => {
                    title(ui, "Good to see you");
                    sub(ui, "New");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 14.0);
                        for k in [Kind::Document, Kind::Spreadsheet, Kind::Presentation] {
                            if tile(ui, k, None, blank_label(k)).clicked() {
                                action = Some(Action::New(k, None));
                            }
                        }
                        for t in TEMPLATES.iter().take(3) {
                            if tile(ui, t.kind, Some(t.name), t.name).on_hover_text(t.description).clicked() {
                                action = Some(Action::New(t.kind, Some(t.name)));
                            }
                        }
                    });
                    ui.add_space(4.0);
                    if link(ui, "More templates  →") {
                        *page = Page::New;
                    }
                    ui.add_space(18.0);
                    sub(ui, "Recent");
                    recent_table(ui, settings, &mut action);
                }
                Page::New => {
                    title(ui, "New");
                    for k in [Kind::Document, Kind::Spreadsheet, Kind::Presentation] {
                        sub(ui, k.label());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(10.0, 14.0);
                            if tile(ui, k, None, blank_label(k)).clicked() {
                                action = Some(Action::New(k, None));
                            }
                            for t in TEMPLATES.iter().filter(|t| t.kind == k) {
                                if tile(ui, t.kind, Some(t.name), t.name).on_hover_text(t.description).clicked() {
                                    action = Some(Action::New(t.kind, Some(t.name)));
                                }
                            }
                        });
                        ui.add_space(14.0);
                    }
                }
                Page::Open => {
                    title(ui, "Open");
                    if wide_button(ui, Icon::Folder, "Browse", "Choose a file on this computer (Ctrl+O)") {
                        action = Some(Action::Browse);
                    }
                    ui.add_space(18.0);
                    sub(ui, "Recent");
                    recent_table(ui, settings, &mut action);
                }
                Page::Info => {
                    if let Some(f) = file {
                        title(ui, "Info");
                        ui.label(RichText::new(&f.title).font(ui_bold(16.0)));
                        ui.label(RichText::new(f.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Not saved yet".into())).color(p.muted));
                        ui.add_space(16.0);
                        sub(ui, "Properties");
                        egui::Grid::new("info").num_columns(2).spacing(vec2(28.0, 6.0)).show(ui, |ui| {
                            let mut rows = vec![("Type".to_string(), f.kind.label().to_string())];
                            rows.push(("Changes".into(), if f.dirty { "Not saved".into() } else { "All changes saved".into() }));
                            rows.extend(f.stats.iter().cloned());
                            for (k, v) in rows.into_iter().filter(|(_, v)| !v.is_empty()) {
                                ui.label(RichText::new(k).color(p.muted));
                                ui.label(v);
                                ui.end_row();
                            }
                        });
                        ui.add_space(18.0);
                        if let Some(path) = &f.path {
                            if let Some(dir) = path.parent() {
                                if link(ui, "Copy folder path") {
                                    ui.ctx().copy_text(dir.display().to_string());
                                }
                            }
                        }
                    }
                }
                Page::Print => {}
                Page::Export => {
                    if let Some(f) = file {
                        title(ui, "Export");
                        sub(ui, "Save a copy in another format");
                        for (ext, label) in f.exports {
                            if wide_button(ui, Icon::Export, label, &format!("Save a copy as .{ext}")) {
                                action = Some(Action::Export(ext, label));
                            }
                            ui.add_space(4.0);
                        }
                    }
                }
                Page::Options => {
                    title(ui, "Options");
                    let mut changed = false;
                    egui::Grid::new("opts").num_columns(2).spacing(vec2(28.0, 12.0)).show(ui, |ui| {
                        ui.label(RichText::new("User name").color(p.muted));
                        changed |= ui.add(egui::TextEdit::singleline(&mut settings.author).desired_width(240.0)).changed();
                        ui.end_row();
                        ui.label(RichText::new("Office theme").color(p.muted));
                        ui.horizontal(|ui| {
                            if ui.radio_value(&mut settings.dark, false, "Colorful").changed() || ui.radio_value(&mut settings.dark, true, "Dark").changed() {
                                action = Some(Action::Restyle);
                                changed = true;
                            }
                        });
                        ui.end_row();
                        ui.label(RichText::new("Interface size").color(p.muted));
                        ui.horizontal(|ui| {
                            for (v, l) in [(0.9, "Small"), (1.0, "Normal"), (1.15, "Large"), (1.3, "Larger")] {
                                if ui.radio((settings.ui_scale - v as f32).abs() < 0.01, l).clicked() {
                                    settings.ui_scale = v;
                                    ui.ctx().set_zoom_factor(v);
                                    changed = true;
                                }
                            }
                        });
                        ui.end_row();
                        ui.label(RichText::new("Window").color(p.muted));
                        changed |= ui.checkbox(&mut settings.show_status_bar, "Show the status bar").changed();
                        ui.end_row();
                        ui.label(RichText::new("Recent files").color(p.muted));
                        if ui.button("Clear the list of recent files").clicked() {
                            settings.recent.clear();
                            changed = true;
                        }
                        ui.end_row();
                    });
                    if changed {
                        settings.save();
                    }
                }
                Page::About => {
                    title(ui, "About Affice");
                    ui.label(RichText::new(format!("Affice {}", env!("CARGO_PKG_VERSION"))).font(ui_bold(15.0)));
                    ui.label(RichText::new("Documents, spreadsheets and presentations. Free and open source under the MIT License.").color(p.muted));
                    ui.add_space(14.0);
                    sub(ui, "File formats");
                    ui.label("Documents: .docx, .odt, .rtf, .html, .md, .txt and .afdoc");
                    ui.label("Sheets: .xlsx, .ods, .csv, .tsv and .afsheet (opens the values of .xls and .xlsb)");
                    ui.label("Slides: .pptx, .odp and .afslides");
                    ui.add_space(14.0);
                    sub(ui, "Fonts");
                    ui.label("Carlito, Caladea, Inter and Liberation Mono (SIL Open Font License), DejaVu Sans (Bitstream Vera license).");
                    ui.add_space(14.0);
                    sub(ui, "Dictionary");
                    ui.label(
                        "English (United States) spelling dictionary derived from SCOWL by Kevin Atkinson and others (see assets/dict/LICENSE-en_US.txt).",
                    );
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(
                            "Affice is not affiliated with Microsoft. Microsoft Office, Word, Excel and PowerPoint are trademarks of Microsoft Corporation.",
                        )
                        .small()
                        .color(p.muted),
                    );
                }
            }
            ui.add_space(28.0);
        });
    });
    action
}

fn rail_sep(ui: &mut Ui, w: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 12.0), Sense::hover());
    ui.painter().hline(r.left() + 20.0..=r.right() - 20.0, r.center().y, theme::stroke(1.0, Color32::from_white_alpha(70)));
}

fn title(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).size(30.0).color(pal(ui.ctx()).text));
    ui.add_space(14.0);
}

fn sub(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).size(15.0).color(pal(ui.ctx()).text));
    ui.add_space(8.0);
}

fn link(ui: &mut Ui, t: &str) -> bool {
    let p = pal(ui.ctx());
    ui.add(egui::Label::new(RichText::new(t).color(p.accent)).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn blank_label(k: Kind) -> &'static str {
    match k {
        Kind::Document => "Blank document",
        Kind::Spreadsheet => "Blank workbook",
        Kind::Presentation => "Blank presentation",
    }
}

fn wide_button(ui: &mut Ui, icon: Icon, label: &str, tip: &str) -> bool {
    let p = pal(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(320.0, 48.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 1.0, p.hover);
    }
    icons::paint(ui.painter(), Rect::from_min_size(egui::pos2(r.left() + 12.0, r.center().y - 14.0), Vec2::splat(28.0)), icon, &p, true);
    ui.painter().text(egui::pos2(r.left() + 54.0, r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), p.text);
    resp.on_hover_text(tip).on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A new-file tile: a page, sheet or slide thumbnail with its name underneath.
fn tile(ui: &mut Ui, kind: Kind, template: Option<&str>, label: &str) -> egui::Response {
    let p = pal(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(138.0, 196.0), Sense::click());
    let thumb_h = if kind == Kind::Presentation { 78.0 } else { 160.0 };
    let thumb = Rect::from_min_size(egui::pos2(r.left() + 4.0, r.top() + 4.0 + (160.0 - thumb_h) / 2.0), vec2(130.0, thumb_h));
    if resp.hovered() {
        ui.painter().rect_filled(r, 1.0, p.hover);
    }
    ui.painter().rect_filled(thumb.translate(vec2(1.0, 1.5)), 0.0, Color32::from_black_alpha(30));
    ui.painter().rect_filled(thumb, 0.0, Color32::WHITE);
    ui.painter().rect_stroke(thumb, 0.0, theme::stroke(1.0, if resp.hovered() { p.strong_line } else { p.hairline }), egui::StrokeKind::Inside);
    paint_thumb(ui, thumb, kind, template, &p);
    ui.painter().text(egui::pos2(r.center().x, r.bottom() - 14.0), Align2::CENTER_CENTER, label, FontId::proportional(12.5), p.text);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn paint_thumb(ui: &Ui, r: Rect, kind: Kind, template: Option<&str>, p: &Palette) {
    let painter = ui.painter_at(r);
    let ac = kind_accent(kind);
    let grey = Color32::from_rgb(0xc8, 0xc8, 0xc8);
    match kind {
        Kind::Document => {
            let x0 = r.left() + 16.0;
            let x1 = r.right() - 16.0;
            let mut y = r.top() + 20.0;
            if let Some(t) = template {
                painter.text(egui::pos2(x0, y), Align2::LEFT_CENTER, t, FontId::proportional(10.0), ac);
                y += 14.0;
            }
            for i in 0..14 {
                let short = i % 5 == 4;
                painter.hline(x0..=if short { x0 + (x1 - x0) * 0.6 } else { x1 }, y, theme::stroke(2.0, grey));
                y += if short { 11.0 } else { 7.0 };
                if y > r.bottom() - 12.0 {
                    break;
                }
            }
        }
        Kind::Spreadsheet => {
            let cols = 4;
            let cw = r.width() / cols as f32;
            let rh = 11.0;
            if template.is_some() {
                painter.rect_filled(Rect::from_min_size(r.min, vec2(r.width(), rh)), 0.0, ac);
            }
            let mut y = r.top();
            while y < r.bottom() {
                painter.hline(r.x_range(), y, theme::stroke(1.0, Color32::from_rgb(0xdd, 0xdd, 0xdd)));
                y += rh;
            }
            for c in 1..cols {
                painter.vline(r.left() + c as f32 * cw, r.y_range(), theme::stroke(1.0, Color32::from_rgb(0xdd, 0xdd, 0xdd)));
            }
            painter.rect_stroke(Rect::from_min_size(r.min + vec2(cw, rh), vec2(cw, rh)), 0.0, theme::stroke(1.5, ac), egui::StrokeKind::Inside);
            if let Some(t) = template {
                painter.text(egui::pos2(r.left() + 4.0, r.top() + rh / 2.0), Align2::LEFT_CENTER, t, FontId::proportional(8.5), Color32::WHITE);
            }
        }
        Kind::Presentation => {
            if template.is_some() {
                painter.rect_filled(r.shrink(1.0), 0.0, theme::mix(Color32::WHITE, ac, 0.08));
                painter.rect_filled(Rect::from_min_size(egui::pos2(r.left() + 1.0, r.bottom() - 10.0), vec2(r.width() - 2.0, 9.0)), 0.0, ac);
            }
            painter.text(
                r.center() - vec2(0.0, 8.0),
                Align2::CENTER_CENTER,
                template.unwrap_or("Click to add title"),
                FontId::proportional(11.0),
                p.text.gamma_multiply(0.8),
            );
            painter.hline(r.center().x - 28.0..=r.center().x + 28.0, r.center().y + 8.0, theme::stroke(2.0, grey));
        }
    }
}

fn recent_table(ui: &mut Ui, settings: &Settings, action: &mut Option<Action>) {
    let p = pal(ui.ctx());
    if settings.recent.is_empty() {
        ui.label(RichText::new("Files you open or save appear here.").color(p.muted));
        return;
    }
    let w = ui.available_width().min(900.0);
    let cols_x = [40.0, w * 0.52, w - 8.0];
    let (hdr, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
    let f = FontId::proportional(12.0);
    for (x, t, al) in [(cols_x[0], "Name", Align2::LEFT_CENTER), (cols_x[1], "Location", Align2::LEFT_CENTER), (cols_x[2], "Opened", Align2::RIGHT_CENTER)] {
        ui.painter().text(egui::pos2(hdr.left() + x, hdr.center().y), al, t, f.clone(), p.muted);
    }
    ui.painter().hline(hdr.x_range(), hdr.bottom() - 0.5, theme::stroke(1.0, p.hairline));
    for r in settings.recent.iter().take(20) {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, 0.0, p.hover);
        }
        let painter = ui.painter_at(rect);
        let name = r.path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = r.path.extension().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let kind = Kind::from_ext(&ext);
        // a small coloured file badge
        let badge = Rect::from_center_size(egui::pos2(rect.left() + 18.0, rect.center().y), vec2(18.0, 22.0));
        painter.rect_filled(badge, 1.0, kind.map(kind_accent).unwrap_or(p.muted));
        let letter = match kind {
            Some(Kind::Document) => "D",
            Some(Kind::Spreadsheet) => "S",
            Some(Kind::Presentation) => "P",
            None => "?",
        };
        painter.text(badge.center(), Align2::CENTER_CENTER, letter, ui_bold(11.0), Color32::WHITE);
        let folder = r.path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        let cy = rect.center().y;
        let clip = |x0: f32, x1: f32| painter.with_clip_rect(Rect::from_x_y_ranges(rect.left() + x0..=rect.left() + x1 - 12.0, rect.y_range()));
        clip(cols_x[0], cols_x[1]).text(egui::pos2(rect.left() + cols_x[0], cy), Align2::LEFT_CENTER, &name, FontId::proportional(13.5), p.text);
        clip(cols_x[1], cols_x[2] - 90.0).text(egui::pos2(rect.left() + cols_x[1], cy), Align2::LEFT_CENTER, &folder, FontId::proportional(12.0), p.muted);
        painter.text(egui::pos2(rect.left() + cols_x[2], cy), Align2::RIGHT_CENTER, when(r.opened), FontId::proportional(12.0), p.muted);
        let resp = resp.on_hover_text(r.path.display().to_string()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() {
            *action = Some(Action::OpenPath(r.path.clone()));
        }
        resp.context_menu(|ui| {
            if ui.button("Open").clicked() {
                *action = Some(Action::OpenPath(r.path.clone()));
                ui.close();
            }
            if ui.button("Remove from list").clicked() {
                *action = Some(Action::Forget(r.path.clone()));
                ui.close();
            }
        });
    }
}

fn print_page(ui: &mut Ui, inner: Rect, f: &FileInfo, pv: &mut PrintView, action: &mut Option<Action>) {
    let p = pal(ui.ctx());
    let left = Rect::from_min_size(inner.min, vec2(300.0, inner.height()));
    let right = Rect::from_min_max(egui::pos2(left.right() + 36.0, inner.top() + 28.0), egui::pos2(inner.right() + 30.0, inner.bottom() - 16.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
        egui::ScrollArea::vertical().id_salt("print-opts").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(28.0);
            title(ui, "Print");
            ui.horizontal(|ui| {
                let (r, resp) = ui.allocate_exact_size(vec2(92.0, 92.0), Sense::click());
                let fill = if resp.hovered() { p.hover } else { p.window };
                ui.painter().rect(r, 2.0, fill, theme::stroke(1.0, p.hairline), egui::StrokeKind::Inside);
                icons::paint(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 12.0), Vec2::splat(34.0)), Icon::Print, &p, true);
                ui.painter().text(egui::pos2(r.center().x, r.bottom() - 16.0), Align2::CENTER_CENTER, "Print", FontId::proportional(14.0), p.text);
                if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Print (Ctrl+P)").clicked() {
                    *action = Some(Action::Print);
                }
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.add_space(30.0);
                    ui.horizontal(|ui| {
                        ui.label("Copies:");
                        ui.add(egui::DragValue::new(&mut pv.opts.copies).range(1..=99));
                    });
                });
            });
            ui.add_space(16.0);
            sub(ui, "Printer");
            let dests = pv.destinations();
            pv.opts.printer = pv.opts.printer.min(dests.len() - 1);
            egui::ComboBox::from_id_salt("printer").width(280.0).selected_text(dests[pv.opts.printer].clone()).show_ui(ui, |ui| {
                for (i, d) in dests.iter().enumerate() {
                    ui.selectable_value(&mut pv.opts.printer, i, d);
                }
            });
            if pv.printers.as_ref().is_some_and(|v| v.is_empty()) {
                ui.label(RichText::new("No printers were found. Choose Open in PDF viewer to print from there.").small().color(p.muted));
            }
            ui.add_space(16.0);
            sub(ui, "Settings");
            let wide = 280.0;
            match f.kind {
                Kind::Spreadsheet => {
                    let scopes = [
                        (SheetScope::Active, "Print Active Sheet"),
                        (SheetScope::Workbook, "Print Entire Workbook"),
                        (SheetScope::Selection, "Print Selection"),
                    ];
                    pick(ui, "scope", wide, &mut pv.opts.scope, &scopes);
                }
                Kind::Presentation => {
                    let layouts = [
                        (SlideLayout::Full, "Full Page Slides"),
                        (SlideLayout::Notes, "Notes Pages"),
                        (SlideLayout::Handouts(1), "Handouts: 1 Slide"),
                        (SlideLayout::Handouts(2), "Handouts: 2 Slides"),
                        (SlideLayout::Handouts(3), "Handouts: 3 Slides with lines"),
                        (SlideLayout::Handouts(4), "Handouts: 4 Slides"),
                        (SlideLayout::Handouts(6), "Handouts: 6 Slides"),
                        (SlideLayout::Handouts(9), "Handouts: 9 Slides"),
                    ];
                    pick(ui, "layout", wide, &mut pv.opts.slides, &layouts);
                }
                Kind::Document => {}
            }
            let mut custom = pv.custom_range;
            pick(ui, "range", wide, &mut custom, &[(false, "Print All Pages"), (true, "Custom Print")]);
            if custom != pv.custom_range {
                pv.custom_range = custom;
                pv.opts.range = if custom { Some((1, pv.pages.len().max(1))) } else { None };
            }
            if let Some((a, b)) = &mut pv.opts.range {
                ui.horizontal(|ui| {
                    ui.label("Pages:");
                    ui.add(egui::DragValue::new(a).range(1..=9999));
                    ui.label("to");
                    ui.add(egui::DragValue::new(b).range(1..=9999));
                });
                if *b < *a {
                    *b = *a;
                }
            }
            if f.kind != Kind::Document {
                if f.kind == Kind::Spreadsheet || pv.opts.slides != SlideLayout::Full {
                    if f.kind == Kind::Spreadsheet {
                        pick(ui, "orient", wide, &mut pv.opts.landscape, &[(false, "Portrait Orientation"), (true, "Landscape Orientation")]);
                    }
                    pick(ui, "paper", wide, &mut pv.opts.paper, &[(Paper::Letter, "Letter (8.5\" × 11\")"), (Paper::A4, "A4 (21 cm × 29.7 cm)")]);
                }
                if f.kind == Kind::Spreadsheet {
                    let fits = [
                        (Fit::None, "No Scaling"),
                        (Fit::Sheet, "Fit Sheet on One Page"),
                        (Fit::Columns, "Fit All Columns on One Page"),
                        (Fit::Rows, "Fit All Rows on One Page"),
                    ];
                    pick(ui, "fit", wide, &mut pv.opts.fit, &fits);
                    ui.checkbox(&mut pv.opts.gridlines, "Print gridlines");
                    ui.checkbox(&mut pv.opts.headings, "Print row and column headings");
                }
            } else {
                ui.label(RichText::new("Paper size, orientation and margins come from Layout ▸ Page Setup.").small().color(p.muted));
            }
        });
    });
    // ---- preview
    let n = pv.pages.len();
    let nav_h = 30.0;
    let area = Rect::from_min_max(right.min, egui::pos2(right.right(), right.bottom() - nav_h));
    ui.painter().rect_filled(Rect::from_min_max(egui::pos2(left.right() + 16.0, inner.top()), egui::pos2(inner.right() + 44.0, inner.bottom())), 0.0, p.desk);
    if n == 0 {
        ui.painter().text(area.center(), Align2::CENTER_CENTER, "Nothing to print", FontId::proportional(15.0), p.muted);
        return;
    }
    pv.shown = pv.shown.min(n - 1);
    let page = &pv.pages[pv.shown];
    let k = (area.width() / page.size.x).min(area.height() / page.size.y);
    let r = Rect::from_center_size(area.center(), page.size * k);
    ui.painter().rect_filled(r.translate(vec2(0.0, 2.0)).expand(1.0), 0.0, Color32::from_black_alpha(40));
    pdf::preview(ui.painter(), page, r);
    let nav = Rect::from_min_max(egui::pos2(area.left(), area.bottom() + 4.0), right.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(nav).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        if ui.add_enabled(pv.shown > 0, egui::Button::new("◀").frame_when_inactive(false)).on_hover_text("Previous page").clicked() {
            pv.shown -= 1;
        }
        let mut shown = pv.shown + 1;
        ui.add(egui::DragValue::new(&mut shown).range(1..=n));
        pv.shown = shown - 1;
        ui.label(format!("of {n}"));
        if ui.add_enabled(pv.shown + 1 < n, egui::Button::new("▶").frame_when_inactive(false)).on_hover_text("Next page").clicked() {
            pv.shown += 1;
        }
    });
    let resp = ui.interact(area, egui::Id::new("print-preview"), Sense::hover());
    if resp.hovered() {
        let d = ui.input(|i| i.raw_scroll_delta.y);
        if d < -1.0 && pv.shown + 1 < n {
            pv.shown += 1;
        } else if d > 1.0 && pv.shown > 0 {
            pv.shown -= 1;
        }
    }
}

fn pick<T: PartialEq + Copy>(ui: &mut Ui, id: &str, width: f32, v: &mut T, items: &[(T, &str)]) {
    let cur = items.iter().find(|(x, _)| x == v).map(|(_, l)| *l).unwrap_or("");
    egui::ComboBox::from_id_salt(id).width(width).selected_text(cur).show_ui(ui, |ui| {
        for (x, l) in items {
            ui.selectable_value(v, *x, *l);
        }
    });
    ui.add_space(6.0);
}
