//! CSV/TSV y JSON como tablas o listas.

use crate::doc::{Block, Doc, Node};
use crate::error::{Res, TzError};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// CSV o TSV (`delim`). Sin tratamiento de cabecera: la primera fila va como cualquier otra.
pub fn csv(text: &str, delim: u8) -> Res<Doc> {
    let (format, mime) = if delim == b',' { ("csv", "text/csv") } else { ("tsv", "text/tab-separated-values") };
    let mut doc = Doc::new(format, mime);
    let mut rdr = csv::ReaderBuilder::new().delimiter(delim).has_headers(false).flexible(true).from_reader(text.as_bytes());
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

/// JSON: array de objetos → tabla; array de escalares → lista; resto → código JSON compacto.
pub fn json(text: &str) -> Res<Doc> {
    let mut doc = Doc::new("json", "application/json");
    let value: Value = serde_json::from_str(text).map_err(|e| TzError::parse(format!("json: {e}")))?;
    let block = match &value {
        Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => table_block(items),
        Value::Array(items) if !items.is_empty() && items.iter().all(|v| !v.is_object() && !v.is_array()) => {
            Block::List { ordered: false, items: items.iter().map(cell).collect() }
        }
        _ => Block::Code { lang: Some("json".into()), text: value.to_string() },
    };
    doc.nodes.push(Node::new(block));
    Ok(doc)
}

/// Cabecera = unión de claves en orden de primera aparición; una fila por objeto.
fn table_block(items: &[Value]) -> Block {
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
    }
    let mut rows = vec![header.iter().map(|h| h.to_string()).collect::<Vec<String>>()];
    for o in &objs {
        let mut row = vec![String::new(); header.len()];
        for (k, v) in o.iter() {
            if let Some(&p) = pos.get(k.as_str()) {
                row[p] = cell(v);
            }
        }
        rows.push(row);
    }
    Block::Table { name: None, rows }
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
                rows: vec![vec!["nombre".into(), "nota".into()], vec!["Ana, M".into(), "7".into()], vec!["Luis".into(), String::new()]],
            }]
        );
    }

    #[test]
    fn csv_flexible_row_lengths() {
        let d = csv("a\tb\tc\n1\n", b'\t').unwrap();
        assert_eq!(d.format, "tsv");
        assert_eq!(d.mime, "text/tab-separated-values");
        let Block::Table { rows, .. } = &d.nodes[0].block else { panic!() };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1], ["1"]);
    }

    #[test]
    fn json_array_of_objects_is_table_with_union_header() {
        let d = json(r#"[{"id":1,"name":"a"},{"name":"b","tags":["x","y"],"ok":true,"z":null}]"#).unwrap();
        assert_eq!(d.format, "json");
        assert_eq!(d.mime, "application/json");
        assert_eq!(
            blocks(&d),
            [Block::Table {
                name: None,
                rows: vec![
                    ["id", "name", "tags", "ok", "z"].map(String::from).to_vec(),
                    vec!["1".into(), "a".into(), String::new(), String::new(), String::new()],
                    vec![String::new(), "b".into(), r#"["x","y"]"#.into(), "true".into(), String::new()],
                ],
            }]
        );
    }

    #[test]
    fn json_array_of_scalars_is_list() {
        let d = json(r#"["uno", 2, null, false]"#).unwrap();
        assert_eq!(blocks(&d), [Block::List { ordered: false, items: vec!["uno".into(), "2".into(), String::new(), "false".into()] }]);
    }

    #[test]
    fn json_other_shapes_are_compact_code() {
        let d = json("{ \"a\" : [1, 2] }").unwrap();
        assert_eq!(blocks(&d), [Block::Code { lang: Some("json".into()), text: r#"{"a":[1,2]}"#.into() }]);
        let mixed = json(r#"[{"a":1}, 2]"#).unwrap();
        assert_eq!(blocks(&mixed), [Block::Code { lang: Some("json".into()), text: r#"[{"a":1},2]"#.into() }]);
    }

    #[test]
    fn json_invalid_is_parse_error() {
        assert_eq!(json("{ no es json").unwrap_err().code, Code::Parse);
    }
}
