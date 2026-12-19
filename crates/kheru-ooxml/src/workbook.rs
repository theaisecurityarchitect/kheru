//! A minimal workbook writer: one sheet of numbers and text. It exists so
//! that charts carry their data in a form the application can edit; it is
//! not a spreadsheet library.

use crate::error::Result;
use crate::ns;
use crate::opc::{Package, ROOT};
use crate::xml::XmlWriter;

/// The value of a cell.
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    /// Nothing.
    Empty,
    /// A number. Values that are not finite are written as empty cells.
    Number(f64),
    /// A day, as the number a spreadsheet counts for it.
    Date(f64),
    /// Text.
    Text(String),
    /// A number with a format of its own, and the formula it comes from.
    Made {
        /// The formula, without the sign that starts it; nothing for a plain
        /// number.
        formula: Option<String>,
        /// The number, as the formula gives it. One that is not finite is
        /// an empty cell.
        value: f64,
        /// The format; empty for none.
        format: String,
    },
}

/// The letters of a column, counting from 0: `A`, `B`, ... `Z`, `AA`.
pub fn column_name(mut index: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (index % 26) as u8);
        index /= 26;
        if index == 0 {
            break;
        }
        index -= 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A number as written into XML: the shortest form that reads back the same.
pub fn number(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// The name of the only sheet.
pub const SHEET_NAME: &str = "Sheet1";

/// What a workbook holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Book {
    /// The cells, row by row.
    pub rows: Vec<Vec<CellValue>>,
    /// The format of the numbers of each column; nothing where it is
    /// missing or empty.
    pub formats: Vec<String>,
    /// Whether days are counted from 1904 instead of 1900.
    pub from_1904: bool,
}

/// Writes a workbook with one sheet named [`SHEET_NAME`] holding `rows`.
pub fn write(rows: &[Vec<CellValue>]) -> Result<Vec<u8>> {
    write_book(&Book {
        rows: rows.to_vec(),
        ..Book::default()
    })
}

/// Writes a workbook with one sheet named [`SHEET_NAME`].
pub fn write_book(book: &Book) -> Result<Vec<u8>> {
    let rows = &book.rows;
    // The formats that are used, each once. The first two styles are the
    // plain one and days.
    let mut formats: Vec<&str> = Vec::new();
    fn style_of<'b>(formats: &mut Vec<&'b str>, f: &'b str) -> usize {
        if f.is_empty() || f == "General" || f.len() > 200 || f.contains(char::is_control) {
            return 0;
        }
        let at = formats.iter().position(|o| *o == f).unwrap_or_else(|| {
            formats.push(f);
            formats.len() - 1
        });
        at + 2
    }
    let styles: Vec<usize> = book
        .formats
        .iter()
        .map(|f| style_of(&mut formats, f))
        .collect();
    let mut sheet = XmlWriter::document();
    sheet.start("worksheet").attr("xmlns", ns::S);
    sheet.start("sheetData");
    let mut dates = false;
    for (r, row) in rows.iter().enumerate() {
        sheet.start("row").attr("r", r + 1);
        for (c, cell) in row.iter().enumerate() {
            let at = format!("{}{}", column_name(c), r + 1);
            match cell {
                CellValue::Number(v) | CellValue::Date(v) if v.is_finite() => {
                    sheet.start("c").attr("r", at);
                    if matches!(cell, CellValue::Date(_)) {
                        dates = true;
                        sheet.attr("s", 1);
                    } else if let Some(s) = styles.get(c).filter(|s| **s > 0) {
                        sheet.attr("s", s);
                    }
                    sheet.text_elem("v", &number(*v));
                    sheet.end();
                }
                CellValue::Text(t) => {
                    sheet.start("c").attr("r", at).attr("t", "inlineStr");
                    sheet.start("is");
                    sheet.start("t").attr("xml:space", "preserve").text(t).end();
                    sheet.end();
                    sheet.end();
                }
                CellValue::Made {
                    formula,
                    value,
                    format,
                } if value.is_finite() => {
                    sheet.start("c").attr("r", at);
                    let s = style_of(&mut formats, format);
                    if s > 0 {
                        sheet.attr("s", s);
                    }
                    if let Some(f) = formula {
                        sheet.text_elem("f", f);
                    }
                    sheet.text_elem("v", &number(*value));
                    sheet.end();
                }
                CellValue::Made { .. }
                | CellValue::Empty
                | CellValue::Number(_)
                | CellValue::Date(_) => {}
            }
        }
        sheet.end();
    }
    sheet.end();

    let from_1904 = book.from_1904;
    let mut book = XmlWriter::document();
    book.start("workbook")
        .attr("xmlns", ns::S)
        .attr("xmlns:r", ns::R);
    if from_1904 {
        book.start("workbookPr").attr("date1904", 1).end();
    }
    book.start("sheets");
    book.start("sheet")
        .attr("name", SHEET_NAME)
        .attr("sheetId", 1)
        .attr("r:id", "rId1")
        .end();
    book.end();

    let mut pkg = Package::new();
    pkg.put_xml("/xl/workbook.xml", ns::ct::WORKBOOK, book.finish())?;
    pkg.put_xml(
        "/xl/worksheets/sheet1.xml",
        ns::ct::WORKSHEET,
        sheet.finish(),
    )?;
    pkg.relate(ROOT, ns::rel::OFFICE_DOCUMENT, "/xl/workbook.xml");
    pkg.relate(
        "/xl/workbook.xml",
        ns::rel::WORKSHEET,
        "/xl/worksheets/sheet1.xml",
    );
    if dates || !formats.is_empty() {
        let mut w = XmlWriter::document();
        w.start("styleSheet").attr("xmlns", ns::S);
        if !formats.is_empty() {
            w.start("numFmts").attr("count", formats.len());
            for (i, f) in formats.iter().enumerate() {
                w.start("numFmt")
                    .attr("numFmtId", 164 + i)
                    .attr("formatCode", f)
                    .end();
            }
            w.end();
        }
        w.start("fonts").attr("count", 1).start("font");
        w.start("sz").attr("val", 11).end();
        w.start("name").attr("val", "Arial").end();
        w.end().end();
        w.start("fills").attr("count", 2);
        for kind in ["none", "gray125"] {
            w.start("fill").start("patternFill");
            w.attr("patternType", kind).end().end();
        }
        w.end();
        w.start("borders").attr("count", 1).start("border");
        for side in ["left", "right", "top", "bottom", "diagonal"] {
            w.start(side).end();
        }
        w.end().end();
        let style = |w: &mut XmlWriter, number: usize, named: bool| {
            w.start("xf").attr("numFmtId", number);
            for of in ["fontId", "fillId", "borderId"] {
                w.attr(of, 0);
            }
            if named {
                w.attr("xfId", 0);
            }
            if number > 0 {
                w.attr("applyNumberFormat", 1);
            }
            w.end();
        };
        w.start("cellStyleXfs").attr("count", 1);
        style(&mut w, 0, false);
        w.end();
        w.start("cellXfs").attr("count", formats.len() + 2);
        for number in [0, 14]
            .into_iter()
            .chain((0..formats.len()).map(|i| 164 + i))
        {
            style(&mut w, number, true);
        }
        w.end();
        w.start("cellStyles").attr("count", 1).start("cellStyle");
        w.attr("name", "Normal")
            .attr("xfId", 0)
            .attr("builtinId", 0);
        w.end().end();
        w.end();
        pkg.put_xml("/xl/styles.xml", ns::ct::SHEET_STYLES, w.finish())?;
        pkg.relate("/xl/workbook.xml", ns::rel::STYLES, "/xl/styles.xml");
    }
    pkg.write()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Limits;

    #[test]
    fn columns_are_named_like_a_spreadsheet() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(25), "Z");
        assert_eq!(column_name(26), "AA");
        assert_eq!(column_name(27), "AB");
        assert_eq!(column_name(701), "ZZ");
        assert_eq!(column_name(702), "AAA");
    }

    #[test]
    fn numbers_keep_their_value() {
        assert_eq!(number(3.0), "3");
        assert_eq!(number(-0.5), "-0.5");
        assert_eq!(number(1e20), "100000000000000000000");
        assert_eq!(number(0.1 + 0.2).parse::<f64>().unwrap(), 0.1 + 0.2);
    }

    #[test]
    fn a_workbook_holds_its_cells() {
        let bytes = write(&[
            vec![CellValue::Empty, CellValue::Text(" Sales <1> ".into())],
            vec![
                CellValue::Text("Q1".into()),
                CellValue::Number(1.5),
                CellValue::Number(f64::NAN),
            ],
        ])
        .unwrap();
        let pkg = Package::read(&bytes, &Limits::default()).unwrap();
        let sheet = pkg
            .xml("/xl/worksheets/sheet1.xml", &Limits::default())
            .unwrap();
        let cells: Vec<_> = sheet
            .path(ns::S, &["sheetData"])
            .unwrap()
            .elements()
            .flat_map(|r| r.elements())
            .map(|c| (c.attr("r").unwrap().to_owned(), c.text()))
            .collect();
        assert_eq!(
            cells,
            [
                ("B1".to_owned(), " Sales <1> ".to_owned()),
                ("A2".to_owned(), "Q1".to_owned()),
                ("B2".to_owned(), "1.5".to_owned())
            ]
        );
    }

    #[test]
    fn a_cell_can_hold_a_formula_and_a_format() {
        let made = |formula: Option<&str>, value: f64| CellValue::Made {
            formula: formula.map(str::to_owned),
            value,
            format: "+0.0;-0.0".into(),
        };
        let bytes = write(&[vec![
            made(None, 2.0),
            made(Some("IF(A1<3,A1*2,0)"), 4.0),
            made(Some("1/0"), f64::NAN),
        ]])
        .unwrap();
        let pkg = Package::read(&bytes, &Limits::default()).unwrap();
        let sheet = String::from_utf8(pkg.get("/xl/worksheets/sheet1.xml").unwrap().data.clone());
        let sheet = sheet.unwrap();
        assert!(
            sheet.contains(r#"<c r="A1" s="2"><v>2</v></c><c r="B1" s="2"><f>IF(A1&lt;3,A1*2,0)</f><v>4</v></c>"#),
            "{sheet}"
        );
        assert!(!sheet.contains("C1\""), "{sheet}");
        let styles = String::from_utf8(pkg.get("/xl/styles.xml").unwrap().data.clone()).unwrap();
        assert!(styles.contains("+0.0;-0.0"), "{styles}");
    }
}
