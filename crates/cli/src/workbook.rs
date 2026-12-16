//! Excel workbooks as data files (issue #217): a sheet of an `.xlsx` file read
//! as the CSV text the rest of SimuLancer reads.
//!
//! A model names one as `data/plant.xlsx` (its first sheet) or
//! `data/plant.xlsx#Times` (the sheet named Times). Formulas are read as the
//! values Excel saved with them. A cell formatted as a date or a time is read
//! as Excel stores it, a number of days.

use std::io::{self, Cursor, Read};

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};

/// The most a workbook may hold once unpacked. An `.xlsx` file is a zip
/// archive, so a small file can unpack to gigabytes; it's measured by unpacking
/// it, not by the sizes the archive declares, which can lie.
const MAX_UNPACKED: u64 = 128 * 1024 * 1024;
/// The most sheets a workbook may have.
const MAX_SHEETS: usize = 50;
/// The most filled cells a sheet may have.
const MAX_CELLS: usize = 2_000_000;
/// The most text a sheet may become as CSV, as much as a CSV upload may be.
const MAX_TEXT: usize = 32 * 1024 * 1024;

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

type Book<'a> = Xlsx<Cursor<&'a [u8]>>;

/// Opens a workbook once it's known to unpack to a reasonable size.
fn open(bytes: &[u8]) -> Result<(Book<'_>, Vec<String>), String> {
    let unreadable =
        |e: &dyn std::fmt::Display| format!("can't read it as an Excel workbook (.xlsx): {e}");
    check_unpacked(bytes, MAX_UNPACKED).map_err(|e| e.unwrap_or_else(|e| unreadable(&e)))?;
    let book: Book = open_workbook_from_rs(Cursor::new(bytes)).map_err(|e| unreadable(&e))?;
    let names = book.sheet_names();
    if names.len() > MAX_SHEETS {
        return Err(format!(
            "it has {} sheets; a workbook may have at most {MAX_SHEETS}",
            names.len()
        ));
    }
    Ok((book, names))
}

/// Unpacks every file in the archive, counting bytes, and stops past `most`:
/// `Err(Ok(message))` when it's too big, `Err(Err(_))` when it isn't a zip
/// archive.
fn check_unpacked(bytes: &[u8], most: u64) -> Result<(), Result<String, zip::result::ZipError>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(Err)?;
    let mut left = most;
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(Err)?;
        let n = io::copy(&mut file.take(left + 1), &mut io::sink())
            .map_err(|e| Err(zip::result::ZipError::Io(e)))?;
        if n > left {
            return Err(Ok(format!(
                "it unpacks to more than {} MB; a workbook may hold at most that (save the sheets as CSV files instead)",
                most / (1024 * 1024)
            )));
        }
        left -= n;
    }
    Ok(())
}

/// A workbook's sheets, in order, each with its rows as CSV.
pub fn sheets(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    let (mut book, names) = open(bytes)?;
    names
        .into_iter()
        .map(|name| {
            let text = sheet_text(&mut book, &name)?;
            Ok((name, text))
        })
        .collect()
}

/// One sheet as CSV: the named one, or the first.
pub fn sheet_csv(bytes: &[u8], sheet: Option<&str>) -> Result<String, String> {
    let (mut book, names) = open(bytes)?;
    let name = match sheet {
        None => names.first().ok_or("the workbook has no sheets")?,
        Some(wanted) => names.iter().find(|n| *n == wanted).ok_or_else(|| {
            let names: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
            format!(
                "the workbook has no sheet `{wanted}` (it has {})",
                names.join(", ")
            )
        })?,
    };
    sheet_text(&mut book, name)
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

/// A sheet as CSV, read a cell at a time: only filled cells are kept, so a
/// sheet with one cell in A1 and one in XFD1048576 doesn't become a grid of
/// 17 billion. Columns start at the leftmost filled one, and empty rows are left
/// out.
fn sheet_text(book: &mut Book, name: &str) -> Result<String, String> {
    let cant = |e: &dyn std::fmt::Display| format!("can't read its sheet `{name}`: {e}");
    let too_big = || {
        format!(
            "its sheet `{name}` is too big: a sheet may have at most {} million filled cells and make at most {} MB of CSV",
            MAX_CELLS / 1_000_000,
            MAX_TEXT / (1024 * 1024)
        )
    };
    let mut reader = book.worksheet_cells_reader(name).map_err(|e| cant(&e))?;
    // Each filled cell as (row, column, where its text is in `texts`): a few
    // bytes a cell, plus its text.
    let mut cells: Vec<(u32, u32, u32, u32)> = Vec::new();
    let mut texts = String::new();
    while let Some(cell) = reader.next_cell().map_err(|e| cant(&e))? {
        let (row, column) = cell.get_position();
        let value = Data::from(cell.get_value().clone());
        if value == Data::Empty {
            continue;
        }
        let text = cell_text(&value).ok_or_else(|| {
            format!(
                "cell {}{} of sheet `{name}` holds an error ({value})",
                column_name(column as usize),
                row as usize + 1
            )
        })?;
        if cells.len() == MAX_CELLS || texts.len() + text.len() > MAX_TEXT {
            return Err(too_big());
        }
        cells.push((row, column, texts.len() as u32, text.len() as u32));
        texts.push_str(&text);
    }
    // In order, and the last of a cell given twice.
    cells.sort_by_key(|&(row, column, _, _)| (row, column));
    cells.dedup_by(|later, earlier| {
        let same = (later.0, later.1) == (earlier.0, earlier.1);
        if same {
            *earlier = *later;
        }
        same
    });
    let left = cells.iter().map(|c| c.1).min().unwrap_or(0);
    let mut out = String::new();
    for row in cells.chunk_by(|a, b| a.0 == b.0) {
        // A cell's commas: one per column from the previous cell (or the left edge).
        let mut previous = left;
        for &(_, column, start, len) in row {
            for _ in previous..column {
                out.push(',');
            }
            out.push_str(&texts[start as usize..(start + len) as usize]);
            previous = column;
        }
        out.push('\n');
        if out.len() > MAX_TEXT {
            return Err(too_big());
        }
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

    /// A workbook made here: its sheets' names and the rows inside `<sheetData>`.
    pub(super) fn book(sheets: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let mut put = |path: &str, text: String| {
            zip.start_file(path, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        };
        let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let rels = "http://schemas.openxmlformats.org/package/2006/relationships";
        let officedoc = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        put(
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#.into(),
        );
        put(
            "_rels/.rels",
            format!(
                r#"<Relationships xmlns="{rels}"><Relationship Id="r" Type="{officedoc}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
            ),
        );
        let listed: String = (1..=sheets.len())
            .map(|i| {
                format!(
                    r#"<sheet name="{}" sheetId="{i}" r:id="s{i}"/>"#,
                    sheets[i - 1].0
                )
            })
            .collect();
        put(
            "xl/workbook.xml",
            format!(
                r#"<workbook xmlns="{main}" xmlns:r="{officedoc}"><sheets>{listed}</sheets></workbook>"#
            ),
        );
        let targets: String = (1..=sheets.len())
            .map(|i| format!(r#"<Relationship Id="s{i}" Type="{officedoc}/worksheet" Target="worksheets/sheet{i}.xml"/>"#))
            .collect();
        put(
            "xl/_rels/workbook.xml.rels",
            format!(r#"<Relationships xmlns="{rels}">{targets}</Relationships>"#),
        );
        for (i, (_, rows)) in sheets.iter().enumerate() {
            put(
                &format!("xl/worksheets/sheet{}.xml", i + 1),
                format!(r#"<worksheet xmlns="{main}"><sheetData>{rows}</sheetData></worksheet>"#),
            );
        }
        zip.finish().unwrap().into_inner()
    }

    /// Two cells far apart make two short lines, not a grid of the box
    /// between them; a sheet whose CSV would be too long is refused (#253).
    #[test]
    fn far_apart_cells_and_a_sheet_too_big() {
        let corners = book(&[(
            "C",
            r#"<row r="1"><c r="B1"><v>1</v></c></row><row r="5000"><c r="F5000"><v>2</v></c></row>"#,
        )]);
        assert_eq!(sheet_csv(&corners, None).unwrap(), "1\n,,,,2\n");
        let wide: String = (1..=3000)
            .map(|r| {
                format!(r#"<row r="{r}"><c r="A{r}"><v>1</v></c><c r="XFD{r}"><v>2</v></c></row>"#)
            })
            .collect();
        let error = sheet_csv(&book(&[("W", &wide)]), None).unwrap_err();
        assert!(error.contains("its sheet `W` is too big"), "{error}");
    }

    /// A workbook may have at most 50 sheets, and unpack to a limited size,
    /// measured by unpacking it (#253).
    #[test]
    fn too_many_sheets_or_unpacking_too_big() {
        let row = r#"<row r="1"><c r="A1"><v>1</v></c></row>"#;
        let names: Vec<String> = (1..=51).map(|i| format!("S{i}")).collect();
        let many: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), row)).collect();
        let error = sheets(&book(&many)).unwrap_err();
        assert_eq!(error, "it has 51 sheets; a workbook may have at most 50");
        assert!(sheets(&book(&many[..50])).is_ok());

        let rows: String = (1..=40_000)
            .map(|r| format!(r#"<row r="{r}"><c r="A{r}"><v>1.5</v></c></row>"#))
            .collect();
        let big = book(&[("Big", &rows)]);
        assert!(big.len() < 256 * 1024, "small packed: {} bytes", big.len());
        let error = check_unpacked(&big, 1024 * 1024).unwrap_err().unwrap();
        assert!(error.starts_with("it unpacks to more than 1 MB"), "{error}");
        assert!(check_unpacked(&big, 4 * 1024 * 1024).is_ok());
        assert!(check_unpacked(b"not a zip", 1024).unwrap_err().is_err());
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
        .enumerate()
        .map(|(i, (sheet, text))| {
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
            // A name with no letter or digit (`..`, `★`) is named by its place.
            let slug = if slug.is_empty() {
                format!("sheet-{}", i + 1)
            } else {
                slug
            };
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
        // A sheet name with no letter or digit is named by its place.
        let row = r#"<row r="1"><c r="A1"><v>1</v></c></row>"#;
        let odd = super::tests::book(&[("Times", row), ("..", row)]);
        let files = as_data_files("plant.xlsx", &odd).unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["plant-times.csv", "plant-sheet-2.csv"]);
    }
}
