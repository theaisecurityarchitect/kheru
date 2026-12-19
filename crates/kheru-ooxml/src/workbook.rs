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

/// Writes a workbook with one sheet named [`SHEET_NAME`] holding `rows`.
pub fn write(rows: &[Vec<CellValue>]) -> Result<Vec<u8>> {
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
                CellValue::Empty | CellValue::Number(_) | CellValue::Date(_) => {}
            }
        }
        sheet.end();
    }
    sheet.end();

    let mut book = XmlWriter::document();
    book.start("workbook")
        .attr("xmlns", ns::S)
        .attr("xmlns:r", ns::R);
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
    if dates {
        // Two styles: the plain one, and days.
        pkg.put_xml(
            "/xl/styles.xml",
            ns::ct::SHEET_STYLES,
            format!(
                concat!(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                    r#"<styleSheet xmlns="{}"><fonts count="1"><font><sz val="11"/><name val="Arial"/></font></fonts>"#,
                    r#"<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>"#,
                    r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
                    r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
                    r#"<cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
                    r#"<xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs>"#,
                    r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
                ),
                ns::S
            ),
        )?;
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
}
