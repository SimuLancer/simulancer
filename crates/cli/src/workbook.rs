//! Excel workbooks as data files (issue #217): a sheet of an `.xlsx` file read
//! as the CSV text the rest of SimuLancer reads.
//!
//! A model names one as `data/plant.xlsx` (its first sheet) or
//! `data/plant.xlsx#Times` (the sheet named Times). Formulas are read as the
//! values Excel saved with them. A cell formatted as a date or a time is read
//! as Excel stores it, a number of days.

use std::io::Cursor;

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};

/// Whether a data path names a workbook (with or without a sheet).
pub fn is_workbook(path: &str) -> bool {
    split(path).0.to_ascii_lowercase().ends_with(".xlsx")
}

/// `data/plant.xlsx#Times` as (`data/plant.xlsx`, `Some("Times")`).
pub fn split(path: &str) -> (&str, Option<&str>) {
    match path.split_once('#') {
        Some((file, sheet)) => (file, Some(sheet)),
        None => (path, None),
    }
}

/// A workbook's sheets, in order, each with its rows as CSV.
pub fn sheets(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes))
        .map_err(|e| format!("can't read it as an Excel workbook (.xlsx): {e}"))?;
    let names = book.sheet_names();
    names
        .into_iter()
        .map(|name| {
            let range = book
                .worksheet_range(&name)
                .map_err(|e| format!("can't read its sheet `{name}`: {e}"))?;
            let text = csv(&range, &name)?;
            Ok((name, text))
        })
        .collect()
}

/// One sheet as CSV: the named one, or the first.
pub fn sheet_csv(bytes: &[u8], sheet: Option<&str>) -> Result<String, String> {
    let all = sheets(bytes)?;
    match sheet {
        None => all
            .into_iter()
            .next()
            .map(|(_, text)| text)
            .ok_or_else(|| "the workbook has no sheets".to_string()),
        Some(wanted) => {
            let names: Vec<String> = all.iter().map(|(n, _)| format!("`{n}`")).collect();
            all.into_iter()
                .find(|(n, _)| n == wanted)
                .map(|(_, text)| text)
                .ok_or_else(|| {
                    format!(
                        "the workbook has no sheet `{wanted}` (it has {})",
                        names.join(", ")
                    )
                })
        }
    }
}

/// A data file's text: the file as it is, or a workbook's sheet as CSV.
pub fn read_data(path: &str, bytes: Vec<u8>) -> Result<String, String> {
    if is_workbook(path) {
        let (_, sheet) = split(path);
        sheet_csv(&bytes, sheet).map_err(|e| format!("the data file {path}: {e}"))
    } else {
        String::from_utf8(bytes).map_err(|_| format!("the data file {path} isn't text (UTF-8)"))
    }
}

fn csv(range: &calamine::Range<Data>, sheet: &str) -> Result<String, String> {
    let (top, left) = range.start().unwrap_or((0, 0));
    let mut out = String::new();
    for (r, row) in range.rows().enumerate() {
        // Trailing empty cells don't make columns.
        let used = row
            .iter()
            .rposition(|c| *c != Data::Empty)
            .map_or(0, |i| i + 1);
        if used == 0 {
            continue;
        }
        let cells: Result<Vec<String>, String> = row[..used]
            .iter()
            .enumerate()
            .map(|(c, cell)| {
                cell_text(cell).ok_or_else(|| {
                    format!(
                        "cell {}{} of sheet `{sheet}` holds an error ({cell})",
                        column_name(left as usize + c),
                        top as usize + r + 1
                    )
                })
            })
            .collect();
        out.push_str(&cells?.join(","));
        out.push('\n');
    }
    Ok(out)
}

fn cell_text(cell: &Data) -> Option<String> {
    Some(match cell {
        Data::Empty => String::new(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => f.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(d) => d.as_f64().to_string(),
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => quoted(s),
        Data::Error(_) => return None,
    })
}

fn quoted(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// 0 → A, 25 → Z, 26 → AA.
fn column_name(mut i: usize) -> String {
    let mut name = Vec::new();
    loop {
        name.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    name.reverse();
    String::from_utf8(name).expect("ASCII")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOK: &[u8] = include_bytes!("../tests/data/plant.xlsx");

    #[test]
    fn sheets_as_csv() {
        let all = sheets(BOOK).unwrap();
        let names: Vec<&str> = all.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Times", "Loads"]);
        let times = &all[0].1;
        let mut lines = times.lines();
        assert_eq!(lines.next(), Some("order,minutes,who"));
        // Text with a comma or quotes is quoted as CSV quotes it.
        assert!(lines.next().unwrap().ends_with(",\"Ana, B.\""), "{times}");
        assert!(times.contains(",\"Lu \"\"L\"\"\"\n"), "{times}");
        assert_eq!(times.lines().count(), 41);
        assert_eq!(
            sheet_csv(BOOK, Some("Loads")).unwrap(),
            "load\n10\n20\n20\n30\n"
        );
        assert_eq!(sheet_csv(BOOK, None).unwrap(), *times);
    }

    #[test]
    fn paths_and_column_names() {
        assert!(
            is_workbook("data/plant.xlsx#Times")
                && is_workbook("data/P.XLSX")
                && !is_workbook("data/x.csv")
        );
        assert_eq!(
            split("data/plant.xlsx#Times"),
            ("data/plant.xlsx", Some("Times"))
        );
        assert_eq!(
            [
                column_name(0),
                column_name(25),
                column_name(26),
                column_name(701)
            ],
            ["A", "Z", "AA", "ZZ"]
        );
    }
}

/// Bytes from standard base64 (how the web pages send a file that isn't text).
pub fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let digits: Vec<u8> = text
        .bytes()
        .filter(|c| !c.is_ascii_whitespace() && *c != b'=')
        .collect();
    let mut out = Vec::with_capacity(digits.len() * 3 / 4);
    for chunk in digits.chunks(4) {
        let v: Vec<u8> = chunk
            .iter()
            .map(|&c| value(c).ok_or("the file isn't valid base64"))
            .collect::<Result<_, _>>()?;
        let n = v.iter().fold(0u32, |n, d| n << 6 | u32::from(*d)) << (6 * (4 - v.len()));
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        match v.len() {
            4 => out.extend_from_slice(&bytes),
            3 => out.extend_from_slice(&bytes[..2]),
            2 => out.push(bytes[0]),
            _ => return Err("the file isn't valid base64".into()),
        }
    }
    Ok(out)
}

/// The CSV files a workbook uploaded as `name` becomes in a project's data
/// folder: its sheets with data, as `plant.csv` for one sheet or
/// `plant-times.csv`, `plant-loads.csv` for several.
pub fn as_data_files(name: &str, bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    let stem = &name[..name.len() - ".xlsx".len()];
    let sheets: Vec<(String, String)> = sheets(bytes)
        .map_err(|e| format!("{name}: {e}"))?
        .into_iter()
        .filter(|(_, text)| !text.trim().is_empty())
        .collect();
    if sheets.is_empty() {
        return Err(format!("{name} has no sheet with data"));
    }
    if sheets.len() == 1 {
        return Ok(vec![(
            format!("{stem}.csv"),
            sheets.into_iter().next().expect("one").1,
        )]);
    }
    Ok(sheets
        .into_iter()
        .map(|(sheet, text)| {
            let slug: String = sheet
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            let slug = slug
                .split('-')
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("-");
            (format!("{stem}-{slug}.csv"), text)
        })
        .collect())
}

#[cfg(test)]
mod upload_tests {
    use super::*;

    #[test]
    fn base64_and_files_from_an_upload() {
        assert_eq!(decode_base64("TWFu").unwrap(), b"Man");
        assert_eq!(decode_base64("TWE=").unwrap(), b"Ma");
        assert_eq!(decode_base64("TQ==\n").unwrap(), b"M");
        assert!(decode_base64("T!==").is_err());
        let book = include_bytes!("../tests/data/plant.xlsx");
        let files = as_data_files("plant.xlsx", book).unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["plant-times.csv", "plant-loads.csv"]);
        assert!(files[1].1.starts_with("load\n10\n"));
    }
}
