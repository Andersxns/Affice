//! Formula lexer and Pratt parser (Excel grammar).

use super::address::{parse_col, MAX_COLS, MAX_ROWS};
use super::value::ErrorKind;

/// One end of a reference. A cell has both parts; a whole column has no row, a whole row no column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefPart {
    pub row: Option<u32>,
    pub col: Option<u32>,
    pub row_abs: bool,
    pub col_abs: bool,
}

impl RefPart {
    pub fn text(&self) -> String {
        let mut s = String::new();
        if let Some(c) = self.col {
            if self.col_abs {
                s.push('$');
            }
            s.push_str(&super::address::col_name(c));
        }
        if let Some(r) = self.row {
            if self.row_abs {
                s.push('$');
            }
            s.push_str(&(r + 1).to_string());
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RefTok {
    pub sheet: Option<String>,
    pub a: RefPart,
    pub b: Option<RefPart>,
    pub spill: bool,
}

impl RefTok {
    /// The reference written back out (with sheet prefix when present).
    pub fn text(&self) -> String {
        let mut s = String::new();
        if let Some(sh) = &self.sheet {
            s.push_str(&super::address::quote_sheet(sh));
            s.push('!');
        }
        s.push_str(&self.a.text());
        if let Some(b) = &self.b {
            s.push(':');
            s.push_str(&b.text());
        }
        if self.spill {
            s.push('#');
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(f64),
    Str(String),
    Bool(bool),
    Err(ErrorKind),
    Ref(RefTok),
    /// A reference that was deleted ("#REF!" with or without sheet).
    Ident(String),
    Op(&'static str),
    LParen,
    RParen,
    Comma,
    Semi,
    LBrace,
    RBrace,
    Space,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub start: usize,
    pub end: usize,
}

pub fn lex(src: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = src.chars().collect();
    // byte offsets of every char for slicing spans
    let mut offs: Vec<usize> = src.char_indices().map(|(i, _)| i).collect();
    offs.push(src.len());
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let start = i;
        let push = |out: &mut Vec<Token>, tok: Tok, s: usize, e: usize| out.push(Token { tok, start: offs[s], end: offs[e] });
        if c.is_whitespace() {
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            push(&mut out, Tok::Space, start, i);
            continue;
        }
        if c == '"' {
            let mut s = String::new();
            i += 1;
            loop {
                if i >= chars.len() {
                    return Err("unterminated text".into());
                }
                if chars[i] == '"' {
                    if i + 1 < chars.len() && chars[i + 1] == '"' {
                        s.push('"');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                s.push(chars[i]);
                i += 1;
            }
            push(&mut out, Tok::Str(s), start, i);
            continue;
        }
        if c == '#' {
            // error literal
            let rest: String = chars[i..].iter().take(16).collect();
            let upper = rest.to_ascii_uppercase();
            let mut found = None;
            for e in ["#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A", "#SPILL!", "#CALC!", "#CIRC!"] {
                if upper.starts_with(e) {
                    found = Some(e);
                    break;
                }
            }
            if let Some(e) = found {
                i += e.chars().count();
                push(&mut out, Tok::Err(ErrorKind::parse(e).unwrap()), start, i);
                continue;
            }
            return Err("unexpected #".into());
        }
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            // could be a row range like 1:3
            if let Some((r, len)) = lex_ref(&chars[i..]) {
                i += len;
                push(&mut out, Tok::Ref(r), start, i);
                continue;
            }
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
                j += 1;
            }
            if j < chars.len() && (chars[j] == 'e' || chars[j] == 'E') {
                let mut k = j + 1;
                if k < chars.len() && (chars[k] == '+' || chars[k] == '-') {
                    k += 1;
                }
                if k < chars.len() && chars[k].is_ascii_digit() {
                    while k < chars.len() && chars[k].is_ascii_digit() {
                        k += 1;
                    }
                    j = k;
                }
            }
            let s: String = chars[i..j].iter().collect();
            let n: f64 = s.parse().map_err(|_| format!("bad number {s}"))?;
            i = j;
            push(&mut out, Tok::Num(n), start, i);
            continue;
        }
        if c == '\'' || c == '$' || c.is_alphabetic() || c == '_' || c == '\\' {
            if let Some((r, len)) = lex_ref(&chars[i..]) {
                i += len;
                push(&mut out, Tok::Ref(r), start, i);
                continue;
            }
            if c == '\'' {
                return Err("bad sheet reference".into());
            }
            let mut j = i;
            while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_' || chars[j] == '.' || chars[j] == '\\' || chars[j] == '?') {
                j += 1;
            }
            let s: String = chars[i..j].iter().collect();
            i = j;
            // Sheet!#REF!
            if i < chars.len() && chars[i] == '!' {
                let rest: String = chars[i + 1..].iter().take(5).collect();
                if rest.eq_ignore_ascii_case("#REF!") {
                    i += 6;
                    push(&mut out, Tok::Err(ErrorKind::Ref), start, i);
                    continue;
                }
            }
            let up = s.to_ascii_uppercase();
            let tok = if up == "TRUE" && chars.get(i) != Some(&'(') {
                Tok::Bool(true)
            } else if up == "FALSE" && chars.get(i) != Some(&'(') {
                Tok::Bool(false)
            } else {
                Tok::Ident(s)
            };
            push(&mut out, tok, start, i);
            continue;
        }
        let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
        let (tok, len) = match two.as_str() {
            "<=" => (Tok::Op("<="), 2),
            ">=" => (Tok::Op(">="), 2),
            "<>" => (Tok::Op("<>"), 2),
            _ => match c {
                '+' => (Tok::Op("+"), 1),
                '-' => (Tok::Op("-"), 1),
                '*' => (Tok::Op("*"), 1),
                '/' => (Tok::Op("/"), 1),
                '^' => (Tok::Op("^"), 1),
                '&' => (Tok::Op("&"), 1),
                '=' => (Tok::Op("="), 1),
                '<' => (Tok::Op("<"), 1),
                '>' => (Tok::Op(">"), 1),
                '%' => (Tok::Op("%"), 1),
                ':' => (Tok::Op(":"), 1),
                '@' => (Tok::Op("@"), 1),
                '(' => (Tok::LParen, 1),
                ')' => (Tok::RParen, 1),
                ',' => (Tok::Comma, 1),
                ';' => (Tok::Semi, 1),
                '{' => (Tok::LBrace, 1),
                '}' => (Tok::RBrace, 1),
                _ => return Err(format!("unexpected character '{c}'")),
            },
        };
        i += len;
        push(&mut out, tok, start, i);
    }
    Ok(out)
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '.'
}

/// Tries to read a reference at the start of `s`, returning it and its length in chars.
fn lex_ref(s: &[char]) -> Option<(RefTok, usize)> {
    let mut i = 0;
    let mut sheet = None;
    // sheet prefix
    if s.first() == Some(&'\'') {
        let mut name = String::new();
        i = 1;
        loop {
            let c = *s.get(i)?;
            if c == '\'' {
                if s.get(i + 1) == Some(&'\'') {
                    name.push('\'');
                    i += 2;
                    continue;
                }
                i += 1;
                break;
            }
            name.push(c);
            i += 1;
        }
        if s.get(i) != Some(&'!') {
            return None;
        }
        i += 1;
        sheet = Some(name);
    } else {
        let mut j = 0;
        while j < s.len() && (is_ident_char(s[j]) || s[j] == ' ' && false) {
            j += 1;
        }
        if j > 0 && s.get(j) == Some(&'!') {
            sheet = Some(s[..j].iter().collect::<String>());
            i = j + 1;
        }
    }
    let (a, la) = lex_part(&s[i..])?;
    i += la;
    let mut b = None;
    if s.get(i) == Some(&':') {
        if let Some((p, lp)) = lex_part(&s[i + 1..]) {
            // both ends must be the same kind
            let same = (a.row.is_some() == p.row.is_some()) && (a.col.is_some() == p.col.is_some());
            if same {
                b = Some(p);
                i += 1 + lp;
            }
        }
    }
    // a lone column ("A") or lone row ("1") is not a reference
    if b.is_none() && (a.row.is_none() || a.col.is_none()) {
        return None;
    }
    // must not run into an identifier or a call
    if let Some(&n) = s.get(i) {
        if is_ident_char(n) || n == '(' {
            return None;
        }
    }
    let mut spill = false;
    if s.get(i) == Some(&'#') && b.is_none() {
        spill = true;
        i += 1;
    }
    Some((RefTok { sheet, a, b, spill }, i))
}

fn lex_part(s: &[char]) -> Option<(RefPart, usize)> {
    let mut i = 0;
    let mut col_abs = false;
    if s.get(i) == Some(&'$') {
        col_abs = true;
        i += 1;
    }
    let cs = i;
    while i < s.len() && s[i].is_ascii_alphabetic() {
        i += 1;
    }
    let col_txt: String = s[cs..i].iter().collect();
    let mut row_abs = false;
    let mut j = i;
    if s.get(j) == Some(&'$') {
        row_abs = true;
        j += 1;
    }
    let rs = j;
    while j < s.len() && s[j].is_ascii_digit() {
        j += 1;
    }
    let row_txt: String = s[rs..j].iter().collect();
    let col = if col_txt.is_empty() { None } else { Some(parse_col(&col_txt)?) };
    let row = if row_txt.is_empty() {
        None
    } else {
        let r: u32 = row_txt.parse().ok()?;
        if r == 0 || r > MAX_ROWS {
            return None;
        }
        Some(r - 1)
    };
    if col.is_none() && row.is_none() {
        return None;
    }
    if col.is_none() && col_abs && row.is_none() {
        return None;
    }
    // "$" directly before digits with no column means an absolute row
    let (row_abs, col_abs) = if col.is_none() { (col_abs || row_abs, false) } else { (row_abs, col_abs) };
    let used = if row.is_none() { i } else { j };
    if col.is_some() && col.unwrap() >= MAX_COLS {
        return None;
    }
    Some((RefPart { row, col, row_abs, col_abs }, used))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Range,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Str(String),
    Bool(bool),
    Err(ErrorKind),
    /// An omitted argument (`=IF(A1,,2)`).
    Missing,
    Ref(RefTok),
    Name(String),
    Neg(Box<Expr>),
    Pct(Box<Expr>),
    /// The implicit-intersection operator `@`.
    At(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    /// Calling the result of an expression, e.g. `LAMBDA(x, x+1)(2)`.
    Invoke(Box<Expr>, Vec<Expr>),
    Array(Vec<Vec<Expr>>),
}

pub fn parse(src: &str) -> Result<Expr, String> {
    let src = src.strip_prefix('=').unwrap_or(src);
    let toks: Vec<Token> = lex(src)?.into_iter().filter(|t| t.tok != Tok::Space).collect();
    let mut p = Parser { toks, pos: 0 };
    if p.toks.is_empty() {
        return Err("empty formula".into());
    }
    let e = p.expr(0)?;
    if p.pos < p.toks.len() {
        return Err("unexpected text after the formula".into());
    }
    Ok(e)
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
}

fn binop(op: &str) -> Option<(BinOp, u8)> {
    Some(match op {
        "=" => (BinOp::Eq, 1),
        "<>" => (BinOp::Ne, 1),
        "<" => (BinOp::Lt, 1),
        "<=" => (BinOp::Le, 1),
        ">" => (BinOp::Gt, 1),
        ">=" => (BinOp::Ge, 1),
        "&" => (BinOp::Concat, 2),
        "+" => (BinOp::Add, 3),
        "-" => (BinOp::Sub, 3),
        "*" => (BinOp::Mul, 4),
        "/" => (BinOp::Div, 4),
        "^" => (BinOp::Pow, 5),
        ":" => (BinOp::Range, 8),
        _ => return None,
    })
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.tok)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).map(|t| t.tok.clone());
        self.pos += 1;
        t
    }
    fn expect(&mut self, t: Tok, what: &str) -> Result<(), String> {
        if self.peek() == Some(&t) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected {what}"))
        }
    }

    fn expr(&mut self, min_prec: u8) -> Result<Expr, String> {
        let mut lhs = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op(o)) => *o,
                _ => break,
            };
            if op == "%" {
                self.pos += 1;
                lhs = Expr::Pct(Box::new(lhs));
                continue;
            }
            let Some((bop, prec)) = binop(op) else { break };
            if prec < min_prec {
                break;
            }
            self.pos += 1;
            // ^ is left-associative in Excel, like everything else
            let rhs = self.expr(prec + 1)?;
            lhs = Expr::Bin(bop, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(Tok::Op("-")) => {
                self.pos += 1;
                // negation binds tighter than ^ in Excel: -2^2 = 4
                let e = self.unary()?;
                Ok(Expr::Neg(Box::new(e)))
            }
            Some(Tok::Op("+")) => {
                self.pos += 1;
                self.unary()
            }
            Some(Tok::Op("@")) => {
                self.pos += 1;
                let e = self.unary()?;
                Ok(Expr::At(Box::new(e)))
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> Result<Expr, String> {
        let mut e = self.primary()?;
        while self.peek() == Some(&Tok::LParen) {
            self.pos += 1;
            let args = self.args()?;
            e = Expr::Invoke(Box::new(e), args);
        }
        // the range operator binds tightest
        while self.peek() == Some(&Tok::Op(":")) {
            self.pos += 1;
            let r = self.primary()?;
            e = Expr::Bin(BinOp::Range, Box::new(e), Box::new(r));
        }
        Ok(e)
    }

    fn args(&mut self) -> Result<Vec<Expr>, String> {
        let mut args = Vec::new();
        if self.peek() == Some(&Tok::RParen) {
            self.pos += 1;
            return Ok(args);
        }
        loop {
            if matches!(self.peek(), Some(Tok::Comma) | Some(Tok::RParen)) {
                args.push(Expr::Missing);
            } else {
                args.push(self.expr(0)?);
            }
            match self.next() {
                Some(Tok::Comma) => continue,
                Some(Tok::RParen) => break,
                _ => return Err("expected , or )".into()),
            }
        }
        Ok(args)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::Str(s)) => Ok(Expr::Str(s)),
            Some(Tok::Bool(b)) => Ok(Expr::Bool(b)),
            Some(Tok::Err(e)) => Ok(Expr::Err(e)),
            Some(Tok::Ref(r)) => Ok(Expr::Ref(r)),
            Some(Tok::Ident(name)) => {
                if self.peek() == Some(&Tok::LParen) {
                    self.pos += 1;
                    let args = self.args()?;
                    Ok(Expr::Call(normalize_fn(&name), args))
                } else {
                    Ok(Expr::Name(name))
                }
            }
            Some(Tok::LParen) => {
                let e = self.expr(0)?;
                self.expect(Tok::RParen, ")")?;
                Ok(e)
            }
            Some(Tok::LBrace) => {
                let mut rows = vec![vec![]];
                loop {
                    let neg = if self.peek() == Some(&Tok::Op("-")) {
                        self.pos += 1;
                        true
                    } else {
                        false
                    };
                    let v = match self.next() {
                        Some(Tok::Num(n)) => Expr::Num(if neg { -n } else { n }),
                        Some(Tok::Str(s)) if !neg => Expr::Str(s),
                        Some(Tok::Bool(b)) if !neg => Expr::Bool(b),
                        Some(Tok::Err(e)) if !neg => Expr::Err(e),
                        _ => return Err("arrays may only hold constants".into()),
                    };
                    rows.last_mut().unwrap().push(v);
                    match self.next() {
                        Some(Tok::Comma) => {}
                        Some(Tok::Semi) => rows.push(vec![]),
                        Some(Tok::RBrace) => break,
                        _ => return Err("expected , ; or }".into()),
                    }
                }
                let w = rows[0].len();
                if rows.iter().any(|r| r.len() != w) {
                    return Err("array rows must have the same length".into());
                }
                Ok(Expr::Array(rows))
            }
            Some(t) => Err(format!("unexpected {:?}", t)),
            None => Err("the formula ends too early".into()),
        }
    }
}

pub fn normalize_fn(name: &str) -> String {
    let up = name.to_ascii_uppercase();
    let up = up.strip_prefix("_XLFN.").unwrap_or(&up).to_string();
    let up = up.strip_prefix("_XLWS.").unwrap_or(&up).to_string();
    up.strip_prefix("COM.MICROSOFT.").unwrap_or(&up).to_string()
}

/// Formats an expression back into formula text (without '=').
pub fn unparse(e: &Expr) -> String {
    fn prec(e: &Expr) -> u8 {
        match e {
            Expr::Bin(op, ..) => {
                binop(match op {
                    BinOp::Eq => "=",
                    BinOp::Ne => "<>",
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    BinOp::Ge => ">=",
                    BinOp::Concat => "&",
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Div => "/",
                    BinOp::Pow => "^",
                    BinOp::Range => ":",
                })
                .unwrap()
                .1
            }
            _ => 10,
        }
    }
    match e {
        Expr::Num(n) => super::value::format_general(*n).replace("E+", "E"),
        Expr::Str(s) => format!("\"{}\"", s.replace('"', "\"\"")),
        Expr::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Expr::Err(e) => e.as_str().into(),
        Expr::Missing => String::new(),
        Expr::Ref(r) => r.text(),
        Expr::Name(n) => n.clone(),
        Expr::Neg(x) => format!("-{}", wrap(x, prec(x) < 10)),
        Expr::Pct(x) => format!("{}%", wrap(x, prec(x) < 10)),
        Expr::At(x) => format!("@{}", unparse(x)),
        Expr::Bin(op, a, b) => {
            let p = prec(e);
            let s = match op {
                BinOp::Eq => "=",
                BinOp::Ne => "<>",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::Concat => "&",
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Pow => "^",
                BinOp::Range => ":",
            };
            format!("{}{}{}", wrap(a, prec(a) < p), s, wrap(b, prec(b) <= p))
        }
        Expr::Call(n, args) => format!("{}({})", n, args.iter().map(unparse).collect::<Vec<_>>().join(",")),
        Expr::Invoke(f, args) => format!("{}({})", wrap(f, true), args.iter().map(unparse).collect::<Vec<_>>().join(",")),
        Expr::Array(rows) => format!("{{{}}}", rows.iter().map(|r| r.iter().map(unparse).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";")),
    }
}

fn wrap(e: &Expr, yes: bool) -> String {
    if yes {
        format!("({})", unparse(e))
    } else {
        unparse(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refs() {
        let t = lex("Sheet1!A1:B2+'My Sheet'!$C$3+A:A+1:3+LOG10(5)+A1#").unwrap();
        let refs: Vec<String> = t.iter().filter_map(|t| if let Tok::Ref(r) = &t.tok { Some(r.text()) } else { None }).collect();
        assert_eq!(refs, vec!["Sheet1!A1:B2", "'My Sheet'!$C$3", "A:A", "1:3", "A1#"]);
    }
    #[test]
    fn precedence() {
        assert_eq!(unparse(&parse("=1+2*3").unwrap()), "1+2*3");
        assert_eq!(unparse(&parse("=(1+2)*3").unwrap()), "(1+2)*3");
        assert!(matches!(parse("-2^2").unwrap(), Expr::Bin(BinOp::Pow, ..)));
        assert!(matches!(parse("SUM(A1:B2,,3)").unwrap(), Expr::Call(_, ref a) if a.len() == 3 && a[1] == Expr::Missing));
        assert!(parse("{1,2;3,4}").is_ok());
        assert!(parse("LAMBDA(x,x+1)(2)").is_ok());
        assert!(parse("SUM(1,").is_err());
    }
}
