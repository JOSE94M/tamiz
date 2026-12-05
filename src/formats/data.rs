//! CSV/TSV y JSON como tablas o listas.

use crate::doc::{Block, Doc, Node};
use crate::error::{Res, TzError};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Límites de tabla JSON: por encima se devuelve el JSON compacto como código (evita matrices enormes).
const MAX_TABLE_COLS: usize = 2_000;
const MAX_TABLE_CELLS: usize = 2_000_000;

/// CSV o TSV (`delim`). Sin tratamiento de cabecera: la primera fila va como cualquier otra.
pub fn csv(text: &str, delim: u8) -> Res<Doc> {
    let (format, mime) = if delim == b',' {
        ("csv", "text/csv")
    } else {
        ("tsv", "text/tab-separated-values")
    };
    let mut doc = Doc::new(format, mime);
    let delim = if delim == b',' {
        sniff_delim(text)
    } else {
        delim
    };
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delim)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| TzError::parse(format!("csv: {e}")))?;
        rows.push(rec.iter().map(str::to_string).collect::<Vec<_>>());
    }
    if !rows.is_empty() {
        doc.nodes.push(Node::new(Block::Table { name: None, rows }));
    }
    Ok(doc)
}

/// CSV exportado con Excel en español usa ';'. Gana el separador más frecuente fuera de comillas
/// en la primera línea no vacía; en empate manda ','.
fn sniff_delim(text: &str) -> u8 {
    let Some(line) = text.lines().find(|l| !l.trim().is_empty()) else {
        return b',';
    };
    let (mut comma, mut semi, mut tab) = (0usize, 0usize, 0usize);
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => comma += 1,
            ';' if !quoted => semi += 1,
            '\t' if !quoted => tab += 1,
            _ => {}
        }
    }
    let mut best = (comma, b',');
    if semi > best.0 {
        best = (semi, b';');
    }
    if tab > best.0 {
        best = (tab, b'\t');
    }
    best.1
}

/// JSON: array de objetos → tabla; array de escalares → lista; resto → código JSON compacto.
pub fn json(text: &str) -> Res<Doc> {
    let mut doc = Doc::new("json", "application/json");
    let value: Value =
        serde_json::from_str(text).map_err(|e| TzError::parse(format!("json: {e}")))?;
    let block = match &value {
        Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => {
            table_block(items).unwrap_or_else(|| code_block(&value))
        }
        Value::Array(items)
            if !items.is_empty() && items.iter().all(|v| !v.is_object() && !v.is_array()) =>
        {
            Block::List {
                ordered: false,
                items: items.iter().map(cell).collect(),
            }
        }
        _ => code_block(&value),
    };
    doc.nodes.push(Node::new(block));
    Ok(doc)
}

fn code_block(v: &Value) -> Block {
    Block::Code {
        lang: Some("json".into()),
        text: v.to_string(),
    }
}

/// Cabecera = unión de claves en orden de primera aparición; una fila por objeto.
/// `None` si la tabla excede `MAX_TABLE_COLS` o `MAX_TABLE_CELLS`.
fn table_block(items: &[Value]) -> Option<Block> {
    let objs: Vec<&Map<String, Value>> = items.iter().filter_map(Value::as_object).collect();
    let mut header: Vec<&str> = Vec::new();
    let mut pos: HashMap<&str, usize> = HashMap::new();
    for o in &objs {
        for k in o.keys() {
            if !pos.contains_key(k.as_str()) {
                pos.insert(k.as_str(), header.len());
                header.push(k.as_str());
            }
        }
        if header.len() > MAX_TABLE_COLS {
            return None;
        }
    }
    if header.len().saturating_mul(objs.len()) > MAX_TABLE_CELLS {
        return None;
    }
    let mut rows = vec![
        header
            .iter()
            .map(|h| h.to_string())
            .collect::<Vec<String>>(),
    ];
    for o in &objs {
        let mut row = vec![String::new(); header.len()];
        for (k, v) in o.iter() {
            if let Some(&p) = pos.get(k.as_str()) {
                row[p] = cell(v);
            }
        }
        rows.push(row);
    }
    Some(Block::Table { name: None, rows })
}

/// Texto de una celda: cadenas tal cual, null vacío, anidados como JSON compacto.
fn cell(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Code;

    fn blocks(d: &Doc) -> Vec<Block> {
        d.nodes.iter().map(|n| n.block.clone()).collect()
    }

    #[test]
    fn csv_keeps_all_rows_and_quotes() {
        let d = csv("nombre,nota\n\"Ana, M\",7\nLuis,\n", b',').unwrap();
        assert_eq!(d.format, "csv");
        assert_eq!(d.mime, "text/csv");
        assert_eq!(
            blocks(&d),
            [Block::Table {
                name: None,
                rows: vec![
                    vec!["nombre".into(), "nota".into()],
                    vec!["Ana, M".into(), "7".into()],
                    vec!["Luis".into(), String::new()]
                ],
            }]
        );
    }

    #[test]
    fn csv_flexible_row_lengths() {
        let d = csv("a\tb\tc\n1\n", b'\t').unwrap();
        assert_eq!(d.format, "tsv");
        assert_eq!(d.mime, "text/tab-separated-values");
        let Block::Table { rows, .. } = &d.nodes[0].block else {
            panic!()
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1], ["1"]);
    }

    #[test]
    fn json_array_of_objects_is_table_with_union_header() {
        let d = json(r#"[{"id":1,"name":"a"},{"name":"b","tags":["x","y"],"ok":true,"z":null}]"#)
            .unwrap();
        assert_eq!(d.format, "json");
        assert_eq!(d.mime, "application/json");
        assert_eq!(
            blocks(&d),
            [Block::Table {
                name: None,
                rows: vec![
                    ["id", "name", "tags", "ok", "z"].map(String::from).to_vec(),
                    vec![
                        "1".into(),
                        "a".into(),
                        String::new(),
                        String::new(),
                        String::new()
                    ],
                    vec![
                        String::new(),
                        "b".into(),
                        r#"["x","y"]"#.into(),
                        "true".into(),
                        String::new()
                    ],
                ],
            }]
        );
    }

    #[test]
    fn json_array_of_scalars_is_list() {
        let d = json(r#"["uno", 2, null, false]"#).unwrap();
        assert_eq!(
            blocks(&d),
            [Block::List {
                ordered: false,
                items: vec!["uno".into(), "2".into(), String::new(), "false".into()]
            }]
        );
    }

    #[test]
    fn json_other_shapes_are_compact_code() {
        let d = json("{ \"a\" : [1, 2] }").unwrap();
        assert_eq!(
            blocks(&d),
            [Block::Code {
                lang: Some("json".into()),
                text: r#"{"a":[1,2]}"#.into()
            }]
        );
        let mixed = json(r#"[{"a":1}, 2]"#).unwrap();
        assert_eq!(
            blocks(&mixed),
            [Block::Code {
                lang: Some("json".into()),
                text: r#"[{"a":1},2]"#.into()
            }]
        );
    }

    #[test]
    fn csv_sniffs_semicolon_and_ignores_quoted_separators() {
        let d = csv("a;b;c\n1;2;3\n", b',').unwrap();
        assert_eq!(d.format, "csv");
        let Block::Table { rows, .. } = &d.nodes[0].block else {
            panic!()
        };
        let want: Vec<Vec<String>> = vec![
            vec!["a".into(), "b".into(), "c".into()],
            vec!["1".into(), "2".into(), "3".into()],
        ];
        assert_eq!(rows, &want);
        // ',' fuera de comillas gana; el ';' dentro de comillas no cuenta; empate -> ','.
        assert_eq!(sniff_delim("\"x;y\",z,w\n"), b',');
        assert_eq!(sniff_delim("a,b;c\n"), b',');
        assert_eq!(sniff_delim("a\tb\tc;d\n"), b'\t');
    }

    #[test]
    fn json_wide_table_falls_back_to_code() {
        // 1100 columnas x 2000 objetos = 2.2M celdas: sobre el presupuesto.
        let wide: Vec<String> = (0..1100).map(|i| format!("\"k{i}\":1")).collect();
        let mut items = vec![format!("{{{}}}", wide.join(","))];
        items.extend((0..1999).map(|_| "{}".to_string()));
        let d = json(&format!("[{}]", items.join(","))).unwrap();
        assert!(matches!(&d.nodes[0].block, Block::Code { lang: Some(l), .. } if l == "json"));
    }

    #[test]
    fn json_many_distinct_keys_falls_back_to_code() {
        let objs: Vec<String> = (0..20_000).map(|i| format!("{{\"k{i}\":1}}")).collect();
        let d = json(&format!("[{}]", objs.join(","))).unwrap();
        assert!(matches!(&d.nodes[0].block, Block::Code { lang: Some(l), .. } if l == "json"));
    }

    #[test]
    fn json_invalid_is_parse_error() {
        assert_eq!(json("{ no es json").unwrap_err().code, Code::Parse);
    }
}
