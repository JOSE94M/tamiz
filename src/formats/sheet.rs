//! Hojas de cálculo (xlsx, xls, ods) vía calamine.

use super::SheetKind;
use crate::doc::{Block, Doc, Node, clean_inline};
use crate::error::{Res, TzError};
use crate::safety::{Limits, Zip, open_zip, read_entry_str};
use calamine::{Data, ExcelDateTime, Ods, Range, Reader, Sheet, SheetVisible, Xls, Xlsx};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader as XmlReader, XmlVersion};
use std::collections::HashMap;
use std::io::Cursor;

/// Celdas totales (alto × ancho de cada hoja visible) permitidas.
const MAX_CELLS: usize = 5_000_000;

pub fn parse(bytes: &[u8], kind: SheetKind, lim: &Limits) -> Res<Doc> {
    let (format, mime) = match kind {
        SheetKind::Xlsx => (
            "xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
        SheetKind::Xls => ("xls", "application/vnd.ms-excel"),
        SheetKind::Ods => ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    };
    let looks = if kind == SheetKind::Xlsx {
        scan_xlsx(bytes, lim)?
    } else {
        HashMap::new()
    };
    let mut doc = Doc::new(format, mime);
    let sheets = read(bytes, kind, &looks, &mut doc)?;
    for (name, rows) in sheets {
        // Mismo texto que verá `--sheet` tras finalize (sin invisibles ni espacios dobles).
        let name = clean_inline(&name);
        doc.nodes.push(Node::new(Block::Heading {
            level: 1,
            text: name.clone(),
        }));
        doc.nodes.push(Node::new(Block::Table {
            name: Some(name.clone()),
            rows,
        }));
        doc.sheets.push(name);
    }
    Ok(doc)
}

/// Abre el libro según `kind` y devuelve las hojas visibles no vacías.
fn read(
    bytes: &[u8],
    kind: SheetKind,
    looks: &HashMap<String, SheetLook>,
    doc: &mut Doc,
) -> Res<Vec<(String, Vec<Vec<String>>)>> {
    match kind {
        SheetKind::Xlsx => {
            let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(open_err)?;
            read_book(&mut book, looks, doc)
        }
        SheetKind::Xls => {
            let mut book: Xls<_> = Xls::new(Cursor::new(bytes)).map_err(open_err)?;
            read_book(&mut book, looks, doc)
        }
        SheetKind::Ods => {
            let mut book: Ods<_> = Ods::new(Cursor::new(bytes)).map_err(open_err)?;
            read_book(&mut book, looks, doc)
        }
    }
}

/// Lo que calamine no cuenta de una hoja.
#[derive(Default)]
struct SheetLook {
    /// (fila, columna) desde 0, en orden, de las celdas cuyo formato cambia el
    /// valor que se lee.
    shown: Vec<(u32, u32, Show)>,
    hidden_rows: Vec<u32>,
    // Inicio y máximo final acumulado, ambos incluidos, desde cero.
    hidden_cols: Vec<(u32, u32)>,
}

/// Formatos de número que cambian lo que dice el valor guardado.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Show {
    /// `0.21` → `21%`
    Percent,
    /// `8001` con `00000` → `08001`
    Digits(u8),
}

/// Antes de que calamine reserve la matriz densa de cada hoja, mira el `<dimension>` y la
/// referencia `r` de cada celda de `xl/worksheets/*.xml`. Un rango mayor que MAX_CELLS se rechaza.
/// De paso anota, por nombre de hoja, los formatos y lo oculto.
fn scan_xlsx(bytes: &[u8], lim: &Limits) -> Res<HashMap<String, SheetLook>> {
    let mut z = open_zip(bytes, lim)?;
    let styles = read_entry_str(&mut z, "xl/styles.xml", lim)?.unwrap_or_default();
    let formats = cell_formats(&styles)?;
    let names = sheet_parts(&mut z, lim)?;
    let parts: Vec<String> = z
        .file_names()
        .filter_map(Result::ok)
        .map(|n| n.into_owned())
        .filter(|n| n.starts_with("xl/worksheets/") && n.ends_with(".xml"))
        .collect();
    let mut out = HashMap::new();
    for part in parts {
        let Some(xml) = read_entry_str(&mut z, &part, lim)? else {
            continue;
        };
        let (rows, cols, look) = scan_sheet(&xml, &formats)?;
        if rows.saturating_mul(cols) > MAX_CELLS as u64 {
            return Err(TzError::limit(format!(
                "sheet '{part}' spans {rows} rows x {cols} columns (max {MAX_CELLS} cells)"
            )));
        }
        if let Some(name) = names.get(&part)
            && out.insert(name.clone(), look).is_some()
        {
            return Err(TzError::parse("ambiguous worksheet name"));
        }
    }
    Ok(out)
}

/// Atributo por su nombre local.
fn attr(e: &BytesStart, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == key)
        .and_then(|a| a.normalized_value(XmlVersion::Implicit1_0).ok())
        .map(|v| v.into_owned())
}

/// Una lectura parcial puede perder las marcas de visibilidad.
fn each_tag(xml: &str, mut f: impl FnMut(&str, &BytesStart)) -> Res<()> {
    let mut reader = XmlReader::from_str(xml);
    loop {
        match reader
            .read_event()
            .map_err(|_| TzError::parse("invalid worksheet XML"))?
        {
            Event::Start(e) | Event::Empty(e) => f(e.local_name().as_ref(), &e),
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// Fichero de cada hoja → su nombre.
fn sheet_parts(z: &mut Zip, lim: &Limits) -> Res<HashMap<String, String>> {
    let mut read = |p: &str| Ok(read_entry_str(z, p, lim)?.unwrap_or_default());
    let (book, rels) = (
        read("xl/workbook.xml")?,
        read("xl/_rels/workbook.xml.rels")?,
    );
    let mut targets = HashMap::new();
    each_tag(&rels, |tag, e| {
        if tag == "Relationship"
            && let (Some(id), Some(t)) = (attr(e, "Id"), attr(e, "Target"))
        {
            let part = match t.strip_prefix('/') {
                Some(t) => t.to_string(),
                None => format!("xl/{t}"),
            };
            targets.insert(id, part);
        }
    })?;
    let mut names = HashMap::new();
    each_tag(&book, |tag, e| {
        // `r:id`, no `sheetId`.
        if tag == "sheet"
            && let (Some(name), Some(id)) = (attr(e, "name"), attr(e, "id"))
            && let Some(part) = targets.get(&id)
        {
            names.insert(part.clone(), name);
        }
    })?;
    Ok(names)
}

/// Formato de cada índice de estilo de celda (`s`).
fn cell_formats(styles: &str) -> Res<Vec<Option<Show>>> {
    let mut custom: HashMap<String, Option<Show>> = HashMap::new();
    let mut out = Vec::new();
    let mut in_cells = false;
    each_tag(styles, |tag, e| match tag {
        "numFmt" => {
            if let (Some(id), Some(code)) = (attr(e, "numFmtId"), attr(e, "formatCode")) {
                custom.insert(id, show_of(&code));
            }
        }
        "cellXfs" => in_cells = true,
        "cellStyles" | "dxfs" => in_cells = false,
        "xf" if in_cells => {
            let id = attr(e, "numFmtId").unwrap_or_default();
            out.push(match (custom.get(&id), id.as_str()) {
                (Some(show), _) => *show,
                (None, "9" | "10") => Some(Show::Percent),
                _ => None,
            });
        }
        _ => {}
    })?;
    Ok(out)
}

/// Primera sección de un código de formato.
fn show_of(code: &str) -> Option<Show> {
    let mut bare = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            ';' => break,
            '"' => {
                chars.by_ref().find(|&c| c == '"');
            }
            '[' => {
                chars.by_ref().find(|&c| c == ']');
            }
            '\\' | '_' | '*' => {
                chars.next();
                // Un literal entre los dígitos (`000\-000`) no se sabe imitar.
                bare.push(if c == '_' { ' ' } else { '-' });
            }
            c => bare.push(c),
        }
    }
    let bare = bare.trim();
    if bare.contains('%') {
        Some(Show::Percent)
    } else if (2..=30).contains(&bare.len()) && bare.bytes().all(|b| b == b'0') {
        Some(Show::Digits(bare.len() as u8))
    } else {
        None
    }
}

/// Máxima fila y columna declaradas en `<dimension>` o usadas por alguna celda `<c r>`,
/// y el aspecto de la hoja.
fn scan_sheet(xml: &str, formats: &[Option<Show>]) -> Res<(u64, u64, SheetLook)> {
    let (mut rows, mut cols) = (0u64, 0u64);
    let mut look = SheetLook::default();
    let any_format = formats.iter().any(Option::is_some);
    let mut invalid = false;
    let mut hidden_row = None;
    each_tag(xml, |tag, e| {
        let wanted = match tag {
            "dimension" => "ref",
            "c" => "r",
            "row" | "col" => {
                if tag == "row" {
                    hidden_row = None;
                }
                match attr(e, "hidden").as_deref().map(str::trim) {
                    None | Some("0" | "false") => return,
                    Some("1" | "true") => (),
                    _ => {
                        invalid = true;
                        return;
                    }
                }
                let index = |key| attr(e, key)?.parse::<u32>().ok()?.checked_sub(1);
                if tag == "row" {
                    match index("r") {
                        Some(r) if r < 1_048_576 => {
                            look.hidden_rows.push(r);
                            hidden_row = Some(u64::from(r) + 1);
                        }
                        _ => invalid = true,
                    }
                } else {
                    match (index("min"), index("max")) {
                        (Some(a), Some(b)) if a <= b && b < 16_384 => look.hidden_cols.push((a, b)),
                        _ => invalid = true,
                    }
                }
                return;
            }
            _ => return,
        };
        let (mut at, mut style) = (None, None);
        // Todos los `r`, con prefijo o sin él: calamine podría leer cualquiera.
        for a in e.attributes().flatten() {
            let name = a.key.local_name();
            let name = name.as_ref();
            if name != wanted && name != "s" {
                continue;
            }
            let Ok(v) = a.normalized_value(XmlVersion::Implicit1_0) else {
                continue;
            };
            if name == "s" {
                style = v.parse::<usize>().ok();
                continue;
            }
            for (r, c) in v.split(':').filter_map(parse_ref) {
                rows = rows.max(r);
                cols = cols.max(c);
                at = Some((r, c));
            }
        }
        if tag == "c" && hidden_row.is_some() && at.map(|(r, _)| r) != hidden_row {
            invalid = true;
        }
        if any_format
            && tag == "c"
            && let Some((r, c)) = at
            && let Some(show) = style.and_then(|s| *formats.get(s)?)
            && let (Ok(r), Ok(c)) = (u32::try_from(r), u32::try_from(c))
            && r > 0
        {
            look.shown.push((r - 1, c - 1, show));
        }
    })?;
    look.shown.sort_by_key(|&(r, c, _)| (r, c));
    if invalid {
        return Err(TzError::parse("ambiguous worksheet visibility"));
    }
    look.hidden_rows.sort_unstable();
    look.hidden_cols.sort_unstable();
    // Agrupa los solapes sin expandir cada intervalo por separado.
    let mut end = 0;
    for (_, last) in &mut look.hidden_cols {
        end = end.max(*last);
        *last = end;
    }
    Ok((rows, cols, look))
}

/// "AB12" -> (fila 12, columna 28). `None` si no es una referencia de celda.
fn parse_ref(s: &str) -> Option<(u64, u64)> {
    let letters = s.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (col_s, row_s) = s.split_at(letters);
    if col_s.is_empty() || row_s.is_empty() || !row_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let col = col_s.bytes().fold(0u64, |acc, b| {
        acc.saturating_mul(26)
            .saturating_add(u64::from(b.to_ascii_uppercase() - b'A' + 1))
    });
    let row: u64 = row_s.parse().ok()?;
    Some((row, col))
}

fn open_err(e: impl std::fmt::Debug) -> TzError {
    // calamine no ofrece un tipo común; sus errores de contraseña son la variante `Password`.
    if format!("{e:?}").contains("Password") {
        return TzError::encrypted();
    }
    TzError::parse(format!("spreadsheet: {e:?}"))
}

fn read_book<'a, R>(
    book: &mut R,
    looks: &HashMap<String, SheetLook>,
    doc: &mut Doc,
) -> Res<Vec<(String, Vec<Vec<String>>)>>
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
        let look = looks.get(&meta.name);
        if doc.format == "xlsx" && look.is_none() {
            return Err(TzError::parse("cannot verify worksheet visibility"));
        }
        let range = book
            .worksheet_range(&meta.name)
            .map_err(|e| TzError::parse(format!("sheet '{}': {e:?}", meta.name)))?;
        let (h, w) = range.get_size();
        cells = cells.saturating_add(h.saturating_mul(w));
        if cells > MAX_CELLS {
            return Err(TzError::limit(format!(
                "workbook has more than {MAX_CELLS} cells"
            )));
        }
        let default = SheetLook::default();
        let look = look.unwrap_or(&default);
        doc.hidden += u32::from(!look.hidden_rows.is_empty() || !look.hidden_cols.is_empty());
        let rows = trim(range_rows(&range, look));
        if !rows.is_empty() {
            out.push((meta.name, rows));
        }
    }
    Ok(out)
}

fn range_rows(range: &Range<Data>, look: &SheetLook) -> Vec<Vec<String>> {
    let (top, left) = range.start().unwrap_or((0, 0));
    let mut shown = look.shown.iter().peekable();
    // Reserva solo las celdas visibles sin redimensionar cada fila.
    let visible = |c: u32| {
        let i = look.hidden_cols.partition_point(|(start, _)| *start <= c);
        i == 0 || look.hidden_cols[i - 1].1 < c
    };
    let width = range.width();
    let kept = if look.hidden_cols.is_empty() {
        width
    } else {
        (left..).take(width).filter(|c| visible(*c)).count()
    };
    let mut rows = Vec::with_capacity(range.height());
    for (cells, r) in range.rows().zip(top..) {
        if look.hidden_rows.binary_search(&r).is_ok() {
            continue;
        }
        let mut row = Vec::with_capacity(kept);
        for (d, c) in cells.iter().zip(left..) {
            if !visible(c) {
                continue;
            }
            while shown.next_if(|s| (s.0, s.1) < (r, c)).is_some() {}
            let show = shown.peek().filter(|s| (s.0, s.1) == (r, c));
            row.push(cell_text(d, show.map(|s| s.2)));
        }
        rows.push(row);
    }
    rows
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
    let width = rows
        .iter()
        .filter_map(|r| r.iter().rposition(|c| !c.is_empty()).map(|i| i + 1))
        .max()
        .unwrap_or(0);
    for r in &mut rows {
        r.truncate(width);
    }
    rows
}

fn cell_text(d: &Data, show: Option<Show>) -> String {
    let number = match d {
        Data::Int(i) => Some(*i as f64),
        Data::Float(f) => Some(*f),
        _ => None,
    };
    match (show, number) {
        (Some(Show::Percent), Some(n)) => return format!("{}%", float_text(n * 100.0)),
        (Some(Show::Digits(w)), Some(n)) if n >= 0.0 && n.fract() == 0.0 => {
            return format!("{:0>1$}", float_text(n), usize::from(w));
        }
        _ => {}
    }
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

/// Enteros sin ".0"; el resto con 15 cifras significativas, las que guarda Excel
/// (`0.1+0.2` es `0.3`), y sin notación exponencial.
fn float_text(f: f64) -> String {
    let f = format!("{f:.14e}").parse().unwrap_or(f);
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
    // Menos de un día no es una fecha: es una hora.
    if v < 1.0 {
        return match (s, ms) {
            (0, 0) => format!("{h:02}:{mi:02}"),
            (_, 0) => format!("{h:02}:{mi:02}:{s:02}"),
            _ => format!("{h:02}:{mi:02}:{s:02}.{ms:03}"),
        };
    }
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
        assert_eq!(
            cell_text(&Data::Error(calamine::CellErrorType::Div0), None),
            "#ERR"
        );
        assert_eq!(cell_text(&Data::Bool(false), None), "false");
    }

    #[test]
    fn trims_empty_edges() {
        let rows = vec![
            vec![String::new(), String::new()],
            vec!["a".into(), String::new(), String::new()],
            vec!["b".into(), "c".into(), String::new()],
            vec![String::new(), String::new(), String::new()],
        ];
        assert_eq!(
            trim(rows),
            vec![
                vec!["a".to_string(), String::new()],
                vec!["b".to_string(), "c".to_string()]
            ]
        );
        assert!(trim(vec![vec![String::new()]]).is_empty());
    }

    #[test]
    fn fixture_skips_hidden_sheets() {
        let doc = parse(BASIC, SheetKind::Xlsx, &Limits::default()).unwrap();
        assert_eq!(doc.format, "xlsx");
        assert_eq!(doc.sheets, ["Datos"]);
        assert_eq!(doc.hidden, 2);
        assert!(
            matches!(&doc.nodes[0].block, Block::Heading { level: 1, text } if text == "Datos")
        );
        let Block::Table { rows, .. } = &doc.nodes[1].block else {
            panic!("expected table")
        };
        assert_eq!(
            rows[0],
            ["Nombre", "Cantidad", "Precio", "Activo", "Alta", "Estado"]
        );
        assert_eq!(rows[1], ["Ana", "3", "2.5", "true", "2024-01-02", "#ERR"]);
        assert_eq!(rows[2], ["Luis", "10", "3", "false", "", ""]);
    }

    #[test]
    fn legacy_xls_and_ods_match_xlsx_sheets() {
        let lim = Limits::default();
        let xls = parse(
            include_bytes!("../../tests/fixtures/sheet_basic.xls"),
            SheetKind::Xls,
            &lim,
        )
        .unwrap();
        let ods = parse(
            include_bytes!("../../tests/fixtures/sheet_basic.ods"),
            SheetKind::Ods,
            &lim,
        )
        .unwrap();
        for d in [&xls, &ods] {
            assert_eq!(d.sheets, ["Datos"]);
            let Block::Table { rows, .. } = &d.nodes[1].block else {
                panic!("expected table")
            };
            assert_eq!(rows[0][0], "Nombre");
            assert_eq!(rows[1][0], "Ana");
        }
        assert_eq!(xls.format, "xls");
        assert_eq!(ods.format, "ods");
    }

    #[test]
    fn parse_ref_and_extent() {
        assert_eq!(parse_ref("A1"), Some((1, 1)));
        assert_eq!(parse_ref("XFD1048576"), Some((1048576, 16384)));
        assert_eq!(parse_ref("A"), None);
        assert_eq!(parse_ref("1A"), None);
        let xml = r#"<worksheet><dimension ref="A1:C3"/><sheetData><row><c r="B7"/></row></sheetData></worksheet>"#;
        let extent = |xml| {
            let (rows, cols, _) = scan_sheet(xml, &[]).unwrap();
            (rows, cols)
        };
        assert_eq!(extent(xml), (7, 3));
        assert_eq!(extent("<worksheet/>"), (0, 0));
        assert_eq!(extent(r#"<c x:r="A1" r="C9"/>"#), (9, 3));
    }

    #[test]
    fn number_formats() {
        for (code, show) in [
            ("0%", Some(Show::Percent)),
            ("0.00%;[Red]-0.00%", Some(Show::Percent)),
            ("00000", Some(Show::Digits(5))),
            ("[$-C0A]00000", Some(Show::Digits(5))),
            ("0", None),
            ("#,##0.00\\ \"€\"", None),
            ("000\\-000", None),
            ("0\"%\"", None),
            ("General", None),
        ] {
            assert_eq!(show_of(code), show, "{code}");
        }
    }

    #[test]
    fn values_read_as_shown() {
        use std::io::Write;
        let mut buf = Vec::new();
        let mut w = zip::ZipWriter::new(Cursor::new(&mut buf));
        for (path, xml) in [
            (
                "_rels/.rels",
                r#"<Relationships><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<workbook xmlns:r="r"><sheets><sheet name="Datos" sheetId="7" r:id="rId3"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
            (
                "xl/styles.xml",
                r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="00000"/><numFmt numFmtId="165" formatCode="hh:mm"/></numFmts>
                   <cellStyleXfs><xf numFmtId="9"/></cellStyleXfs>
                   <cellXfs><xf numFmtId="0"/><xf numFmtId="9"/><xf numFmtId="164"/><xf numFmtId="165"/></cellXfs></styleSheet>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><sheetData>
                   <row r="2"><c r="B2" s="1"><v>0.21</v></c><c r="C2" s="2"><v>8001</v></c><c r="D2"><v>0.30000000000000004</v></c></row>
                   <row r="3" hidden="1"><c r="B3" s="3"><v>0.39583333333333331</v></c><c r="D3" s="1"><v>0.125</v></c></row>
                   </sheetData></worksheet>"#,
            ),
        ] {
            w.start_file(path, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(xml.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        let doc = parse(&buf, SheetKind::Xlsx, &Limits::default()).unwrap();
        let Block::Table { rows, .. } = &doc.nodes[1].block else {
            panic!("expected table")
        };
        assert_eq!(rows[0], ["21%", "08001", "0.3"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(doc.hidden, 1);
    }

    #[test]
    fn ambiguous_hidden_ranges_are_rejected() {
        for xml in [
            r#"<row hidden="1" r="2"><c r="A3"/></row>"#,
            r#"<row hidden="1"/>"#,
            r#"<col hidden="1" min="2" max="1"/>"#,
        ] {
            assert!(scan_sheet(xml, &[]).is_err());
        }
    }

    #[test]
    fn oversized_extent_is_rejected_before_reading() {
        // dimension que miente (A1) con una celda en XFD1048576
        let err = parse(
            include_bytes!("../../tests/fixtures/sheet_huge_ref.xlsx"),
            SheetKind::Xlsx,
            &Limits::default(),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::Limit);
        // sin <dimension>: la celda sola basta
        let err = parse(
            include_bytes!("../../tests/fixtures/sheet_no_dimension.xlsx"),
            SheetKind::Xlsx,
            &Limits::default(),
        )
        .unwrap_err();
        assert_eq!(err.code, Code::Limit);
    }

    #[test]
    fn sheet_names_are_cleaned_like_finalize() {
        let doc = parse(
            include_bytes!("../../tests/fixtures/sheet_messy_name.xlsx"),
            SheetKind::Xlsx,
            &Limits::default(),
        )
        .unwrap();
        assert_eq!(doc.sheets, ["Datos 2"]);
        assert!(matches!(&doc.nodes[0].block, Block::Heading { text, .. } if text == "Datos 2"));
    }

    #[test]
    fn garbage_is_parse_error() {
        let err = parse(b"no soy un libro", SheetKind::Xlsx, &Limits::default()).unwrap_err();
        assert_eq!(err.code, Code::Parse);
    }
}
