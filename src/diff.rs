//! `tamiz diff`: cambios entre dos documentos ya saneados (R-17).
//! Contrato y decisiones en docs/DIFF.md. No evalúa riesgo: lo hace `main`
//! sobre los dos documentos completos antes de comparar.

mod sections;
mod seq;
mod table;

use crate::doc::{Block, Node, bare_title};
use crate::error::{Code, Res, TzError};
use crate::render::{self, Fmt};
use crate::select::{self, Fitted, Overflow};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Situar al lector (cabecera de tabla); no cuenta como cambio.
    Context,
    Add,
    Del,
    Change,
}

/// Una línea del resultado, sin saltos de línea dentro.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Line {
    pub kind: Kind,
    pub text: String,
}

impl Line {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Line {
            kind,
            text: text.into(),
        }
    }
}

/// Trabajo que queda para comparaciones cuadráticas, en celdas. Agotado, los
/// tramos restantes salen como bloque borrado y bloque añadido: sigue siendo un
/// resultado correcto, solo menos fino, y depende de la entrada y no del reloj.
pub struct Work(pub u64);

impl Work {
    /// Reserva `n * m` celdas.
    pub fn take(&mut self, n: usize, m: usize) -> bool {
        self.take_cells((n as u64).saturating_mul(m as u64))
    }

    /// Reserva `cells` si el tramo no es enorme y queda presupuesto.
    pub fn take_cells(&mut self, cells: u64) -> bool {
        const MAX_GAP: u64 = 4_000_000;
        if cells > MAX_GAP || cells > self.0 {
            return false;
        }
        self.0 -= cells;
        true
    }
}

/// Cambios de una sección. `head` es `None` antes del primer título.
#[derive(Debug)]
pub struct Group {
    pub head: Option<String>,
    pub sid: String,
    /// La sección entera es nueva (`Add`) o ya no está (`Del`).
    pub whole: Option<Kind>,
    pub lines: Vec<Line>,
}

impl Group {
    /// Una sección nueva o borrada sin contenido también es un cambio.
    fn changes(&self) -> usize {
        let n = self
            .lines
            .iter()
            .filter(|l| l.kind != Kind::Context)
            .count();
        n.max(self.whole.is_some() as usize)
    }
}

/// Un documento ya censurado y seleccionado.
pub struct Side {
    pub nodes: Vec<Node>,
    /// Tiene hojas: sus títulos de primer nivel son nombres de hoja.
    pub workbook: bool,
}

/// Secciones con cambios, en el orden de lectura del documento nuevo.
pub fn compare(before: Side, after: Side, key: Option<&str>) -> Res<Vec<Group>> {
    // Un CSV no tiene nombre de hoja: frente a un libro de una tabla, no es un cambio.
    let (mut a, mut b) = (before.nodes, after.nodes);
    if before.workbook != after.workbook
        && only_table(&a, before.workbook)
        && only_table(&b, after.workbook)
    {
        for nodes in [&mut a, &mut b] {
            nodes.retain(|n| matches!(n.block, Block::Table { .. }));
        }
    }
    let (before, after) = (a, b);
    if let Some(k) = key {
        let found = before.iter().chain(&after).any(|n| {
            matches!(&n.block, Block::Table { rows, .. } if table::key_column(rows, k).is_some())
        });
        if !found {
            return Err(TzError::new(
                Code::Args,
                format!("no table has a column named '{k}'"),
                "use a column name from the table header (see `tamiz FILE --max-tokens 200`), or omit --key",
            ));
        }
    }

    let mut work = Work(50_000_000);
    let (sa, sb) = (sections::split(&before), sections::split(&after));
    let (ta, tb) = (tables(&sa), tables(&sb));
    let mut groups = Vec::new();
    for (i, j) in sections::pair(&sa, &sb) {
        let mut lines = Vec::new();
        let head_a = i.and_then(|i| sa[i].head);
        let head_b = j.and_then(|j| sb[j].head);
        if let (Some(a), Some(b)) = (head_a, head_b) {
            let (a, b) = (sections::title(a), sections::title(b));
            if a != b {
                let text = format!("# {}", seq::mark(a, b, &mut work));
                lines.push(Line::new(Kind::Change, text));
            }
        }
        let ua = i.map(|i| units(sa[i].body)).unwrap_or_default();
        let ub = j.map(|j| units(sb[j].body)).unwrap_or_default();
        lines.extend(seq::lines(&ua, &ub, &mut work));
        let a = i.map_or(&[][..], |i| &ta[i]);
        let b = j.map_or(&[][..], |j| &tb[j]);
        for (x, y) in table::pair(a, b) {
            let (x, y) = (x.map(|x| a[x]), y.map(|y| b[y]));
            lines.extend(table::diff(x, y, key, &mut work)?);
        }
        let whole = match (head_a, head_b) {
            (None, Some(_)) => Some(Kind::Add),
            (Some(_), None) => Some(Kind::Del),
            _ => None,
        };
        if whole.is_some() || !lines.is_empty() {
            let (head, sid) = match head_b.or(head_a) {
                Some(n) => (Some(head_text(n, whole)), n.sid.clone()),
                None => (None, String::new()),
            };
            groups.push(Group {
                head,
                sid,
                whole,
                lines,
            });
        }
    }
    Ok(groups)
}

fn only_table(nodes: &[Node], workbook: bool) -> bool {
    let tables = nodes
        .iter()
        .filter(|n| matches!(n.block, Block::Table { .. }))
        .count();
    let heads = nodes
        .iter()
        .filter(|n| matches!(n.block, Block::Heading { .. }))
        .count();
    tables == 1 && tables + heads == nodes.len() && (workbook || heads == 0)
}

fn head_text(n: &Node, whole: Option<Kind>) -> String {
    let Block::Heading { text, .. } = &n.block else {
        unreachable!("a section starts with a heading")
    };
    let sign = whole.map(sign).unwrap_or_default();
    format!("{sign}{} {}", n.sid, bare_title(&n.sid, text))
}

/// Tablas de cada sección con su índice en el documento.
fn tables<'a>(sections: &[sections::Section<'a>]) -> Vec<Vec<table::Table<'a>>> {
    let mut index = 0;
    sections
        .iter()
        .map(|s| {
            let mut v = Vec::new();
            for n in s.body {
                if let Block::Table { rows, .. } = &n.block {
                    v.push(table::Table { index, rows });
                    index += 1;
                }
            }
            v
        })
        .collect()
}

/// Textos que se comparan uno a uno: párrafos, elementos y líneas de código.
fn units(body: &[Node]) -> Vec<&str> {
    let mut v: Vec<&str> = Vec::new();
    for n in body {
        match &n.block {
            Block::Para(t) => v.push(t),
            Block::List { items, .. } => v.extend(items.iter().map(String::as_str)),
            // También los separadores Unicode: ninguna línea puede partirse en dos.
            Block::Code { text, .. } => v.extend(
                text.split(|c: char| c != '\t' && c.is_control() || "\u{2028}\u{2029}".contains(c))
                    .filter(|l| !l.trim().is_empty()),
            ),
            Block::Table { .. } | Block::Heading { .. } => {}
        }
    }
    v
}

fn sign(k: Kind) -> &'static str {
    match k {
        Kind::Context => "@ ",
        Kind::Add => "+ ",
        Kind::Del => "- ",
        Kind::Change => "~ ",
    }
}

pub fn total_changes(groups: &[Group]) -> usize {
    groups.iter().map(Group::changes).sum()
}

/// Los primeros `k` cambios. Una línea de contexto solo sale si la sigue un cambio.
fn nodes(groups: &[Group], mut k: usize, fmt: Fmt) -> Vec<Node> {
    let mut out = Vec::new();
    for g in groups {
        if k == 0 {
            break;
        }
        if let Some(h) = &g.head {
            let mut n = Node::new(Block::Heading {
                level: 1,
                text: h.clone(),
            });
            // En md el número ya está en el título, y el id añadiría almohadillas.
            if fmt != Fmt::Md {
                n.sid = g.sid.clone();
            }
            out.push(n);
        }
        let (mut text, mut pending) = (String::new(), String::new());
        for l in &g.lines {
            if k == 0 {
                break;
            }
            pending.push_str(sign(l.kind));
            pending.push_str(&l.text);
            pending.push('\n');
            if l.kind != Kind::Context {
                text.push_str(&pending);
                pending.clear();
                k -= 1;
            }
        }
        if text.is_empty() {
            k -= 1;
        } else {
            text.pop();
            out.push(Node::new(Block::Code {
                lang: Some("diff".into()),
                text,
            }));
        }
    }
    out
}

/// Recuento por sección y, dentro, por tabla.
fn outline(groups: &[Group]) -> String {
    let count = |lines: &[Line]| {
        let n = |k| lines.iter().filter(|l| l.kind == k).count();
        format!("+{} -{} ~{}", n(Kind::Add), n(Kind::Del), n(Kind::Change))
    };
    let mut s = String::new();
    for g in groups {
        let head = g.head.as_deref().unwrap_or("(no section)");
        s.push_str(&format!("{head}: {}\n", count(&g.lines)));
        let starts: Vec<usize> = (0..g.lines.len())
            .filter(|&i| table_label(&g.lines[i]).is_some())
            .collect();
        for (n, &i) in starts.iter().enumerate() {
            let end = starts.get(n + 1).copied().unwrap_or(g.lines.len());
            let label = table_label(&g.lines[i]).unwrap_or_default();
            s.push_str(&format!("  {label}: {}\n", count(&g.lines[i..end])));
        }
    }
    s
}

/// "table 3" en la línea de contexto que abre una tabla.
fn table_label(l: &Line) -> Option<&str> {
    let label = l.text.split(':').next()?;
    (l.kind == Kind::Context && label.starts_with("table ")).then_some(label)
}

/// Ajusta el resultado a `max` tokens por cambios completos. Devuelve también cuántos salen.
pub fn fit(
    groups: &[Group],
    fmt: Fmt,
    max: Option<usize>,
    policy: Overflow,
    strict: bool,
) -> Res<(Fitted, usize)> {
    let changes = total_changes(groups);
    let full = render::render(&nodes(groups, changes, fmt), fmt)?;
    // Siempre va en sobre: se mide ya escapado (el XML lo está).
    let measure = |s: &str| render::out_tokens(s, fmt != Fmt::Xml);
    let total = measure(&full);
    let Some(max) = max.filter(|&m| total > m) else {
        let fitted = Fitted {
            text: full,
            outline: false,
            tokens: total,
            truncated: None,
        };
        return Ok((fitted, changes));
    };
    let too_small = |msg: String| {
        TzError::new(
            Code::Budget,
            msg,
            "raise --max-tokens, or drop --strict-budget",
        )
    };
    if strict {
        return Err(too_small(format!(
            "output needs {total} tokens, budget is {max}"
        )));
    }
    let shown = if policy == Overflow::Outline {
        0
    } else {
        // Cota superior barata: evita renderizar miles de cambios que no caben.
        let mut sum = 0;
        let hi = groups
            .iter()
            .flat_map(|g| &g.lines)
            .take_while(|l| {
                let fits = sum <= max.saturating_mul(2);
                sum += measure(&l.text);
                fits
            })
            .count()
            .saturating_add(groups.len())
            .min(changes);
        select::bsearch(0, hi, |k| {
            render::render(&nodes(groups, k, fmt), fmt).is_ok_and(|s| measure(&s) <= max)
        })
    };
    // Si no cabe ni el primer cambio, el recuento informa más que un error.
    let (text, policy) = if shown == 0 {
        let counts = select::head_lines(&outline(groups), max, true);
        (counts, Overflow::Outline)
    } else {
        (render::render(&nodes(groups, shown, fmt), fmt)?, policy)
    };
    if text.is_empty() {
        return Err(too_small(format!(
            "budget of {max} tokens cannot hold even the change counts"
        )));
    }
    let fitted = Fitted {
        tokens: if shown == 0 {
            render::out_tokens(&text, true)
        } else {
            measure(&text)
        },
        text,
        outline: policy == Overflow::Outline,
        truncated: Some((total, policy)),
    };
    Ok((fitted, shown))
}
