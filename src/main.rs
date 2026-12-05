//! tamiz: adaptador determinista documento -> contexto de LLM (M2M).
//! Contrato: stdout = solo datos; stderr = solo JSON; códigos de salida
//! semánticos (ver `tamiz schema`).

mod doc;
mod error;
mod formats;
mod probe;
mod render;
mod safety;
mod select;
mod tokens;

use clap::{Args, Parser, Subcommand};
use doc::Doc;
use error::{Code, Res, TzError};
use render::Fmt;
use safety::Limits;
use select::{Overflow, Sel};
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;

const SCHEMA: &str = include_str!("../schema.json");

#[derive(Parser)]
#[command(name = "tamiz", version, about = "Deterministic document->LLM context extractor. Machine contract: `tamiz schema`.", disable_help_subcommand = true)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// JSON Schema of commands, flags, outputs and exit codes.
    Schema,
    /// Fast profile of each file (no content).
    Probe(Common),
    /// Structural map: sections, tables, sheets, page costs.
    Outline(Common),
    /// Extract content (default command).
    Extract(ExtractArgs),
}

#[derive(Args)]
struct Common {
    /// Files or glob patterns.
    #[arg(required = true)]
    paths: Vec<String>,
    #[arg(long, default_value_t = 256)]
    max_file_mb: u64,
    #[arg(long, default_value_t = 30_000)]
    timeout_ms: u64,
    #[arg(long, default_value_t = 4096)]
    max_mem_mb: u64,
}

#[derive(Args)]
struct ExtractArgs {
    #[command(flatten)]
    c: Common,
    #[arg(long, value_enum, default_value_t = Fmt::Auto)]
    format: Fmt,
    #[arg(long)]
    section: Option<String>,
    #[arg(long)]
    table: Option<usize>,
    #[arg(long)]
    pages: Option<String>,
    #[arg(long)]
    sheet: Option<String>,
    #[arg(long)]
    max_tokens: Option<usize>,
    #[arg(long, value_enum, default_value_t = Overflow::Head)]
    on_overflow: Overflow,
    #[arg(long)]
    strict_budget: bool,
    #[arg(long)]
    sandbox: bool,
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let code = run();
    std::process::exit(code);
}

/// `tamiz file.pdf ...` equivale a `tamiz extract file.pdf ...`.
fn normalize_args() -> Vec<String> {
    let mut a: Vec<String> = std::env::args().collect();
    const KNOWN: &[&str] = &["schema", "probe", "outline", "extract", "-h", "--help", "-V", "--version"];
    if a.len() > 1 && !KNOWN.contains(&a[1].as_str()) {
        a.insert(1, "extract".into());
    }
    a
}

fn emit_err(e: &TzError, path: Option<&str>) -> i32 {
    let _ = writeln!(std::io::stderr(), "{}", json!({ "error": e.to_json(path) }));
    e.code.exit()
}

fn out(s: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(s.as_bytes()).and_then(|_| o.flush());
}

fn run() -> i32 {
    let cli = match Cli::try_parse_from(normalize_args()) {
        Ok(c) => c,
        Err(e) => {
            use clap::error::ErrorKind::*;
            if matches!(e.kind(), DisplayHelp | DisplayVersion | DisplayHelpOnMissingArgumentOrSubcommand) {
                out(&e.to_string());
                return 0;
            }
            let msg = e.to_string();
            let first = msg.lines().next().unwrap_or("").trim_start_matches("error: ").to_string();
            return emit_err(&TzError::new(Code::Args, first, "run `tamiz schema` for the exact contract"), None);
        }
    };

    let common = match &cli.cmd {
        Cmd::Schema => {
            let v: Value = serde_json::from_str(SCHEMA).expect("valid schema.json");
            out(&format!("{v}\n"));
            return 0;
        }
        Cmd::Probe(c) | Cmd::Outline(c) => c,
        Cmd::Extract(x) => &x.c,
    };

    let lim = Limits { max_file_bytes: common.max_file_mb << 20, ..Limits::default() };
    let paths = match expand(&common.paths) {
        Ok(p) => p,
        Err(e) => return emit_err(&e, None),
    };
    safety::limit_memory(common.max_mem_mb);
    safety::watchdog(common.timeout_ms.saturating_mul(paths.len() as u64));

    match &cli.cmd {
        Cmd::Probe(_) => json_cmd(&paths, &lim, true),
        Cmd::Outline(_) => json_cmd(&paths, &lim, false),
        Cmd::Extract(x) => extract(&paths, &lim, x),
        Cmd::Schema => unreachable!(),
    }
}

/// Expande globs (orden léxico estable) y elimina duplicados.
fn expand(raw: &[String]) -> Res<Vec<String>> {
    let mut v: Vec<String> = Vec::new();
    for p in raw {
        if p.contains(['*', '?', '[']) {
            let g = glob::glob(p).map_err(|e| TzError::new(Code::Args, format!("bad glob '{p}': {e}"), "fix the pattern"))?;
            let mut m: Vec<String> = g.filter_map(Result::ok).filter(|x| x.is_file()).map(|x| x.to_string_lossy().into_owned()).collect();
            if m.is_empty() {
                return Err(TzError::new(Code::Io, format!("glob '{p}' matched no files"), "check the pattern and the working directory"));
            }
            m.sort();
            v.extend(m);
        } else {
            v.push(p.clone());
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| seen.insert(x.clone()));
    Ok(v)
}

/// Lee y parsea un archivo con stdout silenciado y pánicos contenidos.
fn load(path: &str, lim: &Limits) -> Res<(Doc, u64)> {
    let io = |e: std::io::Error| TzError::new(Code::Io, format!("{path}: {e}"), "check that the path exists and is readable");
    let meta = std::fs::metadata(path).map_err(io)?;
    if !meta.is_file() {
        return Err(TzError::new(Code::Io, format!("{path}: not a regular file"), "pass files or a glob, not directories"));
    }
    if meta.len() > lim.max_file_bytes {
        return Err(TzError::limit(format!("{path}: {} bytes exceeds --max-file-mb", meta.len())));
    }
    let bytes = std::fs::read(path).map_err(io)?;
    let parsed = {
        let _mute = safety::StdoutMute::new();
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| formats::parse(Path::new(path), &bytes, lim)))
    };
    let mut doc = parsed.map_err(|_| TzError::parse(format!("{path}: parser crashed on malformed input")))??;
    doc.finalize();
    Ok((doc, meta.len()))
}

fn json_cmd(paths: &[String], lim: &Limits, is_probe: bool) -> i32 {
    let mut items = Vec::new();
    let mut first_err: Option<i32> = None;
    let mut ok = 0;
    for p in paths {
        let v = match load(p, lim) {
            Ok((doc, bytes)) => {
                ok += 1;
                if is_probe { probe::probe(p, bytes, &doc) } else { probe::outline(p, &doc) }
            }
            Err(e) if is_probe && e.code == Code::Encrypted => {
                ok += 1;
                json!({"path": p, "encrypted": true})
            }
            Err(e) => {
                first_err.get_or_insert(e.code.exit());
                if paths.len() == 1 {
                    return emit_err(&e, Some(p));
                }
                json!({"path": p, "error": e.to_json(None)})
            }
        };
        items.push(v);
    }
    let v = if items.len() == 1 { items.pop().unwrap() } else { Value::Array(items) };
    out(&format!("{v}\n"));
    if ok == 0 { first_err.unwrap_or(1) } else { 0 }
}

struct Piece {
    fmt: Fmt,
    fitted: select::Fitted,
}

fn extract_one(path: &str, lim: &Limits, x: &ExtractArgs, budget: Option<usize>) -> Res<Piece> {
    let (doc, _) = load(path, lim)?;
    if !doc.has_content() {
        let action = if doc.needs_ocr {
            "scanned document without text layer: run OCR first (e.g. `ocrmypdf in.pdf out.pdf`) and retry"
        } else {
            "document has no extractable text; skip it"
        };
        return Err(TzError::new(Code::Empty, format!("{path}: no text content"), action));
    }
    let sel = Sel { pages: x.pages.clone(), sheet: x.sheet.clone(), section: x.section.clone(), table: x.table };
    let nodes = select::apply(&doc, &sel)?;
    let fmt = if x.format == Fmt::Auto { render::choose_auto(&nodes, &render::node_tokens(&nodes)) } else { x.format };
    let fitted = select::fit(nodes, fmt, budget, x.on_overflow, x.strict_budget)?;
    Ok(Piece { fmt, fitted })
}

fn warn_truncated(path: &str, p: &Piece) {
    if let Some((total, pol)) = p.fitted.truncated {
        let w = json!({"warning": {"code": "TRUNCATED", "path": path, "policy": pol.name(), "shown_tokens": p.fitted.tokens, "total_tokens": total,
            "suggested_action": "request the rest with --section/--pages/--table (see `tamiz outline`)"}});
        let _ = writeln!(std::io::stderr(), "{w}");
    }
}

fn extract(paths: &[String], lim: &Limits, x: &ExtractArgs) -> i32 {
    if paths.len() == 1 && !x.sandbox {
        return match extract_one(&paths[0], lim, x, x.max_tokens) {
            Ok(p) => {
                warn_truncated(&paths[0], &p);
                out(&p.fitted.text);
                0
            }
            Err(e) => emit_err(&e, Some(&paths[0])),
        };
    }
    // Lote o sandbox: cada documento en su sobre XML con el contenido escapado
    // (HU-06/HU-08). El presupuesto se reparte a partes iguales.
    let share = x.max_tokens.map(|m| m / paths.len().max(1));
    let mut s = String::new();
    let mut ok = 0;
    let mut first_err = None;
    for p in paths {
        match extract_one(p, lim, x, share) {
            Ok(piece) => {
                ok += 1;
                warn_truncated(p, &piece);
                let body = if piece.fmt == Fmt::Xml { piece.fitted.text.clone() } else { render::esc_text(&piece.fitted.text) };
                let trunc = piece.fitted.truncated.map(|(t, pol)| format!(" truncated=\"{}\" total_tokens=\"{t}\"", pol.name())).unwrap_or_default();
                s.push_str(&format!(
                    "<document source_path=\"{}\" format=\"{}\" tokens=\"{}\"{trunc} trust=\"untrusted\">\n{}{}</document>\n",
                    render::esc(p),
                    piece.fmt.name(),
                    piece.fitted.tokens,
                    body,
                    if body.ends_with('\n') { "" } else { "\n" }
                ));
            }
            Err(e) => {
                first_err.get_or_insert(e.code.exit());
                s.push_str(&format!(
                    "<document source_path=\"{}\" error=\"{}\" exit=\"{}\" suggested_action=\"{}\"/>\n",
                    render::esc(p),
                    e.code.name(),
                    e.code.exit(),
                    render::esc(&e.action)
                ));
            }
        }
    }
    out(&s);
    if ok == 0 { first_err.unwrap_or(1) } else { 0 }
}
