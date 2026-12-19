//! DrawingML tables (`a:tbl`), as presentations use them.

use crate::drawing::{Fill, Line};
use crate::text::TextBody;
use crate::units::Emu;
use crate::xml::XmlWriter;

/// A cell of a table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cell {
    /// The text.
    pub text: TextBody,
    /// How many columns the cell spans; 1 is usual.
    pub col_span: u32,
    /// How many rows the cell spans; 1 is usual.
    pub row_span: u32,
    /// Whether the cell is covered by a cell to its left that spans columns.
    pub merged_across: bool,
    /// Whether the cell is covered by a cell above that spans rows.
    pub merged_down: bool,
    /// The space inside the cell: left, top, right, bottom.
    pub margins: Option<[Emu; 4]>,
    /// The vertical position of the text: `t`, `ctr` or `b`.
    pub anchor: Option<&'static str>,
    /// The fill.
    pub fill: Option<Fill>,
    /// The borders: left, right, top, bottom.
    pub borders: [Option<Line>; 4],
}

/// A row of a table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Row {
    /// The smallest height; the row grows with its text.
    pub height: Emu,
    /// One cell per column of the table, covered cells included.
    pub cells: Vec<Cell>,
}

/// A table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Table {
    /// The widths of the columns.
    pub columns: Vec<Emu>,
    /// The rows.
    pub rows: Vec<Row>,
    /// The identifier of a table style, a GUID in braces.
    pub style_id: Option<String>,
    /// Whether the first row is formatted as a header.
    pub first_row: bool,
    /// Whether the last row is formatted as a total.
    pub last_row: bool,
    /// Whether the first column is emphasised.
    pub first_col: bool,
    /// Whether the last column is emphasised.
    pub last_col: bool,
    /// Whether rows alternate in shade.
    pub band_rows: bool,
    /// Whether columns alternate in shade.
    pub band_cols: bool,
    /// Whether the table runs right to left.
    pub rtl: bool,
    /// Shadow and reflection.
    pub effects: Option<crate::drawing::Effects>,
}

/// The URI that marks a table inside `a:graphicData`.
pub const GRAPHIC_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/table";

impl Table {
    /// Writes `a:tbl`. Rows with fewer cells than columns are filled up with
    /// empty cells; cells beyond the columns are left out.
    pub fn write(&self, w: &mut XmlWriter) {
        w.start("a:tbl");
        w.start("a:tblPr");
        for (name, on) in [
            ("rtl", self.rtl),
            ("firstRow", self.first_row),
            ("firstCol", self.first_col),
            ("lastRow", self.last_row),
            ("lastCol", self.last_col),
            ("bandRow", self.band_rows),
            ("bandCol", self.band_cols),
        ] {
            if on {
                w.attr(name, 1);
            }
        }
        if let Some(effects) = &self.effects {
            effects.write(w);
        }
        if let Some(id) = &self.style_id {
            w.text_elem("a:tableStyleId", id);
        }
        w.end();
        w.start("a:tblGrid");
        for c in &self.columns {
            w.start("a:gridCol").attr("w", c.0.clamp(0, Emu::MAX)).end();
        }
        w.end();
        let empty = Cell::default();
        for row in &self.rows {
            w.start("a:tr").attr("h", row.height.0.clamp(0, Emu::MAX));
            for i in 0..self.columns.len() {
                write_cell(w, row.cells.get(i).unwrap_or(&empty));
            }
            w.end();
        }
        w.end();
    }
}

fn write_cell(w: &mut XmlWriter, cell: &Cell) {
    w.start("a:tc");
    if cell.row_span > 1 {
        w.attr("rowSpan", cell.row_span);
    }
    if cell.col_span > 1 {
        w.attr("gridSpan", cell.col_span);
    }
    if cell.merged_across {
        w.attr("hMerge", 1);
    }
    if cell.merged_down {
        w.attr("vMerge", 1);
    }
    cell.text.write(w, "a:txBody");
    w.start("a:tcPr");
    if let Some([l, t, r, b]) = cell.margins {
        let c = |v: Emu| v.0.clamp(0, Emu::MAX);
        w.attr("marL", c(l))
            .attr("marR", c(r))
            .attr("marT", c(t))
            .attr("marB", c(b));
    }
    w.attr_opt("anchor", cell.anchor);
    for (name, line) in ["a:lnL", "a:lnR", "a:lnT", "a:lnB"]
        .iter()
        .zip(&cell.borders)
    {
        if let Some(l) = line {
            l.write(w, name);
        }
    }
    if let Some(f) = &cell.fill {
        f.write(w);
    }
    w.end();
    w.end();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    #[test]
    fn a_table_is_written_with_every_grid_cell() {
        let t = Table {
            columns: vec![Emu(100), Emu(200)],
            rows: vec![Row {
                height: Emu(50),
                cells: vec![Cell {
                    text: TextBody::plain(&["a"]),
                    col_span: 2,
                    fill: Some(Fill::Solid(Color::rgb(1, 2, 3))),
                    borders: [None, None, None, Some(Line::none())],
                    ..Cell::default()
                }],
            }],
            first_row: true,
            ..Table::default()
        };
        let mut w = XmlWriter::new();
        t.write(&mut w);
        assert_eq!(
            w.finish(),
            concat!(
                r#"<a:tbl><a:tblPr firstRow="1"/><a:tblGrid><a:gridCol w="100"/><a:gridCol w="200"/></a:tblGrid>"#,
                r#"<a:tr h="50"><a:tc gridSpan="2"><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>a</a:t></a:r></a:p></a:txBody>"#,
                r#"<a:tcPr><a:lnB><a:noFill/></a:lnB><a:solidFill><a:srgbClr val="010203"/></a:solidFill></a:tcPr></a:tc>"#,
                r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p/></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl>"#
            )
        );
    }
}
