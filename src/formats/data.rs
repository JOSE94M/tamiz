//! CSV/TSV y JSON como tablas o listas.

use crate::doc::{Block, Doc, Node};
use crate::error::{Res, TzError};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::rc::Rc;

/// Límites de tabla JSON: por encima se devuelve el JSON compacto como código (evita matrices enormes).
const MAX_TABLE_COLS: usize = 2_000;
const MAX_TABLE_CELLS: usize = 2_000_000;
const MAX_SCHEMA_STRING_BYTES: usize = 16 * 1024;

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
                ordered: None,
                items: items.iter().map(cell).collect(),
            }
        }
        _ => code_block(&value),
    };
    doc.nodes.push(Node::new(block));
    Ok(doc)
}

/// JSON de esquema: consume el flujo entero, pero solo conserva `sample`
/// elementos por forma de array. La profundidad está limitada antes de
/// descender, evitando recursión hostil.
pub fn json_schema<R: Read>(reader: R, sample: usize) -> Res<(Doc, crate::risk::Risk)> {
    let input = std::io::BufReader::with_capacity(64 * 1024, reader);
    let mut de = serde_json::Deserializer::from_reader(input);
    de.disable_recursion_limit();
    let scanner = Rc::new(RefCell::new(crate::risk::StreamScanner::new()));
    let mut value = SchemaSeed {
        depth: 0,
        sample,
        scanner: scanner.clone(),
    }
    .deserialize(&mut de)
    .map_err(|e| {
        if e.to_string().contains("TAMIZ_DEPTH_LIMIT") {
            TzError::limit("JSON nesting exceeds the schema depth limit (128)")
        } else if e.is_eof() && e.line() == 1 && e.column() == 0 {
            TzError::new(
                crate::error::Code::Empty,
                "JSON input is empty",
                "pass a non-empty JSON document",
            )
        } else {
            TzError::parse(format!("json: {e}"))
        }
    })?;
    de.end().map_err(|e| TzError::parse(format!("json: {e}")))?;
    let mut doc = Doc::new("json", "application/json");
    if sample == 0 {
        schema_types(&mut value);
    }
    doc.nodes.push(Node::new(code_block(&value)));
    let risk = Rc::try_unwrap(scanner)
        .ok()
        .expect("schema scanner is no longer borrowed")
        .into_inner()
        .finish();
    Ok((doc, risk))
}

use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use std::fmt;

struct SchemaSeed {
    depth: usize,
    sample: usize,
    scanner: Rc<RefCell<crate::risk::StreamScanner>>,
}

impl<'de> DeserializeSeed<'de> for SchemaSeed {
    type Value = Value;
    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        if self.depth > 128 {
            return Err(serde::de::Error::custom("TAMIZ_DEPTH_LIMIT"));
        }
        deserializer.deserialize_any(SchemaVisitor(self))
    }
}

struct SchemaVisitor(SchemaSeed);
impl<'de> Visitor<'de> for SchemaVisitor {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Value, E> {
        self.0.scanner.borrow_mut().push(v);
        Ok(Value::String(schema_sample_string(v)))
    }
    fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Value, E> {
        self.0.scanner.borrow_mut().push(&v);
        Ok(Value::String(schema_sample_string(&v)))
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_none<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut kept = Vec::new();
        let mut omitted = 0usize;
        while let Some(value) = seq.next_element_seed(SchemaSeed {
            depth: self.0.depth + 1,
            sample: self.0.sample,
            scanner: self.0.scanner.clone(),
        })? {
            let retain = kept.len() < self.0.sample.max(1)
                || kept.len() < self.0.sample.saturating_add(32)
                    && !kept.iter().any(|item| same_shape(item, &value));
            if retain {
                kept.push(value);
            } else {
                omitted = omitted.saturating_add(1);
            }
        }
        if omitted > 0 && self.0.sample != 0 {
            kept.push(Value::String(format!("... (+{omitted} items omitted)")));
        }
        Ok(Value::Array(kept))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut out = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            self.0.scanner.borrow_mut().push(&key);
            let value = map.next_value_seed(SchemaSeed {
                depth: self.0.depth + 1,
                sample: self.0.sample,
                scanner: self.0.scanner.clone(),
            })?;
            out.insert(key, value);
        }
        Ok(Value::Object(out))
    }
}

// Tras el análisis íntegro y el muestreo por forma. También cubre escalares en la raíz.
fn schema_types(value: &mut Value) {
    match value {
        Value::Object(map) => map.values_mut().for_each(schema_types),
        Value::Array(items) => items.iter_mut().for_each(schema_types),
        Value::String(_) => *value = "string".into(),
        Value::Number(_) => *value = "number".into(),
        Value::Bool(_) => *value = "boolean".into(),
        Value::Null => *value = "null".into(),
    }
}

fn schema_sample_string(value: &str) -> String {
    if value.len() <= MAX_SCHEMA_STRING_BYTES {
        return value.to_owned();
    }
    let mut end = MAX_SCHEMA_STRING_BYTES;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… <{} bytes omitted>", &value[..end], value.len() - end)
}

fn same_shape(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.keys().all(|k| b.contains_key(k))
        }
        (Value::Array(_), Value::Array(_))
        | (Value::String(_), Value::String(_))
        | (Value::Bool(_), Value::Bool(_))
        | (Value::Null, Value::Null) => true,
        (Value::Number(a), Value::Number(b)) => {
            (a.is_i64() || a.is_u64()) == (b.is_i64() || b.is_u64())
        }
        _ => false,
    }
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
    fn schema_samples_cap_long_string_values() {
        let value = "x".repeat(MAX_SCHEMA_STRING_BYTES + 1024);
        let sample = schema_sample_string(&value);
        assert!(sample.len() < MAX_SCHEMA_STRING_BYTES + 64);
        assert!(sample.contains("bytes omitted"));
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
                ordered: None,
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
