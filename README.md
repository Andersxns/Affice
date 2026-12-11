# Affice

Affice is a free, open-source office suite for Windows and Linux. It has a word processor (**Documents**), a spreadsheet (**Sheets**) and a presentation editor (**Slides**). It opens and saves Microsoft Office and OpenDocument files, works offline, and never phones home.

Version 2 is a rewrite in Rust. It is a single native program of about 25 MB and uses no web browser engine.

<img src="docs/screenshots/start.png" alt="Affice start screen" width="820">

- [Download](#download)
- [Documents](#documents) · [Sheets](#sheets) · [Slides](#slides)
- [Built in Rust](#built-in-rust)
- [File formats](#file-formats) · [Compatibility](#compatibility)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Build from source](#build-from-source)
- [Code signing policy](#code-signing-policy)
- [License](#license)

## Download

Each release is on the [Releases page](https://github.com/andersxns/affice/releases/latest), with a `SHA256SUMS.txt` to check your download. Every change to the default branch is also built by the [Build workflow](https://github.com/andersxns/affice/actions/workflows/build.yml): open the newest green run and download **affice-Windows** or **affice-Linux** under **Artifacts** (you need to be signed in to GitHub).

| File | Use it for |
| --- | --- |
| `Affice-Portable-<version>-x64.exe` | Windows 10 and 11. A single program: put it anywhere and run it. |
| `Affice-<version>-x64.tar.gz` | Linux (x86-64). Unpack it and run `./affice`, or run `./install.sh` to add it to your applications menu. |

On Linux, Affice needs `libxkbcommon-x11` (installed on almost every desktop) and an OpenGL driver. File dialogs use the desktop's file chooser portal (`xdg-desktop-portal`).

Windows SmartScreen warns about programs that aren't code-signed, such as the builds from the Actions tab: choose **More info → Run anyway**. Each release's notes say whether it is signed (see the [code signing policy](#code-signing-policy)).

## What's inside

Affice opens on a Home screen: new blank files, templates (a letter, report, meeting notes, résumé, budget, invoice, project schedule, project update and lecture), and your recent files. Everything you open gets a tab in the coloured title band, which also holds Save, Undo and Redo. Each editor has a ribbon: tabs such as Home, Insert, Design, Layout and View, each split into labelled groups of buttons, plus tabs that appear when you need them (Table Layout in Documents, Shape Format in Slides). **File** opens a full-window view for file information, saving, exporting, recent files and options. The status bar at the bottom has a zoom slider.

### Documents

<img src="docs/screenshots/documents.png" alt="Affice Documents" width="820">

- Pages laid out as they print: paper size, orientation, margins, page breaks, headers and footers with page numbers
- Paragraph styles (Normal, Title, Subtitle, Headings 1–6, Quote, Code) and document-wide style settings
- Character formatting: font, size, bold, italic, underline, strikethrough, superscript, subscript, colour and highlight
- Alignment, indentation, line spacing and space before and after
- Bulleted, numbered and checklist lists with nesting
- Tables (insert and delete rows and columns, header row), pictures with resizing, links, symbols, horizontal lines and the date
- Find and replace, word count, change case, and an outline of your headings in the side panel
- Spell checking as you type (red underlines, suggestions on right-click) and a Spelling pane (<kbd>F7</kbd>), with your own dictionary
- A table of contents built from your headings (**References → Table of Contents**), updated with one click

### Sheets

<img src="docs/screenshots/sheets.png" alt="Affice Sheets" width="820">

- A formula engine with 384 Excel-compatible functions, including dynamic arrays (`FILTER`, `SORT`, `UNIQUE`, `SEQUENCE`), `XLOOKUP`, `LET` and `LAMBDA`, and text, date, financial, statistical and engineering functions
- Function name completion while you type a formula, and a function list in **Insert → Function**
- Number formats (general, number, currency, accounting, percentage, dates and times, fractions, scientific, custom codes)
- Fonts, colours, fill, borders, alignment, wrapping and merged cells
- Insert, delete, hide and resize rows and columns; freeze panes; several sheets per workbook
- Sort, conditional formatting (value rules, data bars and colour scales), cell notes and Go To
- Filters on a header row (**Data → Filter**, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd>) with sorting and value lists, **Format as Table** and **Cell Styles**
- **Text to Columns**, and **Show Formulas** (<kbd>Ctrl</kbd>+<kbd>`</kbd>)
- Charts (column, bar, line, area, pie, scatter) built from the selection
- Sum, average, minimum, maximum and count of the selection in the status bar

### Slides

<img src="docs/screenshots/slides.png" alt="Affice Slides" width="820">

- Slide layouts, a slide list you can reorder by dragging, speaker notes, and a Slide Sorter view (**View → Slide Sorter**)
- Text boxes with bullets, numbering and nesting; shapes, lines and arrows; pictures; tables and charts
- Moving with snapping guides, resizing, rotating, flipping, grouping, aligning and ordering
- Fill (solid or gradient), outline, dash style and opacity for shapes; slide backgrounds; footers and slide numbers
- Slide shows (<kbd>F5</kbd> from the start, <kbd>Shift</kbd>+<kbd>F5</kbd> from the current slide) with transitions (fade, push, wipe, cover, zoom), entrance animations, automatic advance and a black screen (<kbd>B</kbd>)
- Presenter View (<kbd>Alt</kbd>+<kbd>F5</kbd>, or **Slide Show → Presenter View**): the current and next slide, your notes and a timer

### Everywhere

- Light and dark themes and an interface scale under **Tools → Settings**
- Undo and redo everywhere, optional autosave, and a list of recent files
- **File → Print** (<kbd>Ctrl</kbd>+<kbd>P</kbd>) with a page preview, and PDF export with selectable text, for all three apps
- Format Painter in all three apps (click to copy formatting once, double-click to keep it on)
- Built-in fonts with the same metrics as Office's: Carlito for Calibri and Caladea for Cambria, so documents keep their line and page breaks

## Built in Rust

Affice 2 replaces the Electron app of Affice 1 with native Rust code from top to bottom:

- **One small program.** No bundled web browser: the whole suite is a single executable of about 25 MB that starts in a moment and uses a fraction of the memory.
- **Drawn with the GPU.** The interface uses [egui](https://github.com/emilk/egui) with OpenGL, so scrolling a large sheet or zooming a slide stays smooth.
- **Its own engines.** The formula engine, number formats, page layout, PDF writer and every file format reader and writer are written in Rust in this repository, with no LibreOffice or other office suite needed.
- **Memory safe.** Rust rules out whole classes of bugs, such as buffer overflows, when reading damaged or hostile files, and there is no macro engine to exploit.
- **Offline by design.** Spell checking uses a bundled dictionary ([spellbook](https://github.com/helix-editor/spellbook), Hunspell-compatible) and fonts are built in, so nothing is downloaded while you work.
- **Tested.** `cargo test --workspace` checks the formula engine, the file formats (by saving and reopening), filters, spelling and more.

## File formats

| | Opens | Saves and exports |
| --- | --- | --- |
| **Documents** | `.docx` `.docm` `.dotx` `.odt` `.ott` `.fodt` `.rtf` `.html` `.md` `.txt` `.afdoc` | `.docx` `.odt` `.rtf` `.html` `.md` `.txt` `.pdf` `.afdoc` |
| **Sheets** | `.xlsx` `.xlsm` `.ods` `.ots` `.fods` `.csv` `.tsv` `.afsheet`, and the values of `.xls` and `.xlsb` | `.xlsx` `.ods` `.csv` `.tsv` `.html` `.md` `.json` `.pdf` `.afsheet` |
| **Slides** | `.pptx` `.pptm` `.potx` `.ppsx` `.odp` `.otp` `.fodp` `.afslides` | `.pptx` `.odp` `.pdf` `.afslides`, and an outline as `.txt` |

The `.afdoc`, `.afsheet` and `.afslides` formats are Affice's own files: compressed JSON that keeps every Affice feature exactly. Their layout is the Rust model types in `crates/affice-*/src/model.rs`. Files saved by Affice 1 in these formats don't open in Affice 2; save them as `.docx`, `.xlsx` or `.pptx` in Affice 1 first.

## Compatibility

**Systems.** Windows 10 and 11 (x64) and Linux (x86-64, X11 or Wayland). Printing uses the system's printers (CUPS on Linux); without one, **File → Print** saves or opens a PDF instead.

**Microsoft Office.** Word, Excel and PowerPoint files open and save directly, and keep their text, formatting, tables, pictures, formulas, charts and slide layouts when saved again. The built-in fonts Carlito and Caladea have the same metrics as Calibri and Cambria, so line and page breaks stay where Office put them. Sheets understands 384 Excel functions, including dynamic arrays, `XLOOKUP`, `LET` and `LAMBDA`.

**LibreOffice and OpenDocument.** `.odt`, `.ods` and `.odp` open and save natively, including the flat XML (`.fodt`, `.fods`, `.fodp`) and template variants.

**What doesn't carry over yet:**

- Macros (`.docm`, `.xlsm` and `.pptm` files open, but their macros don't run and aren't kept)
- Track changes, comments and footnotes in documents; pivot tables and data validation in spreadsheets; SmartArt, video and audio in presentations
- Animations in `.pptx` files aren't kept when saving; charts in `.odp` files are saved as text
- Filters and tables of contents are saved as their formatting, not as live Excel filters or Word fields
- `.xls` and `.xlsb` open with their values only
- Files saved by Affice 1 (`.afdoc`, `.afsheet`, `.afslides`); save them as `.docx`, `.xlsx` or `.pptx` in Affice 1 first

## Keyboard shortcuts

| | |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>N</kbd> / <kbd>O</kbd> / <kbd>S</kbd> | New document, open, save (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> save as) |
| <kbd>Ctrl</kbd>+<kbd>W</kbd>, <kbd>Ctrl</kbd>+<kbd>Q</kbd> | Close the tab, quit |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Y</kbd> | Undo, redo |
| <kbd>Ctrl</kbd>+<kbd>X</kbd> / <kbd>C</kbd> / <kbd>V</kbd>, <kbd>Ctrl</kbd>+<kbd>A</kbd> | Cut, copy, paste, select all |
| <kbd>Ctrl</kbd>+<kbd>B</kbd> / <kbd>I</kbd> / <kbd>U</kbd> | Bold, italic, underline |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Find (and replace in Documents) |
| <kbd>Ctrl</kbd>+<kbd>K</kbd> | Insert a link (Documents) |
| <kbd>Ctrl</kbd>+<kbd>G</kbd> | Go to a cell (Sheets); group (Slides), <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>G</kbd> to ungroup |
| <kbd>Ctrl</kbd>+<kbd>D</kbd> | Duplicate (Slides) |
| <kbd>Ctrl</kbd>+<kbd>[</kbd> / <kbd>]</kbd> | Smaller and larger text (Slides) |
| <kbd>F2</kbd>, <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | Edit the cell, fill the selection (Sheets) |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> | Print and PDF export |
| <kbd>F7</kbd> | Spelling (Documents) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd>, <kbd>Ctrl</kbd>+<kbd>`</kbd> | Filter, show formulas (Sheets) |
| <kbd>F5</kbd>, <kbd>Shift</kbd>+<kbd>F5</kbd>, <kbd>Alt</kbd>+<kbd>F5</kbd> | Slide show from the start, from the current slide, or in Presenter View |
| <kbd>F11</kbd> | Full screen |
| <kbd>Ctrl</kbd>+<kbd>F1</kbd> | Show or hide the ribbon (double-clicking a ribbon tab does the same) |
| <kbd>Esc</kbd> | Leave the File view |

## Build from source

You need [Rust](https://rustup.rs/) 1.88 or newer. On Linux you also need the development files for xkbcommon (`sudo apt install libxkbcommon-dev` on Debian and Ubuntu, `sudo dnf install libxkbcommon-devel` on Fedora).

```bash
git clone https://github.com/andersxns/affice.git
```

```bash
cd affice
```

```bash
cargo run --release
```

`cargo test --workspace` runs the tests, and `cargo build --release` puts the program in `target/release/`. Pushing a tag such as `v2.0.1` makes the [Build workflow](.github/workflows/build.yml) build the Windows and Linux packages and publish them as a GitHub release, with the notes from `docs/releases/v2.0.1.md` when there are any.

The code is a Cargo workspace:

| Crate | What it holds |
| --- | --- |
| `crates/affice-core` | Shared pieces: colours, XML and zip helpers, the native file container |
| `crates/affice-docs` | The document model and the DOCX, ODT, RTF, HTML, Markdown and text readers and writers |
| `crates/affice-sheets` | The workbook model, formula parser and engine, functions, number formats, and XLSX, ODS and CSV |
| `crates/affice-slides` | The presentation model and PPTX and ODP |
| `crates/affice` | The desktop app, built with [egui](https://github.com/emilk/egui) |

## Contributing

Bug reports, ideas and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

Signing starts once SignPath Foundation has accepted the project. Releases published before that aren't signed, and their notes say so.

- **What is signed:** the Windows program of each release, built by the [Build workflow](.github/workflows/build.yml) on GitHub-hosted runners from this repository's source code. Builds from other branches and pull requests aren't signed.
- **Committers and reviewers:** [Andersxns](https://github.com/Andersxns). Changes from other contributors are reviewed by a committer before they are merged.
- **Approvers:** [Andersxns](https://github.com/Andersxns). Every release is approved in SignPath before it is signed.

**Privacy:** Affice will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. It has no telemetry, ads or automatic update checks.

## License

Affice is released under the [MIT License](LICENSE).

It is built on open-source crates under their own licenses (MIT or Apache-2.0 for nearly all of them), including egui and eframe, rfd, image, zip, quick-xml and calamine. It bundles these fonts:

- Carlito, Caladea, Inter and Liberation Mono under the SIL Open Font License 1.1
- DejaVu Sans under the Bitstream Vera Fonts license

Microsoft Office, Word, Excel and PowerPoint are trademarks of Microsoft Corporation. Affice is not affiliated with Microsoft.
