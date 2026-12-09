//! Function-name prefixes required in OOXML files for functions added after Excel 2007.

use crate::engine::parser::{lex, Tok};

const XLFN: &[&str] = &[
    "XLOOKUP",
    "XMATCH",
    "FILTER",
    "SORT",
    "SORTBY",
    "UNIQUE",
    "SEQUENCE",
    "RANDARRAY",
    "LET",
    "LAMBDA",
    "MAP",
    "REDUCE",
    "SCAN",
    "BYROW",
    "BYCOL",
    "MAKEARRAY",
    "ISOMITTED",
    "CONCAT",
    "TEXTJOIN",
    "IFS",
    "SWITCH",
    "MAXIFS",
    "MINIFS",
    "IFNA",
    "XOR",
    "DAYS",
    "ISOWEEKNUM",
    "TEXTBEFORE",
    "TEXTAFTER",
    "TEXTSPLIT",
    "VSTACK",
    "HSTACK",
    "TOCOL",
    "TOROW",
    "WRAPROWS",
    "WRAPCOLS",
    "TAKE",
    "DROP",
    "CHOOSEROWS",
    "CHOOSECOLS",
    "EXPAND",
    "VALUETOTEXT",
    "STDEV.S",
    "STDEV.P",
    "VAR.S",
    "VAR.P",
    "MODE.SNGL",
    "MODE.MULT",
    "NORM.DIST",
    "NORM.S.DIST",
    "NORM.INV",
    "NORM.S.INV",
    "PERCENTILE.INC",
    "PERCENTILE.EXC",
    "QUARTILE.INC",
    "QUARTILE.EXC",
    "RANK.EQ",
    "RANK.AVG",
    "CEILING.MATH",
    "FLOOR.MATH",
    "T.DIST",
    "T.INV",
    "T.INV.2T",
    "T.DIST.2T",
    "T.DIST.RT",
    "CHISQ.DIST",
    "CHISQ.INV",
    "F.DIST",
    "F.INV",
    "BINOM.DIST",
    "POISSON.DIST",
    "EXPON.DIST",
    "GAMMA.DIST",
    "GAMMA",
    "LOGNORM.DIST",
    "CONFIDENCE.NORM",
    "CONFIDENCE.T",
    "COVARIANCE.P",
    "COVARIANCE.S",
    "FORECAST.LINEAR",
    "AGGREGATE",
    "NUMBERVALUE",
    "UNICHAR",
    "UNICODE",
    "BITAND",
    "BITOR",
    "BITXOR",
    "ARABIC",
    "BASE",
    "DECIMAL",
    "SHEET",
    "SHEETS",
    "FORMULATEXT",
    "ISFORMULA",
    "PDURATION",
    "RRI",
    "COT",
    "CSC",
    "SEC",
    "ACOT",
    "COMBINA",
    "PERMUTATIONA",
    "PHI",
    "GAUSS",
    "ENCODEURL",
    "ERF.PRECISE",
    "ERFC.PRECISE",
    "GAMMALN.PRECISE",
    "CEILING.PRECISE",
    "FLOOR.PRECISE",
    "WEIBULL.DIST",
    "BETA.DIST",
    "BETA.INV",
    "HYPGEOM.DIST",
    "NEGBINOM.DIST",
    "LOGNORM.INV",
    "CHISQ.DIST.RT",
    "CHISQ.INV.RT",
    "F.DIST.RT",
    "F.INV.RT",
    "GAMMA.INV",
    "PERCENTRANK.INC",
    "NETWORKDAYS.INTL",
    "WORKDAY.INTL",
];

/// Adds `_xlfn.` to newer function names (for writing .xlsx).
pub fn add_prefixes(formula: &str) -> String {
    let Ok(toks) = lex(formula) else { return formula.to_string() };
    let mut out = String::new();
    let mut last = 0;
    for (i, t) in toks.iter().enumerate() {
        if let Tok::Ident(name) = &t.tok {
            let up = name.to_ascii_uppercase();
            let is_call = toks.get(i + 1).is_some_and(|n| n.tok == Tok::LParen);
            if is_call && XLFN.contains(&up.as_str()) {
                out.push_str(&formula[last..t.start]);
                out.push_str("_xlfn.");
                out.push_str(&up);
                last = t.end;
            }
        }
    }
    out.push_str(&formula[last..]);
    out
}

/// Removes `_xlfn.`/`_xlws.` prefixes (for reading).
pub fn strip_prefixes(formula: &str) -> String {
    formula.replace("_xlfn._xlws.", "").replace("_xlfn.", "").replace("_xlws.", "").replace("_xlpm.", "")
}
