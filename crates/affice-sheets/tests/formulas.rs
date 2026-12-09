use affice_sheets::{recalc, CellAddr, CellValue, Workbook};

fn wb_with(cells: &[(&str, &str)]) -> Workbook {
    let mut wb = Workbook::new();
    for (a, v) in cells {
        wb.set_input(0, CellAddr::parse(a).unwrap(), v);
    }
    recalc(&mut wb);
    wb
}

fn eval(cells: &[(&str, &str)], formula: &str) -> CellValue {
    let mut all: Vec<(&str, &str)> = cells.to_vec();
    let f = format!("={formula}");
    all.push(("Z100", &f));
    let wb = wb_with(&all);
    wb.sheets[0].value(CellAddr::parse("Z100").unwrap())
}

fn num(cells: &[(&str, &str)], f: &str) -> f64 {
    match eval(cells, f) {
        CellValue::Num(n) => n,
        v => panic!("{f} gave {v:?}"),
    }
}

fn text(cells: &[(&str, &str)], f: &str) -> String {
    match eval(cells, f) {
        CellValue::Text(t) => t,
        v => panic!("{f} gave {v:?}"),
    }
}

const DATA: &[(&str, &str)] = &[
    ("A1", "Name"),
    ("B1", "Qty"),
    ("C1", "Price"),
    ("A2", "apple"),
    ("B2", "3"),
    ("C2", "1.5"),
    ("A3", "banana"),
    ("B3", "5"),
    ("C3", "0.25"),
    ("A4", "cherry"),
    ("B4", "2"),
    ("C4", "4"),
    ("A5", "apple"),
    ("B5", "1"),
    ("C5", "1.5"),
];

#[test]
fn arithmetic() {
    assert_eq!(num(&[], "1+2*3"), 7.0);
    assert_eq!(num(&[], "-2^2"), 4.0);
    assert_eq!(num(&[], "2^3^2"), 64.0);
    assert_eq!(num(&[], "50%*4"), 2.0);
    assert_eq!(text(&[], "\"a\"&1&TRUE"), "a1TRUE");
    assert_eq!(eval(&[], "1/0"), CellValue::Err(affice_sheets::ErrorKind::Div0));
    assert_eq!(eval(&[], "1=1"), CellValue::Bool(true));
    assert_eq!(eval(&[], "\"A\"=\"a\""), CellValue::Bool(true));
}

#[test]
fn aggregates() {
    assert_eq!(num(DATA, "SUM(B2:B5)"), 11.0);
    assert_eq!(num(DATA, "SUMPRODUCT(B2:B5,C2:C5)"), 4.5 + 1.25 + 8.0 + 1.5);
    assert_eq!(num(DATA, "AVERAGE(B:B)"), 2.75);
    assert_eq!(num(DATA, "COUNT(A1:C5)"), 8.0);
    assert_eq!(num(DATA, "COUNTA(A1:C5)"), 15.0);
    assert_eq!(num(DATA, "COUNTIF(A2:A5,\"apple\")"), 2.0);
    assert_eq!(num(DATA, "SUMIF(A2:A5,\"a*\",B2:B5)"), 4.0);
    assert_eq!(num(DATA, "SUMIFS(B2:B5,A2:A5,\"apple\",C2:C5,\">1\")"), 4.0);
    assert_eq!(num(DATA, "MAX(B2:B5)-MIN(B2:B5)"), 4.0);
    assert_eq!(num(DATA, "MEDIAN(B2:B5)"), 2.5);
    assert!((num(DATA, "STDEV(B2:B5)") - 1.707825).abs() < 1e-6);
    assert_eq!(num(DATA, "LARGE(B2:B5,2)"), 3.0);
    assert_eq!(num(DATA, "RANK(3,B2:B5)"), 2.0);
}

#[test]
fn lookups() {
    assert_eq!(num(DATA, "VLOOKUP(\"banana\",A2:C5,3,FALSE)"), 0.25);
    assert_eq!(num(DATA, "INDEX(B2:B5,MATCH(\"cherry\",A2:A5,0))"), 2.0);
    assert_eq!(num(DATA, "XLOOKUP(\"cherry\",A2:A5,C2:C5)"), 4.0);
    assert_eq!(text(DATA, "XLOOKUP(\"kiwi\",A2:A5,A2:A5,\"none\")"), "none");
    assert_eq!(num(DATA, "SUM(INDEX(B2:C5,2,0))"), 5.25);
    assert_eq!(num(DATA, "SUM(OFFSET(B1,1,0,2,1))"), 8.0);
    assert_eq!(num(DATA, "SUM(INDIRECT(\"B\"&2&\":B3\"))"), 8.0);
    assert_eq!(num(DATA, "ROWS(A1:C5)*COLUMNS(A1:C5)"), 15.0);
    assert_eq!(num(&[("A1", "10"), ("A2", "20"), ("A3", "30")], "LOOKUP(25,A1:A3)"), 20.0);
}

#[test]
fn dynamic_arrays() {
    let wb = wb_with(&[("A1", "3"), ("A2", "1"), ("A3", "2"), ("C1", "=SORT(A1:A3)"), ("D1", "=SUM(C1#)"), ("E1", "=SEQUENCE(2,2)")]);
    let s = &wb.sheets[0];
    let v = |a: &str| s.value(CellAddr::parse(a).unwrap());
    assert_eq!(v("C1"), CellValue::Num(1.0));
    assert_eq!(v("C3"), CellValue::Num(3.0));
    assert_eq!(v("D1"), CellValue::Num(6.0));
    assert_eq!(v("F2"), CellValue::Num(4.0));
    // blocked spill
    let wb = wb_with(&[("A1", "=SEQUENCE(3)"), ("A2", "x")]);
    assert_eq!(wb.sheets[0].value(CellAddr::parse("A1").unwrap()), CellValue::Err(affice_sheets::ErrorKind::Spill));
    assert_eq!(num(DATA, "ROWS(UNIQUE(A2:A5))"), 3.0);
    assert_eq!(num(DATA, "SUM(FILTER(B2:B5,A2:A5=\"apple\"))"), 4.0);
    assert_eq!(text(DATA, "TEXTJOIN(\",\",TRUE,SORT(UNIQUE(A2:A5),1,-1))"), "cherry,banana,apple");
}

#[test]
fn lambdas() {
    assert_eq!(num(&[], "LET(x,2,y,x*3,x+y)"), 8.0);
    assert_eq!(num(&[], "LAMBDA(a,b,a*b)(3,4)"), 12.0);
    assert_eq!(num(&[], "SUM(MAP(SEQUENCE(3),LAMBDA(v,v*v)))"), 14.0);
    assert_eq!(num(&[], "REDUCE(0,SEQUENCE(4),LAMBDA(acc,v,acc+v))"), 10.0);
    assert_eq!(num(&[], "SUM(BYROW(SEQUENCE(2,2),LAMBDA(r,MAX(r))))"), 6.0);
    assert_eq!(num(&[], "LET(sq,LAMBDA(x,x*x),sq(5))"), 25.0);
}

#[test]
fn text_functions() {
    assert_eq!(text(&[], "PROPER(\"hello wORLD\")"), "Hello World");
    assert_eq!(text(&[], "MID(\"spreadsheet\",7,5)"), "sheet");
    assert_eq!(text(&[], "SUBSTITUTE(\"a-b-c\",\"-\",\"+\",2)"), "a-b+c");
    assert_eq!(num(&[], "SEARCH(\"S*T\",\"spreadsheet\")"), 1.0);
    assert_eq!(text(&[], "TEXT(1234.5,\"#,##0.00\")"), "1,234.50");
    assert_eq!(text(&[], "TEXT(DATE(2024,3,5),\"dddd d mmm\")"), "Tuesday 5 Mar");
    assert_eq!(text(&[], "TEXTBEFORE(\"a@b.com\",\"@\")"), "b".replace('b', "a"));
    assert_eq!(text(&[], "TRIM(\"  a   b  \")"), "a b");
}

#[test]
fn dates_and_finance() {
    assert_eq!(num(&[], "DATE(2024,1,31)+1"), 45323.0);
    assert_eq!(num(&[], "EOMONTH(DATE(2024,1,15),1)"), 45351.0);
    assert_eq!(num(&[], "NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,31))"), 23.0);
    assert_eq!(num(&[], "DATEDIF(DATE(2020,5,10),DATE(2024,3,1),\"Y\")"), 3.0);
    assert!((num(&[], "PMT(0.05/12,360,200000)") + 1073.643).abs() < 1e-3);
    assert!((num(&[("A1", "-100"), ("A2", "30"), ("A3", "40"), ("A4", "50")], "IRR(A1:A4)") - 0.0890).abs() < 1e-3);
    assert!((num(&[], "NPV(0.1,100,100)") - 173.553719).abs() < 1e-5);
}

#[test]
fn dependencies_and_cycles() {
    // a long chain written bottom-up
    let mut wb = Workbook::new();
    for r in 0..3000u32 {
        wb.set_input(0, CellAddr::new(r, 0), &format!("=A{}+1", r + 2));
    }
    wb.set_input(0, CellAddr::new(3000, 0), "1");
    recalc(&mut wb);
    assert_eq!(wb.sheets[0].value(CellAddr::new(0, 0)), CellValue::Num(3001.0));
    let mut wb = wb_with(&[("A1", "=B1"), ("B1", "=A1")]);
    let r = recalc(&mut wb);
    assert!(r.circular);
}

#[test]
fn cross_sheet() {
    let mut wb = Workbook::new();
    wb.add_sheet(Some("Data Sheet"));
    wb.set_input(1, CellAddr::new(0, 0), "21");
    wb.set_input(0, CellAddr::new(0, 0), "='Data Sheet'!A1*2");
    recalc(&mut wb);
    assert_eq!(wb.sheets[0].value(CellAddr::new(0, 0)), CellValue::Num(42.0));
}

#[test]
fn errors() {
    use affice_sheets::ErrorKind::*;
    assert_eq!(eval(&[], "NOSUCHFUNCTION(1)"), CellValue::Err(Name));
    assert_eq!(eval(&[], "IFERROR(1/0,\"x\")"), CellValue::Text("x".into()));
    assert_eq!(eval(&[], "VLOOKUP(\"q\",A1:B2,2,FALSE)"), CellValue::Err(NA));
    assert_eq!(eval(&[], "ISNA(NA())"), CellValue::Bool(true));
    assert_eq!(eval(&[], "SQRT(-1)"), CellValue::Err(Num));
}
