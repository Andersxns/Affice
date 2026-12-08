//! The Affice spreadsheet engine: workbook model, formula language, about 330 worksheet
//! functions, number formats and file formats (xlsx, ods, csv).

pub mod dates;
pub mod engine;
pub mod functions;
pub mod io;
pub mod model;
pub mod numfmt;
pub mod ops;

pub use engine::address::{col_name, CellAddr, Range};
pub use engine::calc::recalc;
pub use engine::value::{CellValue, ErrorKind, Value};
pub use model::{Cell, Sheet, Style, Workbook};
