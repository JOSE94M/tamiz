//! Serialización del AST: md, csv, json, yaml, xml y elección `auto` (HU-03).

use crate::doc::{Block, Node};
use crate::error::{Code, Res, TzError};
use crate::tokens;
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Fmt {
    Auto,
    Md,
    Csv,
    Json,
    Yaml,
    Xml,
}

impl Fmt {
    pub fn name(self) -> &'static str {
        match self {
            Fmt::Auto => "auto",
            Fmt::Md => "md",
            Fmt::Csv => "csv",
            Fmt::Json => "json",
            Fmt::Yaml => "yaml",
            Fmt::Xml => "xml",
        }
    }
}

/// Coste en tokens de cada nodo renderizado en Markdown (base de outline,
/// probe y la regla tabular).
pub fn node_tokens(nodes: &[Node]) -> Vec<usize> {
    nodes.iter().map(|n| tokens::count(&md_block(n))).collect()
}

/// Regla tabular: una única tabla que pesa >= 70 % y tiene celdas con
/// objetos/arrays anidados -> JSON. Una tabla sin nada más que su propio
/// nombre como título (una hoja) -> CSV, que no puede representar el texto
/// que la rodea. Resto -> Markdown.
pub fn choose_auto(nodes: &[Node], tok: &[usize]) -> Fmt {
    let total: usize = tok.iter().sum();
    let tables: Vec<usize> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n.block, Block::Table { .. }))
        .map(|(i, _)| i)
        .collect();
    if tables.len() != 1 || total == 0 {
        return Fmt::Md;
    }
    let i = tables[0];
    if tok[i] * 10 < total * 7 {
        return Fmt::Md;
    }
    let Block::Table { name, rows } = &nodes[i].block else {
        unreachable!("filtered above")
    };
    if rows.iter().flatten().any(|c| nested_json(c).is_some()) {
        return Fmt::Json;
    }
    let only_table = nodes.iter().enumerate().all(|(j, n)| {
        j == i || matches!(&n.block, Block::Heading { text, .. } if Some(text) == name.as_ref())
    });
    if only_table { Fmt::Csv } else { Fmt::Md }
}

pub fn render(nodes: &[Node], fmt: Fmt) -> Res<String> {
    match fmt {
        Fmt::Auto => {
            let tok = node_tokens(nodes);
            render(nodes, choose_auto(nodes, &tok))
        }
        Fmt::Md => {
            let mut s = nodes.iter().map(md_block).collect::<Vec<_>>().join("\n\n");
            s.push('\n');
            Ok(s)
        }
        Fmt::Csv => {
            let t: Vec<&Vec<Vec<String>>> = nodes
                .iter()
                .filter_map(|n| match &n.block {
                    Block::Table { rows, .. } => Some(rows),
                    _ => None,
                })
                .collect();
            match t.len() {
                1 => Ok(csv_rows(t[0])),
                0 => Err(TzError::new(
                    Code::Args,
                    "selection contains no tables",
                    "use --format md or --format auto",
                )),
                k => Err(TzError::new(
                    Code::Args,
                    format!("selection contains {k} tables; csv holds one"),
                    format!("add --table N with N in 0..{k}, or use --format md"),
                )),
            }
        }
        Fmt::Json => Ok(format!(
            "{}\n",
            serde_json::to_string(&to_value(nodes)).expect("Value serializes")
        )),
        Fmt::Yaml => {
            let mut s = String::new();
            yaml(&to_value(nodes), 0, &mut s);
            Ok(s)
        }
        Fmt::Xml => {
            let mut s = String::from("<doc>\n");
            for n in nodes {
                s.push_str(&xml_block(n));
                s.push('\n');
            }
            s.push_str("</doc>\n");
            Ok(s)
        }
    }
}

// ---------- Markdown ----------

pub fn md_block(n: &Node) -> String {
    match &n.block {
        Block::Heading { text, .. } => {
            let depth = n.sid.split('.').count().clamp(1, 6);
            format!("{} {}", "#".repeat(depth), text)
        }
        Block::Para(t) => t.clone(),
        Block::List { ordered, items } => items
            .iter()
            .enumerate()
            .map(|(i, it)| match ordered {
                Some(n) => format!("{}. {it}", *n as usize + i),
                None => format!("- {it}"),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Table { rows, .. } => {
            let csv = csv_rows(rows);
            let fence = fence(&csv);
            format!("{fence}csv\n{csv}{fence}")
        }
        Block::Code { lang, text } => {
            let fence = fence(text);
            format!(
                "{fence}{}\n{}\n{fence}",
                lang.as_deref().unwrap_or(""),
                text
            )
        }
    }
}

/// Valla más larga que cualquier racha de ` del contenido.
fn fence(text: &str) -> String {
    let run = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(run.max(2) + 1)
}

// ---------- CSV ----------

pub fn csv_rows(rows: &[Vec<String>]) -> String {
    let mut s = String::new();
    for r in rows {
        let line: Vec<String> = r.iter().map(|c| csv_cell(c)).collect();
        s.push_str(&line.join(","));
        s.push('\n');
    }
    s
}

fn csv_cell(c: &str) -> String {
    if c.contains([',', '"', '\n', '\r']) || c.starts_with(' ') || c.ends_with(' ') {
        format!("\"{}\"", c.replace('"', "\"\""))
    } else {
        c.to_owned()
    }
}

// ---------- JSON / YAML ----------

fn nested_json(c: &str) -> Option<Value> {
    let t = c.trim_start();
    if !(t.starts_with('{') || t.starts_with('[')) {
        return None;
    }
    serde_json::from_str::<Value>(c)
        .ok()
        .filter(|v| v.is_object() || v.is_array())
}

fn cell_value(c: &str) -> Value {
    nested_json(c).unwrap_or_else(|| Value::String(c.to_owned()))
}

/// Filas como objetos si la cabecera es válida (no vacía y sin duplicados);
/// si no, como arrays.
pub fn rows_value(rows: &[Vec<String>]) -> Value {
    let header_ok = rows.len() > 1 && {
        let h = &rows[0];
        let mut seen = std::collections::HashSet::new();
        h.iter().all(|c| !c.is_empty() && seen.insert(c.as_str()))
    };
    if header_ok {
        let h = &rows[0];
        Value::Array(
            rows[1..]
                .iter()
                .map(|r| {
                    Value::Object(
                        h.iter()
                            .zip(r)
                            .filter(|(_, v)| !v.is_empty())
                            .map(|(k, v)| (k.clone(), cell_value(v)))
                            .collect::<Map<_, _>>(),
                    )
                })
                .collect(),
        )
    } else {
        Value::Array(
            rows.iter()
                .map(|r| Value::Array(r.iter().map(|c| cell_value(c)).collect()))
                .collect(),
        )
    }
}

fn block_value(n: &Node) -> Value {
    match &n.block {
        Block::Heading { text, .. } => json!({"h": text, "id": n.sid}),
        Block::Para(t) => json!({"p": t}),
        Block::List {
            ordered: Some(1),
            items,
        } => json!({"ol": items}),
        Block::List {
            ordered: Some(n),
            items,
        } => json!({"ol": items, "start": n}),
        Block::List {
            ordered: None,
            items,
        } => json!({"ul": items}),
        Block::Table { name, rows } => {
            let mut m = Map::new();
            if let Some(nm) = name {
                m.insert("name".into(), json!(nm));
            }
            m.insert("table".into(), rows_value(rows));
            Value::Object(m)
        }
        Block::Code { lang, text } => match lang {
            Some(l) => json!({"code": text, "lang": l}),
            None => json!({"code": text}),
        },
    }
}

/// Una sola tabla -> directamente sus filas; si no, lista de bloques.
pub fn to_value(nodes: &[Node]) -> Value {
    if let [
        Node {
            block: Block::Table { rows, .. },
            ..
        },
    ] = nodes
    {
        return rows_value(rows);
    }
    Value::Array(nodes.iter().map(block_value).collect())
}

fn yaml_scalar(v: &Value) -> String {
    match v {
        Value::String(s) => {
            let plain = !s.is_empty()
                && s.trim() == s
                && !s.starts_with([
                    '-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'',
                    '"', '%', '@', '`',
                ])
                && !s.contains(": ")
                && !s.contains(" #")
                && !s.ends_with(':')
                && !s.contains(['\n', '\r', '\t'])
                && !matches!(
                    s.to_ascii_lowercase().as_str(),
                    "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "~"
                )
                && s.parse::<f64>().is_err()
                && !s.chars().next().is_some_and(|c| c.is_ascii_digit());
            if plain {
                s.clone()
            } else {
                serde_json::to_string(s).unwrap_or_default()
            }
        }
        Value::Array(a) if a.is_empty() => "[]".into(),
        Value::Object(o) if o.is_empty() => "{}".into(),
        other => other.to_string(),
    }
}

fn is_container(v: &Value) -> bool {
    matches!(v, Value::Array(a) if !a.is_empty()) || matches!(v, Value::Object(o) if !o.is_empty())
}

fn yaml(v: &Value, ind: usize, out: &mut String) {
    let pad = "  ".repeat(ind);
    match v {
        Value::Array(a) if !a.is_empty() => {
            for item in a {
                out.push_str(&pad);
                out.push_str("- ");
                match item {
                    Value::Object(o) if !o.is_empty() => yaml_map(o, ind + 1, out, true),
                    x if is_container(x) => {
                        out.push('\n');
                        yaml(x, ind + 1, out);
                    }
                    x => {
                        out.push_str(&yaml_scalar(x));
                        out.push('\n');
                    }
                }
            }
        }
        Value::Object(o) if !o.is_empty() => yaml_map(o, ind, out, false),
        x => {
            out.push_str(&pad);
            out.push_str(&yaml_scalar(x));
            out.push('\n');
        }
    }
}

fn yaml_map(o: &Map<String, Value>, ind: usize, out: &mut String, first_inline: bool) {
    let pad = "  ".repeat(ind);
    for (i, (k, val)) in o.iter().enumerate() {
        if !(first_inline && i == 0) {
            out.push_str(&pad);
        }
        out.push_str(&yaml_scalar(&Value::String(k.clone())));
        out.push(':');
        if is_container(val) {
            out.push('\n');
            yaml(val, ind + 1, out);
        } else {
            out.push(' ');
            out.push_str(&yaml_scalar(val));
            out.push('\n');
        }
    }
}

// ---------- XML ----------

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

/// Escapado para contenido de texto: no hace falta escapar comillas.
pub fn esc_text(s: &str) -> String {
    // Una pasada y una copia: se llama con la salida entera.
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(['&', '<', '>']) {
        o.push_str(&rest[..i]);
        o.push_str(match rest.as_bytes()[i] {
            b'&' => "&amp;",
            b'<' => "&lt;",
            _ => "&gt;",
        });
        rest = &rest[i + 1..];
    }
    o.push_str(rest);
    o
}

/// Tokens de `text` tal como saldrá: dentro del sobre, ya escapado.
pub fn out_tokens(text: &str, wrapped: bool) -> usize {
    if wrapped {
        tokens::count(&esc_text(text))
    } else {
        tokens::count(text)
    }
}

fn xml_block(n: &Node) -> String {
    match &n.block {
        Block::Heading { text, .. } => format!("<h id=\"{}\">{}</h>", n.sid, esc_text(text)),
        Block::Para(t) => format!("<p>{}</p>", esc_text(t)),
        Block::List { ordered, items } => {
            let (tag, attr) = match ordered {
                Some(1) => ("ol", String::new()),
                Some(n) => ("ol", format!(" start=\"{n}\"")),
                None => ("ul", String::new()),
            };
            let li: String = items
                .iter()
                .map(|i| format!("<li>{}</li>", esc_text(i)))
                .collect();
            format!("<{tag}{attr}>{li}</{tag}>")
        }
        Block::Table { name, rows } => {
            let attr = name
                .as_ref()
                .map(|n| format!(" name=\"{}\"", esc(n)))
                .unwrap_or_default();
            let body: String = rows
                .iter()
                .map(|r| {
                    format!(
                        "<tr>{}</tr>",
                        r.iter()
                            .map(|c| format!("<td>{}</td>", esc_text(c)))
                            .collect::<String>()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            format!("<table{attr}>\n{body}\n</table>")
        }
        Block::Code { lang, text } => {
            let attr = lang
                .as_ref()
                .map(|l| format!(" lang=\"{}\"", esc(l)))
                .unwrap_or_default();
            format!("<code{attr}>{}</code>", esc_text(text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[&[&str]]) -> Node {
        Node::new(Block::Table {
            name: None,
            rows: rows
                .iter()
                .map(|r| r.iter().map(|c| c.to_string()).collect())
                .collect(),
        })
    }

    #[test]
    fn csv_escapes() {
        assert_eq!(
            csv_rows(&[vec!["a,b".into(), "x\"y".into(), "ok".into()]]),
            "\"a,b\",\"x\"\"y\",ok\n"
        );
    }

    #[test]
    fn auto_picks_csv_for_single_table() {
        let n = vec![table(&[&["k", "v"], &["a", "1"], &["b", "2"]])];
        assert_eq!(choose_auto(&n, &node_tokens(&n)), Fmt::Csv);
        let n = vec![table(&[&["k", "v"], &["a", "{\"x\":1}"]])];
        assert_eq!(choose_auto(&n, &node_tokens(&n)), Fmt::Json);
        // El nombre de la hoja no es contenido perdido; otro título, sí.
        for (title, fmt) in [("Hoja", Fmt::Csv), ("Otro", Fmt::Md)] {
            let mut t = table(&[&["k", "v"], &["a", "1"], &["b", "2"], &["c", "3"]]);
            if let Block::Table { name, .. } = &mut t.block {
                *name = Some("Hoja".into());
            }
            let h = Node::new(Block::Heading {
                level: 1,
                text: title.into(),
            });
            let n = vec![h, t];
            assert_eq!(choose_auto(&n, &node_tokens(&n)), fmt, "{title}");
        }
    }

    #[test]
    fn yaml_quotes_ambiguous() {
        let v = json!([{"k": "yes", "n": "007", "s": "plain text", "c": "a: b"}]);
        let mut s = String::new();
        yaml(&v, 0, &mut s);
        assert_eq!(
            s,
            "- k: \"yes\"\n  n: \"007\"\n  s: plain text\n  c: \"a: b\"\n"
        );
    }

    #[test]
    fn json_table_keeps_column_order() {
        let n = vec![table(&[&["z", "a"], &["1", "2"]])];
        assert_eq!(
            render(&n, Fmt::Json).unwrap(),
            "[{\"z\":\"1\",\"a\":\"2\"}]\n"
        );
    }
}
