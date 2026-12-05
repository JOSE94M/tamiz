//! Perfil anatómico (HU-02) y mapa estructural (outline) en JSON compacto.

use crate::doc::{Block, Doc};
use crate::render::{self, Fmt};
use serde_json::{json, Value};

fn depth(sid: &str) -> usize {
    sid.split('.').count()
}

/// [id, título, tokens de la sección completa, (página)] por encabezado.
fn sections(doc: &Doc, tok: &[usize], max_depth: usize, limit: usize) -> Vec<Value> {
    let n = &doc.nodes;
    let mut out = Vec::new();
    for (i, node) in n.iter().enumerate() {
        let Block::Heading { text, .. } = &node.block else { continue };
        let d = depth(&node.sid);
        if d > max_depth {
            continue;
        }
        let end = n[i + 1..].iter().position(|m| matches!(m.block, Block::Heading { .. }) && depth(&m.sid) <= d).map_or(n.len(), |p| i + 1 + p);
        let t: usize = tok[i..end].iter().sum();
        let mut v = vec![json!(node.sid), json!(text), json!(t)];
        if doc.pages > 0 {
            v.push(json!(node.page));
        }
        out.push(Value::Array(v));
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// [índice, sección, nombre, filas, columnas, tokens] por tabla.
fn tables(doc: &Doc, tok: &[usize]) -> Vec<Value> {
    let mut sec = String::new();
    let mut out = Vec::new();
    for (i, n) in doc.nodes.iter().enumerate() {
        match &n.block {
            Block::Heading { .. } => sec = n.sid.clone(),
            Block::Table { name, rows } => out.push(json!([out.len(), sec, name, rows.len(), rows.first().map_or(0, |r| r.len()), tok[i]])),
            _ => {}
        }
    }
    out
}

fn page_tokens(doc: &Doc, tok: &[usize]) -> Vec<usize> {
    let mut v = vec![0usize; doc.pages as usize];
    for (i, n) in doc.nodes.iter().enumerate() {
        if n.page >= 1 && (n.page as usize) <= v.len() {
            v[n.page as usize - 1] += tok[i];
        }
    }
    v
}

pub fn outline(path: &str, doc: &Doc) -> Value {
    let tok = render::node_tokens(&doc.nodes);
    let mut v = json!({
        "path": path,
        "format": doc.format,
        "tokens_est": tok.iter().sum::<usize>(),
        "sections": sections(doc, &tok, usize::MAX, usize::MAX),
        "tables": tables(doc, &tok),
    });
    if doc.pages > 0 {
        v["pages"] = json!(doc.pages);
        v["page_tokens"] = json!(page_tokens(doc, &tok));
    }
    if !doc.sheets.is_empty() {
        v["sheets"] = json!(doc.sheets);
    }
    v
}

pub fn probe(path: &str, bytes: u64, doc: &Doc) -> Value {
    let tok = render::node_tokens(&doc.nodes);
    let total: usize = tok.iter().sum();
    let table_tok: usize = doc.nodes.iter().zip(&tok).filter(|(n, _)| matches!(n.block, Block::Table { .. })).map(|(_, t)| t).sum();
    let ratio = |x: usize| if total == 0 { 0.0 } else { (x as f64 * 100.0 / total as f64).round() / 100.0 };
    let n_sections = doc.nodes.iter().filter(|n| matches!(n.block, Block::Heading { .. })).count();
    let n_tables = doc.nodes.iter().filter(|n| matches!(n.block, Block::Table { .. })).count();

    let next = if total == 0 {
        if doc.needs_ocr { "ocr" } else { "skip" }
    } else if total <= 4000 {
        "extract"
    } else if n_sections > 0 || n_tables > 1 {
        "outline"
    } else if doc.pages > 1 {
        "extract --pages"
    } else {
        "extract --max-tokens"
    };
    let mut v = json!({
        "path": path,
        "mime": doc.mime,
        "format": doc.format,
        "bytes": bytes,
        "tokens_est": total,
        "pages": doc.pages,
        "sections": n_sections,
        "tables": n_tables,
        "text_ratio": ratio(total - table_tok),
        "table_ratio": ratio(table_tok),
        "needs_ocr": doc.needs_ocr,
        "encrypted": false,
        "auto_format": render::choose_auto(&doc.nodes, &tok).name(),
        "next": next,
    });
    if !doc.sheets.is_empty() {
        v["sheets"] = json!(doc.sheets);
    }
    let top = sections(doc, &tok, 2, 40);
    if !top.is_empty() {
        v["outline"] = Value::Array(top);
    }
    let _ = Fmt::Md;
    v
}
