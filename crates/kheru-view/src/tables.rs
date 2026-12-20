//! The styles of tables every PowerPoint knows without a word about them in
//! the file: a file names one by its number only. Eleven families, each in
//! black and in the six accents of the theme. The looks were measured on
//! pictures PowerPoint drew of tables in all of them.

use std::fmt::Write as _;

use kheru_ooxml::ns;
use kheru_ooxml::xml::Element;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Themed1,
    Themed2,
    Light1,
    Light2,
    Light3,
    Medium1,
    Medium2,
    Medium3,
    Medium4,
    Dark1,
    Dark2,
}

/// The families with the numbers of their styles; whether the first of them
/// is the one without an accent.
#[rustfmt::skip]
const STYLES: [(Family, bool, &[&str]); 11] = [
    (
        Family::Themed1,
        false,
        &[
            "3C2FFA5D-87B4-456A-9821-1D502468CF0F",
            "284E427A-3D55-4303-BF80-6455036E1DE7",
            "69C7853C-536D-4A76-A0AE-DD22124D55A5",
            "775DCB02-9BB8-47FD-8907-85C794F793BA",
            "35758FB7-9AC5-4552-8A53-C91805E547FA",
            "08FB837D-C827-4EFA-A057-4D05807E0F7C",
        ],
    ),
    (
        Family::Themed2,
        false,
        &[
            "D113A9D2-9D6B-4929-AA2D-F23B5EE8CBE7",
            "18603FDC-E32A-4AB5-989C-0864C3EAD2B8",
            "306799F8-075E-4A3A-A7F6-7FBC6576F1A4",
            "E269D01E-BC32-4049-B463-5C60D7B0CCD2",
            "327F97BB-C833-4FB7-BDE5-3F7075034690",
            "638B1855-1B75-4FBE-930C-398BA8C253C6",
        ],
    ),
    (
        Family::Light1,
        true,
        &[
            "9D7B26C5-4107-4FEC-AEDC-1716B250A1EF",
            "3B4B98B0-60AC-42C2-AFA5-B58CD77FA1E5",
            "0E3FDE45-AF77-4B5C-9715-49D594BDF05E",
            "C083E6E3-FA7D-4D7B-A595-EF9225AFEA82",
            "D27102A9-8310-4765-A935-A1911B00CA55",
            "5FD0F851-EC5A-4D38-B0AD-8093EC10F338",
            "68D230F3-CF80-4859-8CE7-A43EE81993B5",
        ],
    ),
    (
        Family::Light2,
        true,
        &[
            "7E9639D4-E3E2-4D34-9284-5A2195B3D0D7",
            "69012ECD-51FC-41F1-AA8D-1B2483CD663E",
            "72833802-FEF1-4C79-8D5D-14CF1EAF98D9",
            "F2DE63D5-997A-4646-A377-4702673A728D",
            "17292A2E-F333-43FB-9621-5CBBE7FDCDCB",
            "5A111915-BE36-4E01-A7E5-04B1672EAD32",
            "912C8C85-51F0-491E-9774-3900AFEF0FD7",
        ],
    ),
    (
        Family::Light3,
        true,
        &[
            "616DA210-FB5B-4158-B5E0-FEB733F419BA",
            "BC89EF96-8CEA-46FF-86C4-4CE0E7609802",
            "5DA37D80-6434-44D0-A028-1B22A696006F",
            "8799B23B-EC83-4686-B30A-512413B5E67A",
            "ED083AE6-46FA-4A59-8FB0-9F97EB10719F",
            "BDBED569-4797-4DF1-A0F4-6AAB3CD982D8",
            "E8B1032C-EA38-4F05-BA0D-38AFFFC7BED3",
        ],
    ),
    (
        Family::Medium1,
        true,
        &[
            "793D81CF-94F2-401A-BA57-92F5A7B2D0C5",
            "B301B821-A1FF-4177-AEE7-76D212191A09",
            "9DCAF9ED-07DC-4A11-8D7F-57B35C25682E",
            "1FECB4D8-DB02-4DC6-A0A2-4F2EBAE1DC90",
            "1E171933-4619-4E11-9A3F-F7608DF75F80",
            "FABFCF23-3B69-468F-B69F-88F6DE6A72F2",
            "10A1B5D5-9B99-4C35-A422-299274C87663",
        ],
    ),
    (
        Family::Medium2,
        true,
        &[
            "073A0DAA-6AF3-43AB-8588-CEC1D06C72B9",
            "5C22544A-7EE6-4342-B048-85BDC9FD1C3A",
            "21E4AEA4-8DFA-4A89-87EB-49C32662AFE0",
            "F5AB1C69-6EDB-4FF4-983F-18BD219EF322",
            "00A15C55-8517-42AA-B614-E9B94910E393",
            "7DF18680-E054-41AD-8BC1-D1AEF772440D",
            "93296810-A885-4BE3-A3E7-6D5BEEA58F35",
        ],
    ),
    (
        Family::Medium3,
        true,
        &[
            "8EC20E35-A176-4012-BC5E-935CFFF8708E",
            "6E25E649-3F16-4E02-A733-19D2CDBF48F0",
            "85BE263C-DBD7-4A20-BB59-AAB30ACAA65A",
            "EB344D84-9AFB-497E-A393-DC336BA19D2E",
            "EB9631B5-78F2-41C9-869B-9F39066F8104",
            "74C1A8A3-306A-4EB7-A6B1-4F7E0EB9C5D6",
            "2A488322-F2BA-4B5B-9748-0D474271808F",
        ],
    ),
    (
        Family::Medium4,
        true,
        &[
            "D7AC3CCA-C797-4891-BE02-D94E43425B78",
            "69CF1AB2-1976-4502-BF36-3FF5EA218861",
            "8A107856-5554-42FB-B03E-39F5DBC370BA",
            "0505E3EF-67EA-436B-97B2-0124C06EBD24",
            "C4B1156A-380E-4F78-BDF5-A606A8083BF9",
            "22838BEF-8BB2-4498-84A7-C5851F593DF1",
            "16D9F66E-5EB9-4882-86FB-DCBF35E3C3E4",
        ],
    ),
    (
        Family::Dark1,
        true,
        &[
            "E8034E78-7F5D-4C2E-B375-FC64B27BC917",
            "125E5076-3810-47DD-B79F-674D7AD40C01",
            "37CE84F3-28C3-443E-9E96-99CF82512B78",
            "D03447BB-5D67-496B-8E87-E561075AD55C",
            "E929F9F4-4A8F-4326-A1B4-22849713DDAB",
            "8FD4443E-F989-4FC4-A0C8-D5A2AF1F390B",
            "AF606853-7671-496A-8E4F-DF71F8EC918B",
        ],
    ),
    (
        Family::Dark2,
        true,
        &[
            "5202B0CA-FC54-4496-8BCA-5EF66A818D29",
            "0660B408-B3CF-4A94-85FC-2B1E0A45F4A2",
            "91EBBBCC-DAD2-459C-BE2E-F6DE35CF9A28",
            "46F890A9-2807-4EBB-B81D-B2AA78EC7F39",
        ],
    ),
];

/// A colour of the theme, with a change such as `tint 20`.
fn color(name: &str, change: Option<(&str, u32)>) -> String {
    match change {
        Some((what, by)) => format!(
            r#"<a:schemeClr val="{name}"><a:{what} val="{}"/></a:schemeClr>"#,
            by * 1000
        ),
        None => format!(r#"<a:schemeClr val="{name}"/>"#),
    }
}

fn fill(name: &str, change: Option<(&str, u32)>) -> String {
    format!(
        "<a:fill><a:solidFill>{}</a:solidFill></a:fill>",
        color(name, change)
    )
}

/// A line on some sides, as wide as this many points.
fn line(sides: &[&str], width: u32, name: &str) -> String {
    each(
        sides,
        &format!(
            r#"<a:ln w="{}"><a:solidFill>{}</a:solidFill></a:ln>"#,
            width * 12_700,
            color(name, None)
        ),
    )
}

/// Two lines beside each other above the last row.
fn double(name: &str) -> String {
    line(&["top"], 4, name).replace("<a:ln ", r#"<a:ln cmpd="dbl" "#)
}

/// A line of the theme on some sides.
fn themed(sides: &[&str], index: u32, color: &str) -> String {
    each(
        sides,
        &format!(r#"<a:lnRef idx="{index}">{color}</a:lnRef>"#),
    )
}

fn without(sides: &[&str]) -> String {
    each(sides, "<a:ln><a:noFill/></a:ln>")
}

fn each(sides: &[&str], inner: &str) -> String {
    sides.iter().fold(String::new(), |mut all, s| {
        let _ = write!(all, "<a:{s}>{inner}</a:{s}>");
        all
    })
}

/// A part of a style: the colour of its text, if it is bold, its lines and
/// its fill.
fn part(name: &str, text: Option<&str>, bold: bool, lines: &str, fill: &str) -> String {
    let bold = if bold { r#" b="on""# } else { "" };
    let text = text.map(|t| color(t, None)).unwrap_or_default();
    format!(
        "<a:{name}><a:tcTxStyle{bold}>{text}</a:tcTxStyle><a:tcStyle><a:tcBdr>{lines}</a:tcBdr>{fill}</a:tcStyle></a:{name}>"
    )
}

const OUTER: [&str; 4] = ["left", "right", "top", "bottom"];
const ENDS: [&str; 2] = ["top", "bottom"];
const ALL: [&str; 6] = ["left", "right", "top", "bottom", "insideH", "insideV"];

/// The style with this number, written as a file would write it, if it is one
/// of the known ones.
pub fn known(id: &str) -> Option<Element> {
    let id = id.trim_matches(['{', '}']);
    let (family, plain, at) = STYLES.iter().find_map(|(family, plain, ids)| {
        let at = ids.iter().position(|i| i.eq_ignore_ascii_case(id))?;
        Some((*family, *plain, at))
    })?;
    let inner = if family == Family::Dark2 {
        // Two accents each: one for the rows, the next for the head.
        let (rows, head) = match at {
            0 => ("dk1", "dk1"),
            1 => ("accent1", "accent2"),
            2 => ("accent3", "accent4"),
            _ => ("accent5", "accent6"),
        };
        dark_2(rows, head)
    } else {
        let accent = match (plain, at) {
            (true, 0) => None,
            (true, n) => Some(format!("accent{n}")),
            (false, n) => Some(format!("accent{}", n + 1)),
        };
        pieces(family, accent.as_deref())
    };
    let xml = format!(r#"<a:tblStyle xmlns:a="{}">{inner}</a:tblStyle>"#, ns::A);
    kheru_ooxml::xml::parse(xml.as_bytes(), &Default::default()).ok()
}

fn bands(fill: &str) -> String {
    part("band1H", None, false, "", fill) + &part("band1V", None, false, "", fill)
}

fn columns(text: Option<&str>, fill: &str) -> String {
    part("firstCol", text, true, "", fill) + &part("lastCol", text, true, "", fill)
}

fn dark_2(rows: &str, head: &str) -> String {
    let pale = fill(rows, Some(("tint", 20)));
    part("wholeTbl", Some("dk1"), false, "", &pale)
        + &bands(&fill(rows, Some(("tint", 40))))
        + &columns(None, "")
        + &part("lastRow", None, true, &double("dk1"), &pale)
        + &part("firstRow", Some("lt1"), true, "", &fill(head, None))
}

fn pieces(family: Family, accent: Option<&str>) -> String {
    let dark = accent.unwrap_or("dk1");
    let ink = accent.unwrap_or("tx1");
    let own = color(dark, None);
    let white = color("lt1", None);
    let tint = |by| fill(dark, Some(("tint", by)));
    match family {
        Family::Themed1 => {
            let veil = fill(dark, Some(("alpha", 40)));
            let no_posts = without(&["insideV"]);
            format!(
                r#"<a:tblBg><a:fillRef idx="2">{own}</a:fillRef><a:effectRef idx="1">{own}</a:effectRef></a:tblBg>"#
            ) + &part("wholeTbl", Some("dk1"), false, &themed(&ALL, 1, &own), "")
                + &bands(&veil)
                + &part("firstCol", None, true, &themed(&["right"], 2, &own), "")
                + &part("lastCol", None, true, &themed(&["left"], 2, &own), "")
                + &part(
                    "lastRow",
                    None,
                    true,
                    &(themed(&ENDS, 2, &own) + &no_posts),
                    "",
                )
                + &part(
                    "firstRow",
                    Some("lt1"),
                    true,
                    &(themed(&["bottom"], 2, &white) + &no_posts),
                    &fill(dark, None),
                )
        }
        Family::Themed2 => {
            let edge = color(dark, Some(("tint", 50)));
            format!(
                r#"<a:tblBg><a:fillRef idx="3">{own}</a:fillRef><a:effectRef idx="3">{own}</a:effectRef></a:tblBg>"#
            ) + &part(
                "wholeTbl",
                Some("lt1"),
                false,
                &themed(&OUTER, 1, &edge),
                "",
            ) + &bands(&fill("lt1", Some(("alpha", 20))))
                + &part("firstCol", None, true, &themed(&["right"], 2, &white), "")
                + &part("lastCol", None, true, &themed(&["left"], 2, &white), "")
                + &part("lastRow", None, true, &themed(&["top"], 2, &white), "")
                + &part("firstRow", None, true, &themed(&["bottom"], 3, &white), "")
                + &part("seCell", None, false, &without(&["left", "top"]), "")
                + &part("swCell", None, false, &without(&["right", "top"]), "")
                + &part("neCell", None, false, &without(&["bottom"]), "")
        }
        Family::Light1 => {
            part("wholeTbl", Some("tx1"), false, &line(&ENDS, 1, ink), "")
                + &bands(&fill(ink, Some(("alpha", 20))))
                + &columns(None, "")
                + &part("lastRow", None, true, &line(&["top"], 1, ink), "")
                + &part("firstRow", None, true, &line(&["bottom"], 1, ink), "")
        }
        Family::Light2 => {
            let own = color(ink, None);
            part("wholeTbl", Some("tx1"), false, &themed(&OUTER, 1, &own), "")
                + &part("band1H", None, false, &themed(&ENDS, 1, &own), "")
                + &part(
                    "band1V",
                    None,
                    false,
                    &themed(&["left", "right"], 1, &own),
                    "",
                )
                + &columns(None, "")
                + &part("lastRow", None, true, &double(ink), "")
                + &part(
                    "firstRow",
                    Some("bg1"),
                    true,
                    "",
                    &format!(r#"<a:fillRef idx="1">{own}</a:fillRef>"#),
                )
        }
        Family::Light3 => {
            part("wholeTbl", Some("tx1"), false, &line(&ALL, 1, ink), "")
                + &bands(&fill(ink, Some(("alpha", 20))))
                + &columns(None, "")
                + &part("lastRow", None, true, &double(ink), "")
                + &part("firstRow", None, true, &line(&["bottom"], 2, ink), "")
        }
        Family::Medium1 => {
            let paper = fill("lt1", None);
            part(
                "wholeTbl",
                Some("dk1"),
                false,
                &line(&ALL[..5], 1, dark),
                &paper,
            ) + &bands(&tint(20))
                + &columns(None, "")
                + &part("lastRow", None, true, &double(dark), &paper)
                + &part("firstRow", Some("lt1"), true, "", &fill(dark, None))
        }
        Family::Medium2 => {
            let full = fill(dark, None);
            part(
                "wholeTbl",
                Some("dk1"),
                false,
                &line(&ALL, 1, "lt1"),
                &tint(20),
            ) + &bands(&tint(40))
                + &columns(Some("lt1"), &full)
                + &part(
                    "lastRow",
                    Some("lt1"),
                    true,
                    &line(&["top"], 3, "lt1"),
                    &full,
                )
                + &part(
                    "firstRow",
                    Some("lt1"),
                    true,
                    &line(&["bottom"], 3, "lt1"),
                    &full,
                )
        }
        Family::Medium3 => {
            let (paper, full) = (fill("lt1", None), fill(dark, None));
            part(
                "wholeTbl",
                Some("dk1"),
                false,
                &line(&ENDS, 2, "dk1"),
                &paper,
            ) + &bands(&fill("dk1", Some(("tint", 20))))
                + &columns(Some("lt1"), &full)
                + &part("lastRow", Some("dk1"), true, &double("dk1"), &paper)
                + &part(
                    "firstRow",
                    Some("lt1"),
                    true,
                    &line(&["bottom"], 2, "dk1"),
                    &full,
                )
        }
        Family::Medium4 => {
            part(
                "wholeTbl",
                Some("dk1"),
                false,
                &line(&ALL, 1, dark),
                &tint(20),
            ) + &bands(&tint(40))
                + &columns(None, "")
                + &part("lastRow", None, true, &line(&["top"], 2, dark), &tint(20))
                + &part("firstRow", None, true, "", &tint(20))
        }
        Family::Dark1 => {
            let (whole, band, side, last) = if accent.is_some() {
                let shade = |by| fill(dark, Some(("shade", by)));
                (fill(dark, None), shade(60), shade(60), shade(40))
            } else {
                (tint(20), tint(40), tint(60), tint(60))
            };
            let no_posts = without(&["insideV"]);
            part("wholeTbl", Some("lt1"), false, "", &whole)
                + &bands(&band)
                + &part("firstCol", None, true, &line(&["right"], 2, "lt1"), &side)
                + &part("lastCol", None, true, &line(&["left"], 2, "lt1"), &side)
                + &part(
                    "lastRow",
                    None,
                    true,
                    &(line(&["top"], 2, "lt1") + &no_posts),
                    &last,
                )
                + &part(
                    "firstRow",
                    None,
                    true,
                    &(line(&["bottom"], 2, "lt1") + &no_posts),
                    &fill("dk1", None),
                )
        }
        Family::Dark2 => dark_2(dark, dark),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_is_known_once() {
        let mut all: Vec<&str> = STYLES.iter().flat_map(|s| s.2).copied().collect();
        assert_eq!(all.len(), 72);
        for id in &all {
            let style = known(&format!("{{{}}}", id.to_lowercase())).unwrap();
            for name in ["wholeTbl", "band1H", "firstRow", "lastRow", "firstCol"] {
                assert!(style.child(ns::A, name).is_some(), "{id} {name}");
            }
        }
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 72);
        assert!(known("{00000000-0000-0000-0000-000000000000}").is_none());
    }
}
