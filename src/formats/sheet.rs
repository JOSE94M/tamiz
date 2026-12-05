//! Hojas de cálculo (xlsx, xls, ods) vía calamine.

use super::SheetKind;
use crate::doc::{Block, Doc, Node};
use crate::error::{Res, TzError};
use crate::safety::Limits;
use calamine::{Data, ExcelDateTime, Ods, Range, Reader, Sheet, SheetVisible, Xls, Xlsx};
use std::io::Cursor;

/// Celdas totales (alto × ancho de cada hoja visible) permitidas.
const MAX_CELLS: usize = 5_000_000;

pub fn parse(bytes: &[u8], kind: SheetKind, _lim: &Limits) -> Res<Doc> {
    let (format, mime) = match kind {
        SheetKind::Xlsx => ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        SheetKind::Xls => ("xls", "application/vnd.ms-excel"),
        SheetKind::Ods => ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    };
    let mut doc = Doc::new(format, mime);
    let sheets = read(bytes, kind, &mut doc)?;
    for (name, rows) in sheets {
        doc.nodes.push(Node::new(Block::Heading { level: 1, text: name.clone() }));
        doc.nodes.push(Node::new(Block::Table { name: Some(name.clone()), rows }));
        doc.sheets.push(name);
    }
    Ok(doc)
}

/// Abre el libro según `kind` y devuelve las hojas visibles no vacías.
fn read(bytes: &[u8], kind: SheetKind, doc: &mut Doc) -> Res<Vec<(String, Vec<Vec<String>>)>> {
    match kind {
        SheetKind::Xlsx => {
            let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(open_err)?;
            read_book(&mut book, doc)
        }
        SheetKind::Xls => {
            let mut book: Xls<_> = Xls::new(Cursor::new(bytes)).map_err(open_err)?;
            read_book(&mut book, doc)
        }
        SheetKind::Ods => {
            let mut book: Ods<_> = Ods::new(Cursor::new(bytes)).map_err(open_err)?;
            read_book(&mut book, doc)
        }
    }
}

fn open_err(e: impl std::fmt::Debug) -> TzError {
    // calamine no ofrece un tipo común; sus errores de contraseña son la variante `Password`.
    if format!("{e:?}").contains("Password") {
        return TzError::encrypted();
    }
    TzError::parse(format!("spreadsheet: {e:?}"))
}

fn read_book<'a, R>(book: &mut R, doc: &mut Doc) -> Res<Vec<(String, Vec<Vec<String>>)>>
where
    R: Reader<Cursor<&'a [u8]>>,
{
    let metas: Vec<Sheet> = book.sheets_metadata().to_vec();
    let mut out = Vec::new();
    let mut cells = 0usize;
    for meta in metas {
        if meta.visible != SheetVisible::Visible {
            doc.hidden += 1;
            continue;
        }
        let range = book.worksheet_range(&meta.name).map_err(|e| TzError::parse(format!("sheet '{}': {e:?}", meta.name)))?;
        let (h, w) = range.get_size();
        cells = cells.saturating_add(h.saturating_mul(w));
        if cells > MAX_CELLS {
            return Err(TzError::limit(format!("workbook has more than {MAX_CELLS} cells")));
        }
        let rows = trim(range_rows(&range));
        if !rows.is_empty() {
            out.push((meta.name, rows));
        }
    }
    Ok(out)
}

fn range_rows(range: &Range<Data>) -> Vec<Vec<String>> {
    range.rows().map(|r| r.iter().map(cell_text).collect()).collect()
}

/// Quita filas vacías al inicio y al final, y columnas vacías al final.
fn trim(mut rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let Some(first) = rows.iter().position(|r| r.iter().any(|c| !c.is_empty())) else {
        return Vec::new();
    };
    rows.drain(..first);
    while rows.last().is_some_and(|r| r.iter().all(String::is_empty)) {
        rows.pop();
    }
    let width = rows.iter().filter_map(|r| r.iter().rposition(|c| !c.is_empty()).map(|i| i + 1)).max().unwrap_or(0);
    for r in &mut rows {
        r.truncate(width);
    }
    rows
}

fn cell_text(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => float_text(*f),
        Data::String(s) => s.clone(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => datetime_text(dt),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(_) => "#ERR".to_string(),
    }
}

/// Enteros sin ".0"; el resto con la representación más corta de Rust (sin notación exponencial).
fn float_text(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e18 {
        (f as i64).to_string()
    } else {
        f.to_string()
    }
}

/// ISO 8601: fecha sola si la hora es medianoche; con hora `THH:MM:SS` (y `.mmm` si hay milisegundos).
fn datetime_text(dt: &ExcelDateTime) -> String {
    let v = dt.as_f64();
    if !v.is_finite() || v < 0.0 {
        return float_text(v);
    }
    if dt.is_duration() {
        let secs = (v * 86_400.0).round() as i64;
        return format!("PT{}H{}M{}S", secs / 3600, (secs % 3600) / 60, secs % 60);
    }
    let (y, mo, d, h, mi, s, ms) = dt.to_ymd_hms_milli();
    let date = format!("{y:04}-{mo:02}-{d:02}");
    match (h, mi, s, ms) {
        (0, 0, 0, 0) => date,
        (_, _, _, 0) => format!("{date}T{h:02}:{mi:02}:{s:02}"),
        _ => format!("{date}T{h:02}:{mi:02}:{s:02}.{ms:03}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Code;

    const BASIC: &[u8] = include_bytes!("../../tests/fixtures/sheet_basic.xlsx");

    #[test]
    fn floats_without_trailing_zero() {
        assert_eq!(float_text(3.0), "3");
        assert_eq!(float_text(-0.0), "0");
        assert_eq!(float_text(2.5), "2.5");
        assert_eq!(cell_text(&Data::Error(calamine::CellErrorType::Div0)), "#ERR");
        assert_eq!(cell_text(&Data::Bool(false)), "false");
    }

    #[test]
    fn trims_empty_edges() {
        let rows = vec![
            vec![String::new(), String::new()],
            vec!["a".into(), String::new(), String::new()],
            vec!["b".into(), "c".into(), String::new()],
            vec![String::new(), String::new(), String::new()],
        ];
        assert_eq!(trim(rows), vec![vec!["a".to_string(), String::new()], vec!["b".to_string(), "c".to_string()]]);
        assert!(trim(vec![vec![String::new()]]).is_empty());
    }

    #[test]
    fn fixture_skips_hidden_sheets() {
        let doc = parse(BASIC, SheetKind::Xlsx, &Limits::default()).unwrap();
        assert_eq!(doc.format, "xlsx");
        assert_eq!(doc.sheets, ["Datos"]);
        assert_eq!(doc.hidden, 2);
        assert!(matches!(&doc.nodes[0].block, Block::Heading { level: 1, text } if text == "Datos"));
        let Block::Table { rows, .. } = &doc.nodes[1].block else { panic!("expected table") };
        assert_eq!(rows[0], ["Nombre", "Cantidad", "Precio", "Activo", "Alta", "Estado"]);
        assert_eq!(rows[1], ["Ana", "3", "2.5", "true", "2024-01-02", "#ERR"]);
        assert_eq!(rows[2], ["Luis", "10", "3", "false", "", ""]);
    }

    #[test]
    fn legacy_xls_and_ods_match_xlsx_sheets() {
        let lim = Limits::default();
        let xls = parse(include_bytes!("../../tests/fixtures/sheet_basic.xls"), SheetKind::Xls, &lim).unwrap();
        let ods = parse(include_bytes!("../../tests/fixtures/sheet_basic.ods"), SheetKind::Ods, &lim).unwrap();
        for d in [&xls, &ods] {
            assert_eq!(d.sheets, ["Datos"]);
            let Block::Table { rows, .. } = &d.nodes[1].block else { panic!("expected table") };
            assert_eq!(rows[0][0], "Nombre");
            assert_eq!(rows[1][0], "Ana");
        }
        assert_eq!(xls.format, "xls");
        assert_eq!(ods.format, "ods");
    }

    #[test]
    fn garbage_is_parse_error() {
        let err = parse(b"no soy un libro", SheetKind::Xlsx, &Limits::default()).unwrap_err();
        assert_eq!(err.code, Code::Parse);
    }
}
