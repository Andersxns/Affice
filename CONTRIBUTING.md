# Contributing to Affice

Thanks for helping make Affice better! This guide explains how to build the app, how the code is organised and what we look for in a pull request.

## Getting started

You need [Rust](https://rustup.rs/) 1.88 or newer. On Linux, install the xkbcommon development files too (`libxkbcommon-dev` on Debian and Ubuntu, `libxkbcommon-devel` on Fedora).

```bash
cargo run
```

Before opening a pull request, run:

```bash
cargo fmt --all
```

```bash
cargo test --workspace
```

The [Build workflow](.github/workflows/build.yml) checks formatting, runs the tests and builds a release on every push and pull request.

## How the code is organised

Affice is a Cargo workspace. The four library crates know nothing about the interface, so file formats and the formula engine can be tested on their own.

| Crate | What lives there |
| --- | --- |
| `crates/affice-core` | Colours, XML and zip helpers and the native file container shared by the other crates. |
| `crates/affice-docs` | The document model (`model.rs`) and the readers and writers in `io/`: DOCX, ODT, RTF, HTML, Markdown and plain text. |
| `crates/affice-sheets` | The workbook model, the formula parser and evaluator (`engine/`), the functions grouped by category (`functions/`), number formats (`numfmt.rs`), sheet operations (`ops.rs`) and XLSX, ODS and CSV (`io/`). |
| `crates/affice-slides` | The presentation model and PPTX and ODP (`io/`). |
| `crates/affice` | The desktop app, built with [egui](https://github.com/emilk/egui): the window, title band, tabs and status bar (`app.rs`), the Home screen and File view (`backstage.rs`), the ribbon controls and icons (`ribbon.rs`, `icons.rs`), the theme and shared controls (`theme.rs`, `widgets.rs`), each editor's ribbon tabs (`doc/ribbon.rs`, `sheet/ribbon.rs`, `slides/ribbon.rs`), charts, templates and one folder per editor (`doc/`, `sheet/`, `slides/`). |

Other folders:

| Folder | What lives there |
| --- | --- |
| `assets/fonts/` | The fonts built into the app. |
| `build/` | The app icon in several sizes (`icon.ico` is embedded in the Windows program by `crates/affice/build.rs`), file-type icons and the logo source. |
| `packaging/linux/` | The desktop entry and install script that go in the Linux `.tar.gz`. |
| `docs/` | Screenshots and release notes. |

## Guidelines

- **Match the surrounding code.** Run `cargo fmt --all` (the settings are in `rustfmt.toml`) and keep the build free of warnings.
- **Keep the interface plain.** Use short, plain words in labels and messages, use the colours and spacing from `theme.rs`, and give every button that has no text a tooltip.
- **Stay fast.** Avoid work on every frame that grows with the size of the document; cache layouts and only draw what is visible.
- **File formats are the heart of Affice.** When you change a reader or writer, round-trip real files: open them, save them, and check the result in Microsoft Office or LibreOffice (`soffice --headless --convert-to pdf file.pptx` makes a quick visual check easy). The `convert_doc` and `convert_slides` examples (`cargo run -p affice-docs --example convert_doc -- in.docx out.odt`) convert files without the interface. Never drop content silently; if a format can't keep something, say so to the user.
- **No network calls.** Affice works offline and must never send documents or usage data anywhere.
- **Tests.** Add tests for library code (formulas, number formats, readers and writers). For interface changes, describe how you tested in the pull request.

## Adding things

- **A spreadsheet function:** register it in the `register` function of the matching file in `crates/affice-sheets/src/functions/` with `r.scalar(...)` or `r.raw(...)`, and add cases to `crates/affice-sheets/tests/formulas.rs`.
- **A template:** add it to `TEMPLATES` in `crates/affice/src/templates.rs` and build it in `document`, `workbook` or `presentation` there.
- **A font:** put the file in `assets/fonts/` and add it to the font list in `crates/affice/src/theme.rs`.

## Releases

1. Change `version` in the workspace `Cargo.toml` and run `cargo build` so `Cargo.lock` follows.
2. Optionally write the release notes in `docs/releases/v<version>.md`; a `<!-- signing -->` line there is replaced with a sentence saying whether the Windows program is signed.
3. Push a tag `v<version>`. The Build workflow checks the tag matches the version, builds the packages, signs the Windows program if SignPath is set up, and publishes the release.

## Setting up code signing (once)

Windows releases are signed through [SignPath Foundation](https://signpath.org), which signs open-source projects for free. Its conditions are on [signpath.org/terms](https://signpath.org/terms); the [code signing policy](README.md#code-signing-policy) in the README is the one it asks projects to publish.

1. Make the repository public, then apply at [signpath.org/apply](https://signpath.org/apply).
2. Turn on multi-factor authentication on GitHub and SignPath for everyone on the team.
3. Once the project is accepted, in SignPath:
   - add the predefined **GitHub.com** trusted build system to the organization and link it to the project;
   - install the SignPath GitHub App on this repository;
   - make [`.signpath/artifact-configuration.xml`](.signpath/artifact-configuration.xml) the project's default artifact configuration;
   - create a CI user that can submit signing requests to the release signing policy, and copy its API token.
4. In this repository's **Settings → Secrets and variables → Actions**, add:
   - the secret `SIGNPATH_API_TOKEN`: the CI user's API token;
   - the variable `SIGNPATH_ORGANIZATION_ID`: the SignPath organization ID;
   - if yours differ from the defaults, the variables `SIGNPATH_PROJECT_SLUG` (`affice`) and `SIGNPATH_SIGNING_POLICY_SLUG` (`release-signing`).

Until `SIGNPATH_ORGANIZATION_ID` is set, releases are published with an unsigned Windows program, and their notes say so. To try the whole process first, set `SIGNPATH_SIGNING_POLICY_SLUG` to your test signing policy and push a test tag.

## Reporting bugs

Please include your operating system, the Affice version (**Help → About Affice**), what you did, what you expected and what happened. If a file doesn't open or save correctly, attach a small sample file if you can share it.
