//! Selectores estructurales (HU-04) y ajuste a presupuesto de tokens (HU-05).

use crate::doc::{Block, Doc, Node, bare_title, depth, section_ends};
use crate::error::{Code, Res, TzError};
use crate::render::{self, Fmt};
use crate::search::fold;

#[derive(Default, Debug, Clone)]
pub struct Sel {
    pub pages: Option<String>,
    pub sheet: Option<String>,
    pub section: Option<String>,
    pub table: Option<usize>,
    /// Keep headings outside a page range as context for BM25 fragments.
    pub keep_heading_context: bool,
}

fn args_err(msg: impl Into<String>, action: impl Into<String>) -> TzError {
    TzError::new(Code::Args, msg, action)
}

/// "7", "10-15", "10-" (hasta el final), "-3" (desde el principio).
pub fn parse_pages(s: &str, total: u32) -> Res<(u32, u32)> {
    let bad = || {
        args_err(
            format!("invalid --pages '{s}'"),
            "use N, A-B, A- or -B with 1-based pages",
        )
    };
    let num = |x: &str| x.trim().parse::<u32>().map_err(|_| bad());
    let (a, b) = match s.split_once('-') {
        Some((a, b)) => (
            if a.trim().is_empty() { 1 } else { num(a)? },
            if b.trim().is_empty() { total } else { num(b)? },
        ),
        None => (num(s)?, num(s)?),
    };
    if a == 0 || a > b || a > total {
        return Err(args_err(
            format!("--pages {s} out of range: document has {total} pages"),
            format!("use a range within 1-{total}"),
        ));
    }
    Ok((a, b.min(total)))
}

/// Nodos de la sección que empieza en `i` (encabezado incluido).
fn section_span(nodes: &[Node], i: usize) -> &[Node] {
    let d = depth(&nodes[i].sid);
    let end = nodes[i + 1..]
        .iter()
        .position(|n| matches!(n.block, Block::Heading { .. }) && depth(&n.sid) <= d)
        .map_or(nodes.len(), |p| i + 1 + p);
    &nodes[i..end]
}

fn budget_too_small(max: usize) -> TzError {
    TzError::new(
        Code::Budget,
        format!("budget of {max} tokens cannot hold even the first unit of the selection"),
        "raise --max-tokens or narrow the selection",
    )
}

pub fn apply(doc: &Doc, sel: &Sel) -> Res<Vec<Node>> {
    let mut nodes: Vec<Node> = doc.nodes.clone();

    let pages = match &sel.pages {
        None => None,
        Some(_) if doc.pages == 0 => {
            return Err(args_err(
                format!("{} is not paginated", doc.format),
                "use --section from `tamiz outline` instead of --pages",
            ));
        }
        Some(p) => Some(parse_pages(p, doc.pages)?),
    };
    let on_pages = |n: &Node| pages.is_none_or(|(a, b)| n.page <= b && n.page_end >= a);

    if let Some(s) = &sel.sheet {
        if doc.sheets.is_empty() {
            return Err(args_err(
                format!("{} has no sheets", doc.format),
                "--sheet only applies to xlsx/xls/ods",
            ));
        }
        let Some(name) = doc
            .sheets
            .iter()
            .find(|x| *x == s.trim())
            .or_else(|| doc.sheets.iter().find(|x| fold(x) == fold(s.trim())))
        else {
            return Err(args_err(
                format!("sheet '{s}' not found"),
                format!("available sheets: {}", doc.sheets.join(", ")),
            ));
        };
        let i = nodes
            .iter()
            .position(|n| {
                matches!(&n.block, Block::Heading { text, .. } if text == name)
                    && depth(&n.sid) == 1
            })
            .ok_or_else(|| args_err(format!("sheet '{name}' is empty"), "pick another sheet"))?;
        nodes = section_span(&nodes, i).to_vec();
    }

    if let Some(s) = &sel.section {
        let s = s.trim();
        let numeric = !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.');
        let wanted = fold(s);
        let matches = |n: &Node| match &n.block {
            Block::Heading { .. } if numeric => n.sid == s,
            Block::Heading { text, .. } => fold(text).contains(&wanted),
            _ => false,
        };
        // Con --pages, la primera sección que toca esas páginas: su título
        // puede estar en una anterior.
        let found = || (0..nodes.len()).filter(|&i| matches(&nodes[i]));
        let i = found()
            .find(|&i| section_span(&nodes, i).iter().any(on_pages))
            .or_else(|| found().next())
            .ok_or_else(|| {
                args_err(
                    format!("section '{s}' not found"),
                    "list valid section ids with `tamiz outline <file>`",
                )
            })?;
        nodes = section_span(&nodes, i).to_vec();
    }

    if pages.is_some() {
        nodes.retain_mut(|n| {
            if on_pages(n) {
                true
            } else if sel.keep_heading_context && matches!(n.block, Block::Heading { .. }) {
                (n.page, n.page_end) = (0, 0);
                true
            } else {
                false
            }
        });
    }

    if let Some(t) = sel.table {
        let tables: Vec<Node> = nodes
            .into_iter()
            .filter(|n| matches!(n.block, Block::Table { .. }))
            .collect();
        if t >= tables.len() {
            let a = if tables.is_empty() {
                "selection has no tables; use `tamiz outline` to locate them".to_string()
            } else {
                format!("use --table N with N in 0..{}", tables.len())
            };
            return Err(args_err(
                format!("table {t} not found ({} tables in selection)", tables.len()),
                a,
            ));
        }
        nodes = vec![tables[t].clone()];
    }

    if nodes.is_empty() {
        return Err(args_err(
            "selection is empty",
            "check selectors against `tamiz outline <file>`",
        ));
    }
    Ok(nodes)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Overflow {
    Head,
    Sample,
    Outline,
}

impl Overflow {
    pub fn name(self) -> &'static str {
        match self {
            Overflow::Head => "head",
            Overflow::Sample => "sample",
            Overflow::Outline => "outline",
        }
    }
}

#[derive(Debug)]
pub struct Fitted {
    pub text: String,
    /// La salida es el esqueleto (política outline), no el formato pedido.
    pub outline: bool,
    pub tokens: usize,
    /// (tokens totales sin recortar, política aplicada) si hubo recorte.
    pub truncated: Option<(usize, Overflow)>,
}

/// Renderiza `nodes` en `fmt` (concreto, no auto) sin pasar de `max` tokens.
/// `wrapped`: irá en un sobre, así que se mide ya escapado (el XML lo está).
pub fn fit(
    nodes: Vec<Node>,
    fmt: Fmt,
    max: Option<usize>,
    policy: Overflow,
    strict: bool,
    wrapped: bool,
) -> Res<Fitted> {
    let measure = |s: &str| render::out_tokens(s, wrapped && fmt != Fmt::Xml);
    let full = render::render(&nodes, fmt)?;
    let total = measure(&full);
    let Some(max) = max.filter(|&m| total > m) else {
        return Ok(Fitted {
            text: full,
            outline: false,
            tokens: total,
            truncated: None,
        });
    };
    if strict {
        return Err(TzError::new(
            Code::Budget,
            format!("output needs {total} tokens, budget is {max}"),
            "narrow with --section/--pages/--table (see `tamiz outline`), or drop --strict-budget to degrade via --on-overflow",
        ));
    }
    let text = match policy {
        Overflow::Outline => head_lines(&outline_text(&nodes), max, wrapped),
        Overflow::Head | Overflow::Sample => {
            let nodes: Vec<Node> = if fmt == Fmt::Csv {
                nodes
                    .into_iter()
                    .filter(|n| matches!(n.block, Block::Table { .. }))
                    .collect()
            } else {
                nodes
            };
            fit_nodes(&nodes, fmt, max, policy == Overflow::Sample, &measure)?
        }
    };
    if text.is_empty() {
        return Err(budget_too_small(max));
    }
    let outline = policy == Overflow::Outline;
    let tokens = if outline {
        render::out_tokens(&text, wrapped)
    } else {
        measure(&text)
    };
    Ok(Fitted {
        text,
        outline,
        tokens,
        truncated: Some((total, policy)),
    })
}

fn cost(nodes: &[Node], fmt: Fmt, measure: &dyn Fn(&str) -> usize) -> Option<(String, usize)> {
    if nodes.is_empty() {
        return Some((String::new(), 0));
    }
    let s = render::render(nodes, fmt).ok()?;
    let t = measure(&s);
    Some((s, t))
}

/// Mayor n en [lo, hi] tal que ok(n), suponiendo monotonía; `lo` siempre vale.
pub fn bsearch(lo: usize, hi: usize, mut ok: impl FnMut(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (lo, hi);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if ok(mid) { lo = mid } else { hi = mid - 1 }
    }
    lo
}

fn fit_nodes(
    nodes: &[Node],
    fmt: Fmt,
    max: usize,
    sample: bool,
    measure: &dyn Fn(&str) -> usize,
) -> Res<String> {
    let fits = |nodes: &[Node]| cost(nodes, fmt, measure).is_some_and(|(_, t)| t <= max);
    // Estimación por costes sueltos y ajuste exacto alrededor (pocas
    // renderizaciones en vez de una búsqueda binaria sobre todo el doc).
    let tok = render::node_tokens(nodes);
    let mut acc = 0;
    let mut k = 0;
    while k < nodes.len() && acc + tok[k] + 2 <= max {
        acc += tok[k] + 2;
        k += 1;
    }
    while k > 0 && !fits(&nodes[..k]) {
        k -= 1;
    }
    while k < nodes.len() && fits(&nodes[..k + 1]) {
        k += 1;
    }
    let mut out: Vec<Node> = nodes[..k].to_vec();
    if k < nodes.len() {
        // Recorte parcial del primer nodo que no cabe.
        let n = &nodes[k];
        let parts = partial_len(&n.block);
        let r = bsearch(0, parts, |r| {
            let mut v = out.clone();
            if r > 0 {
                v.push(Node {
                    block: partial(&n.block, r, sample),
                    ..n.clone()
                });
            }
            fits(&v)
        });
        if r > 0 {
            out.push(Node {
                block: partial(&n.block, r, sample),
                ..n.clone()
            });
        }
    }
    Ok(cost(&out, fmt, measure).map(|(s, _)| s).unwrap_or_default())
}

fn partial_len(b: &Block) -> usize {
    match b {
        Block::Table { rows, .. } => rows.len().saturating_sub(1),
        Block::List { items, .. } => items.len(),
        Block::Para(t) | Block::Heading { text: t, .. } => t.split_whitespace().count(),
        Block::Code { text, .. } => text.lines().count(),
    }
}

/// Las primeras `r` partes del bloque; en tablas con `sample`, `r` filas
/// repartidas uniformemente (primera y última incluidas). La cabecera se
/// conserva siempre.
fn partial(b: &Block, r: usize, sample: bool) -> Block {
    match b {
        Block::Table { name, rows } => {
            let data = &rows[1..];
            let picked: Vec<Vec<String>> = if sample && r > 1 && r < data.len() {
                (0..r)
                    .map(|i| data[i * (data.len() - 1) / (r - 1)].clone())
                    .collect()
            } else {
                data[..r.min(data.len())].to_vec()
            };
            let mut v = vec![rows[0].clone()];
            v.extend(picked);
            Block::Table {
                name: name.clone(),
                rows: v,
            }
        }
        Block::List { ordered, items } => Block::List {
            ordered: *ordered,
            items: items[..r].to_vec(),
        },
        Block::Para(t) => Block::Para(format!(
            "{} …",
            t.split_whitespace().take(r).collect::<Vec<_>>().join(" ")
        )),
        Block::Heading { level, text } => Block::Heading {
            level: *level,
            text: text
                .split_whitespace()
                .take(r)
                .collect::<Vec<_>>()
                .join(" "),
        },
        Block::Code { lang, text } => Block::Code {
            lang: lang.clone(),
            text: text.lines().take(r).collect::<Vec<_>>().join("\n"),
        },
    }
}

pub fn head_lines(text: &str, max: usize, wrapped: bool) -> String {
    let mut s = String::new();
    let mut used = 0;
    for l in text.lines() {
        let t = render::out_tokens(l, wrapped) + 1;
        if used + t > max {
            break;
        }
        used += t;
        s.push_str(l);
        s.push('\n');
    }
    s
}

/// Esqueleto legible: secciones con su coste y tablas con dimensiones.
pub fn outline_text(nodes: &[Node]) -> String {
    let tok = render::node_tokens(nodes);
    let ends = section_ends(nodes);
    let mut cum = vec![0usize; tok.len() + 1];
    for (i, t) in tok.iter().enumerate() {
        cum[i + 1] = cum[i] + t;
    }
    let mut s = String::new();
    let mut ti = 0;
    for (i, n) in nodes.iter().enumerate() {
        match &n.block {
            Block::Heading { text, .. } => {
                let t = cum[ends[i]] - cum[i];
                s.push_str(&format!(
                    "{}{} {} ~{}t\n",
                    "  ".repeat(depth(&n.sid) - 1),
                    n.sid,
                    bare_title(&n.sid, text),
                    t
                ));
            }
            Block::Table { name, rows } => {
                let nm = name
                    .as_deref()
                    .map(|x| format!(" '{x}'"))
                    .unwrap_or_default();
                s.push_str(&format!(
                    "[table {ti}{nm} {}x{} ~{}t]\n",
                    rows.len(),
                    rows.first().map_or(0, |r| r.len()),
                    tok[i]
                ));
                ti += 1;
            }
            _ => {}
        }
    }
    if s.is_empty() {
        s = format!(
            "(no headings or tables; {} blocks, ~{}t)\n",
            nodes.len(),
            tok.iter().sum::<usize>()
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Doc {
        let mut d = Doc::new("md", "text/markdown");
        let h = |l, t: &str| {
            Node::new(Block::Heading {
                level: l,
                text: t.into(),
            })
        };
        let p = |t: &str| Node::new(Block::Para(t.into()));
        d.nodes = vec![
            h(1, "Intro"),
            p("a"),
            h(2, "Detalle"),
            p("b"),
            h(1, "Fin"),
            p("c"),
        ];
        d.finalize();
        d
    }

    #[test]
    fn section_by_id_and_title() {
        let d = doc();
        let s = apply(
            &d,
            &Sel {
                section: Some("1".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(s.len(), 4);
        let s = apply(
            &d,
            &Sel {
                section: Some("detalle".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(s.len(), 2);
        assert!(
            apply(
                &d,
                &Sel {
                    section: Some("9".into()),
                    ..Default::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn pages_parse() {
        assert_eq!(parse_pages("3-", 10).unwrap(), (3, 10));
        assert_eq!(parse_pages("-2", 10).unwrap(), (1, 2));
        assert!(parse_pages("11", 10).is_err());
    }

    #[test]
    fn head_respects_budget() {
        let rows: Vec<Vec<String>> = (0..500)
            .map(|i| vec![format!("row{i}"), format!("value number {i}")])
            .collect();
        let n = vec![Node::new(Block::Table { name: None, rows })];
        for pol in [Overflow::Head, Overflow::Sample] {
            let f = fit(n.clone(), Fmt::Csv, Some(200), pol, false, false).unwrap();
            assert!(f.tokens <= 200 && f.tokens > 150, "{}", f.tokens);
            assert!(f.text.starts_with("row0,"));
        }
        assert_eq!(
            fit(n, Fmt::Csv, Some(200), Overflow::Head, true, false)
                .unwrap_err()
                .code,
            Code::Budget
        );
    }
}
