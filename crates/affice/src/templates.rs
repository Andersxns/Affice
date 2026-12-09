//! Starting points offered on the start screen.

use affice_docs::model::{self as d, Block, Document, ListInfo, ListKind, ParaStyle, Paragraph, Table, TableCell};
use affice_sheets::{CellAddr, Range, Workbook};
use affice_slides::model::{self as s, Layout, Presentation};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Document,
    Spreadsheet,
    Presentation,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Document => "Document",
            Kind::Spreadsheet => "Spreadsheet",
            Kind::Presentation => "Presentation",
        }
    }

    pub fn from_ext(ext: &str) -> Option<Kind> {
        let e = ext.to_ascii_lowercase();
        Some(match e.as_str() {
            "afdoc" | "docx" | "docm" | "dotx" | "odt" | "ott" | "fodt" | "rtf" | "html" | "htm" | "xhtml" | "md" | "markdown" | "txt" | "text" | "log" => {
                Kind::Document
            }
            "afsheet" | "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" | "fods" | "csv" | "tsv" => Kind::Spreadsheet,
            "afslides" | "pptx" | "pptm" | "potx" | "ppsx" | "odp" | "otp" | "fodp" => Kind::Presentation,
            _ => return None,
        })
    }
}

pub struct Template {
    pub kind: Kind,
    pub name: &'static str,
    pub description: &'static str,
}

pub const TEMPLATES: &[Template] = &[
    Template { kind: Kind::Document, name: "Letter", description: "Sender, date, address block and signature" },
    Template { kind: Kind::Document, name: "Report", description: "Title page, headings and a summary table" },
    Template { kind: Kind::Document, name: "Meeting notes", description: "Attendees, agenda, decisions and actions" },
    Template { kind: Kind::Document, name: "Résumé", description: "Experience, education and skills" },
    Template { kind: Kind::Spreadsheet, name: "Monthly budget", description: "Income, expenses and totals by category" },
    Template { kind: Kind::Spreadsheet, name: "Invoice", description: "Line items with quantity, price and tax" },
    Template { kind: Kind::Spreadsheet, name: "Project schedule", description: "Tasks, owners, dates and status" },
    Template { kind: Kind::Presentation, name: "Project update", description: "Status, milestones, risks and next steps" },
    Template { kind: Kind::Presentation, name: "Lecture", description: "Title, outline and content slides" },
];

fn p(style: ParaStyle, text: &str) -> Block {
    Block::Para(Paragraph::styled(style, text))
}
fn n(text: &str) -> Block {
    Block::Para(Paragraph::new(text))
}
fn li(text: &str, kind: ListKind) -> Block {
    let mut q = Paragraph::new(text);
    q.list = Some(ListInfo { kind, level: 0 });
    Block::Para(q)
}

pub fn blank_document() -> Document {
    Document::from_paragraphs(vec![Paragraph::default()])
}

pub fn document(name: &str) -> Document {
    let today = crate::settings::today();
    let blocks = match name {
        "Letter" => vec![
            n("Your Name"),
            n("Street Address"),
            n("City, Postcode"),
            n(""),
            n(&today),
            n(""),
            n("Recipient Name"),
            n("Company"),
            n("Street Address"),
            n("City, Postcode"),
            n(""),
            n("Dear Recipient,"),
            n("Write the purpose of the letter in the first paragraph. Keep it short and specific."),
            n("Use the following paragraphs for detail and close with what you would like to happen next."),
            n(""),
            n("Sincerely,"),
            n(""),
            n("Your Name"),
        ],
        "Report" => {
            let mut t = Table::new(4, 3);
            for (r, row) in
                [["Area", "Status", "Owner"], ["Scope", "On track", "—"], ["Budget", "Under review", "—"], ["Schedule", "At risk", "—"]].iter().enumerate()
            {
                for (c, v) in row.iter().enumerate() {
                    t.rows[r][c] = TableCell::default().text(v);
                }
            }
            t.header = true;
            t.borders = true;
            vec![
                p(ParaStyle::Title, "Report Title"),
                p(ParaStyle::Subtitle, &format!("Prepared {today}")),
                p(ParaStyle::H1, "Summary"),
                n("State the main finding in two or three sentences."),
                p(ParaStyle::H1, "Background"),
                n("Describe the context and the question this report answers."),
                p(ParaStyle::H1, "Findings"),
                p(ParaStyle::H2, "First finding"),
                n("Support each finding with evidence."),
                Block::Table(t),
                p(ParaStyle::H1, "Recommendations"),
                li("First recommendation", ListKind::Number),
                li("Second recommendation", ListKind::Number),
            ]
        }
        "Meeting notes" => vec![
            p(ParaStyle::Title, "Meeting Notes"),
            p(ParaStyle::Subtitle, &today),
            p(ParaStyle::H2, "Attendees"),
            li("Name", ListKind::Bullet),
            p(ParaStyle::H2, "Agenda"),
            li("Topic", ListKind::Number),
            p(ParaStyle::H2, "Decisions"),
            li("Decision", ListKind::Bullet),
            p(ParaStyle::H2, "Action items"),
            {
                let mut q = Paragraph::new("Action — owner — due date");
                q.checked = Some(false);
                Block::Para(q)
            },
        ],
        "Résumé" => vec![
            p(ParaStyle::Title, "Your Name"),
            n("email@example.com · phone · city"),
            p(ParaStyle::H1, "Experience"),
            p(ParaStyle::H3, "Role, Company — 2022 to present"),
            li("What you achieved, with a number where possible", ListKind::Bullet),
            li("Another achievement", ListKind::Bullet),
            p(ParaStyle::H3, "Role, Company — 2019 to 2022"),
            li("What you achieved", ListKind::Bullet),
            p(ParaStyle::H1, "Education"),
            n("Degree, Institution — year"),
            p(ParaStyle::H1, "Skills"),
            n("Skill · Skill · Skill"),
        ],
        _ => return blank_document(),
    };
    let mut doc = Document { blocks, ..Default::default() };
    doc.settings.title = name.to_string();
    if name == "Résumé" {
        doc.settings.style_set = d::StyleSet::Modern;
    }
    doc.ensure_editable();
    doc
}

pub fn blank_workbook() -> Workbook {
    Workbook::new()
}

fn put(wb: &mut Workbook, a1: &str, v: &str) {
    if let Some(a) = CellAddr::parse(a1) {
        wb.set_input(0, a, v);
    }
}

fn bold_row(wb: &mut Workbook, r: &str) {
    if let Some(r) = Range::parse(r) {
        affice_sheets::ops::apply_style(wb, 0, r, |s| {
            s.bold = true;
            s.fill = Some(affice_core::Color::rgb(0xee, 0xee, 0xec));
        });
    }
}

fn fmt(wb: &mut Workbook, r: &str, code: &str) {
    if let Some(r) = Range::parse(r) {
        let code = code.to_string();
        affice_sheets::ops::apply_style(wb, 0, r, move |s| s.num_fmt = Some(code.clone()));
    }
}

pub fn workbook(name: &str) -> Workbook {
    let mut wb = Workbook::new();
    match name {
        "Monthly budget" => {
            wb.sheets[0].name = "Budget".into();
            for (i, (cat, plan, actual)) in [
                ("Rent", "1200", "1200"),
                ("Groceries", "400", "436.20"),
                ("Transport", "120", "98.50"),
                ("Utilities", "160", "171.35"),
                ("Insurance", "90", "90"),
                ("Leisure", "150", "182.40"),
                ("Savings", "300", "300"),
            ]
            .iter()
            .enumerate()
            {
                let r = i + 2;
                put(&mut wb, &format!("A{r}"), cat);
                put(&mut wb, &format!("B{r}"), plan);
                put(&mut wb, &format!("C{r}"), actual);
                put(&mut wb, &format!("D{r}"), &format!("=B{r}-C{r}"));
            }
            for (c, h) in [("A1", "Category"), ("B1", "Planned"), ("C1", "Actual"), ("D1", "Difference")] {
                put(&mut wb, c, h);
            }
            put(&mut wb, "A10", "Total");
            put(&mut wb, "B10", "=SUM(B2:B8)");
            put(&mut wb, "C10", "=SUM(C2:C8)");
            put(&mut wb, "D10", "=SUM(D2:D8)");
            put(&mut wb, "F1", "Income");
            put(&mut wb, "G1", "3200");
            put(&mut wb, "F2", "Left over");
            put(&mut wb, "G2", "=G1-C10");
            bold_row(&mut wb, "A1:D1");
            bold_row(&mut wb, "A10:D10");
            fmt(&mut wb, "B2:D10", "#,##0.00");
            fmt(&mut wb, "G1:G2", "#,##0.00");
            wb.sheets[0].col_widths.insert(0, 110.0);
            wb.sheets[0].col_widths.insert(5, 90.0);
        }
        "Invoice" => {
            wb.sheets[0].name = "Invoice".into();
            put(&mut wb, "A1", "INVOICE");
            put(&mut wb, "A3", "Invoice no.");
            put(&mut wb, "B3", "0001");
            put(&mut wb, "A4", "Date");
            put(&mut wb, "B4", &crate::settings::today());
            put(&mut wb, "A5", "Bill to");
            put(&mut wb, "B5", "Customer name");
            for (c, h) in [("A7", "Description"), ("B7", "Quantity"), ("C7", "Unit price"), ("D7", "Amount")] {
                put(&mut wb, c, h);
            }
            for (i, (d, q, pr)) in [("Consulting (hours)", "12", "85"), ("Travel", "1", "140"), ("Materials", "3", "22.50")].iter().enumerate() {
                let r = i + 8;
                put(&mut wb, &format!("A{r}"), d);
                put(&mut wb, &format!("B{r}"), q);
                put(&mut wb, &format!("C{r}"), pr);
                put(&mut wb, &format!("D{r}"), &format!("=B{r}*C{r}"));
            }
            put(&mut wb, "C13", "Subtotal");
            put(&mut wb, "D13", "=SUM(D8:D11)");
            put(&mut wb, "C14", "Tax 20%");
            put(&mut wb, "D14", "=D13*0.2");
            put(&mut wb, "C15", "Total");
            put(&mut wb, "D15", "=D13+D14");
            bold_row(&mut wb, "A7:D7");
            if let Some(r) = Range::parse("A1") {
                affice_sheets::ops::apply_style(&mut wb, 0, r, |s| {
                    s.bold = true;
                    s.size = Some(16.0);
                });
            }
            if let Some(r) = Range::parse("C15:D15") {
                affice_sheets::ops::apply_style(&mut wb, 0, r, |s| s.bold = true);
            }
            fmt(&mut wb, "C8:D15", "#,##0.00");
            wb.sheets[0].col_widths.insert(0, 150.0);
        }
        "Project schedule" => {
            wb.sheets[0].name = "Schedule".into();
            for (c, h) in [("A1", "Task"), ("B1", "Owner"), ("C1", "Start"), ("D1", "End"), ("E1", "Days"), ("F1", "Status")] {
                put(&mut wb, c, h);
            }
            for (i, (t, o, s, e, st)) in [
                ("Plan", "Ana", "2026-01-05", "2026-01-16", "Done"),
                ("Design", "Ben", "2026-01-19", "2026-02-06", "In progress"),
                ("Build", "Chris", "2026-02-09", "2026-03-20", "Not started"),
                ("Test", "Dana", "2026-03-23", "2026-04-03", "Not started"),
                ("Launch", "Ana", "2026-04-06", "2026-04-07", "Not started"),
            ]
            .iter()
            .enumerate()
            {
                let r = i + 2;
                put(&mut wb, &format!("A{r}"), t);
                put(&mut wb, &format!("B{r}"), o);
                put(&mut wb, &format!("C{r}"), s);
                put(&mut wb, &format!("D{r}"), e);
                put(&mut wb, &format!("E{r}"), &format!("=NETWORKDAYS(C{r},D{r})"));
                put(&mut wb, &format!("F{r}"), st);
            }
            bold_row(&mut wb, "A1:F1");
            wb.sheets[0].col_widths.insert(0, 110.0);
            wb.sheets[0].col_widths.insert(5, 100.0);
            wb.sheets[0].freeze = (1, 0);
        }
        _ => {}
    }
    affice_sheets::recalc(&mut wb);
    wb
}

pub fn blank_presentation() -> Presentation {
    Presentation::default()
}

fn set_text(el: &mut s::Element, lines: &[&str]) {
    if let Some(tb) = el.text_mut() {
        let proto = tb.paras.first().cloned().unwrap_or_default();
        tb.paras = lines
            .iter()
            .map(|l| {
                let mut q = proto.clone();
                q.runs = vec![s::TextRun::plain(l)];
                q
            })
            .collect();
    }
}

pub fn presentation(name: &str) -> Presentation {
    let mut pr = Presentation::default();
    let slides: Vec<(Layout, Vec<Vec<&str>>)> = match name {
        "Project update" => vec![
            (Layout::Title, vec![vec!["Project Update"], vec!["Status as of this week"]]),
            (Layout::TitleAndContent, vec![vec!["Summary"], vec!["Overall status: on track", "Budget: within plan", "Next milestone: beta release"]]),
            (Layout::TitleAndContent, vec![vec!["Milestones"], vec!["Planning — complete", "Design — complete", "Build — in progress", "Launch — scheduled"]]),
            (
                Layout::TwoContent,
                vec![
                    vec!["Risks and mitigations"],
                    vec!["Supplier delay", "Staff availability"],
                    vec!["Second supplier on standby", "Cross-training underway"],
                ],
            ),
            (Layout::TitleAndContent, vec![vec!["Next steps"], vec!["Finish build", "Start testing", "Confirm launch date"]]),
        ],
        "Lecture" => vec![
            (Layout::Title, vec![vec!["Lecture Title"], vec!["Course · Week 1"]]),
            (Layout::TitleAndContent, vec![vec!["Outline"], vec!["Motivation", "Key ideas", "Worked example", "Summary"]]),
            (Layout::SectionHeader, vec![vec!["Key ideas"], vec!["What you should remember"]]),
            (Layout::TitleAndContent, vec![vec!["Worked example"], vec!["Set up the problem", "Apply the method", "Check the result"]]),
            (Layout::TitleAndContent, vec![vec!["Summary"], vec!["Three things to take away", "Reading for next week"]]),
        ],
        _ => return blank_presentation(),
    };
    if name == "Lecture" {
        if let Some(t) = s::Theme::builtin().into_iter().find(|t| t.name == "Paper") {
            pr.theme = t;
            pr.background = s::Fill::Solid(s::Paint::theme(s::ThemeSlot::Background));
        }
    }
    pr.slides.clear();
    for (layout, texts) in slides {
        let mut sl = pr.new_slide(layout);
        for (el, t) in sl.elements.iter_mut().zip(texts.iter()) {
            set_text(el, t);
        }
        pr.slides.push(sl);
    }
    pr.title = name.to_string();
    pr
}
