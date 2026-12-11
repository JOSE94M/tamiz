//! Emparejado de secciones por título (R-17, H2).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::doc::{Block, Node, depth, texts};

/// Una sección sin sus subsecciones: el título y lo que hay hasta el siguiente.
#[derive(Clone, Copy, Debug)]
pub struct Section<'a> {
    /// `None` antes del primer título.
    pub head: Option<&'a Node>,
    pub body: &'a [Node],
}

/// Parte el documento; el primer elemento es siempre lo anterior al primer título.
pub fn split(nodes: &[Node]) -> Vec<Section<'_>> {
    let mut out = Vec::new();
    let mut head = None;
    let mut start = 0;
    for (i, n) in nodes.iter().enumerate() {
        if matches!(n.block, Block::Heading { .. }) {
            out.push(Section {
                head,
                body: &nodes[start..i],
            });
            head = Some(n);
            start = i + 1;
        }
    }
    out.push(Section {
        head,
        body: &nodes[start..],
    });
    out
}

/// Título sin su numeración, que cambia al insertar secciones.
pub fn title(head: &Node) -> &str {
    let Block::Heading { text, .. } = &head.block else {
        return "";
    };
    let rest = strip_numbering(text, &head.sid);
    if rest.is_empty() { text } else { rest }
}

/// Lo que queda tras la numeración, o "" si no hay numeración o no queda texto.
fn strip_numbering<'a>(text: &'a str, sid: &str) -> &'a str {
    // (a) "3. X", "2.1) X": dígitos por niveles y un signo final.
    let b = text.as_bytes();
    let mut i = 0;
    loop {
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if !(1..=3).contains(&(i - start)) {
            break;
        }
        match b.get(i) {
            Some(b'.') if b.get(i + 1).is_some_and(u8::is_ascii_digit) => i += 1,
            Some(b'.' | b')') if b.get(i + 1) == Some(&b' ') => return text[i + 2..].trim_start(),
            _ => break,
        }
    }
    // (b) sin signo final, solo si es el id de la sección o un sufijo suyo:
    // "30 días" o "3.5 millones" son contenido, no numeración.
    let (token, rest) = text.split_once(' ').unwrap_or((text, ""));
    let is_id = token == sid
        || sid
            .strip_suffix(token)
            .is_some_and(|p| p.ends_with('.') && !token.is_empty());
    if is_id { rest.trim_start() } else { "" }
}

/// Contenido de una sección comparado por el texto de sus bloques (no por
/// página ni sid). Igualdad exacta: el hash solo reparte, nunca decide.
struct Content<'a>(&'a [Node]);

/// Los mismos datos para comparar y para el hash: si la igualdad mirase algo más
/// (el lenguaje de un bloque de código), miles de secciones caerían en un mismo
/// cubo. El nombre de una tabla se ignora: repite el de la hoja, que es el título.
fn cells(b: &Block) -> impl Iterator<Item = &str> {
    let (rows, rest) = match b {
        Block::Table { rows, .. } => (&rows[..], Vec::new()),
        b => (&[][..], texts(b)),
    };
    rows.iter().flatten().map(String::as_str).chain(rest)
}

/// Tipo de bloque y, en tablas, su ancho: sin él, 2x3 y 3x2 serían iguales.
fn shape(b: &Block) -> (std::mem::Discriminant<Block>, usize) {
    let width = match b {
        Block::Table { rows, .. } => rows.first().map_or(0, Vec::len),
        _ => 0,
    };
    (std::mem::discriminant(b), width)
}

impl PartialEq for Content<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().zip(other.0).all(|(a, b)| {
                shape(&a.block) == shape(&b.block) && cells(&a.block).eq(cells(&b.block))
            })
    }
}

impl Hash for Content<'_> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        for n in self.0 {
            shape(&n.block).hash(h);
            cells(&n.block).for_each(|t| t.hash(h));
        }
    }
}
impl Eq for Content<'_> {}

/// Ids enteros compartidos por los dos lados, para que cada pasada compare
/// enteros y la ruta no crezca con la profundidad.
#[derive(Default)]
struct Ids<'a> {
    paths: HashMap<(u32, &'a str), u32>,
    lower: HashMap<String, u32>,
    content: HashMap<Content<'a>, u32>,
}

/// Claves de una sección: ruta, título en minúsculas, contenido (None si vacío).
struct Keys {
    path: u32,
    lower: u32,
    content: u32,
    has_body: bool,
}

fn intern<K: Eq + Hash>(m: &mut HashMap<K, u32>, k: K) -> u32 {
    let n = m.len() as u32;
    *m.entry(k).or_insert(n)
}

fn keys<'a>(secs: &[Section<'a>], ids: &mut Ids<'a>) -> Vec<Keys> {
    let mut stack: Vec<(usize, u32)> = Vec::new(); // (profundidad, id de ruta)
    secs.iter()
        .map(|s| {
            let mut k = Keys {
                path: 0,
                lower: 0,
                content: intern(&mut ids.content, Content(s.body)),
                has_body: !s.body.is_empty(),
            };
            if let Some(h) = s.head {
                let d = depth(&h.sid);
                while stack.last().is_some_and(|&(sd, _)| sd >= d) {
                    stack.pop();
                }
                let parent = stack.last().map_or(u32::MAX, |&(_, p)| p);
                let t = title(h);
                k.path = intern(&mut ids.paths, (parent, t));
                k.lower = intern(&mut ids.lower, t.to_lowercase());
                stack.push((d, k.path));
            }
            k
        })
        .collect()
}

/// Una pasada: entre lo libre, el k-ésimo antes con el k-ésimo después de cada clave.
fn pass<K: Eq + Hash>(
    free_b: &mut [bool],
    free_a: &mut [bool],
    pa: &mut [Option<usize>],
    kb: impl Fn(usize) -> Option<K>,
    ka: impl Fn(usize) -> Option<K>,
) {
    let mut queues: HashMap<K, (Vec<usize>, usize)> = HashMap::new();
    for i in (1..free_b.len()).filter(|&i| free_b[i]) {
        if let Some(k) = kb(i) {
            queues.entry(k).or_default().0.push(i);
        }
    }
    for j in 1..free_a.len() {
        let Some(k) = ka(j).filter(|_| free_a[j]) else {
            continue;
        };
        if let Some((q, next)) = queues.get_mut(&k)
            && let Some(&i) = q.get(*next)
        {
            *next += 1;
            pa[j] = Some(i);
            free_b[i] = false;
            free_a[j] = false;
        }
    }
}

/// Parejas (antes, después) en el orden de lectura del documento nuevo.
pub fn pair(before: &[Section], after: &[Section]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut ids = Ids::default();
    let kb = keys(before, &mut ids);
    let ka = keys(after, &mut ids);
    let mut free_b = vec![true; before.len()];
    let mut free_a = vec![true; after.len()];
    let mut pa: Vec<Option<usize>> = vec![None; after.len()];
    if !before.is_empty() && !after.is_empty() {
        pa[0] = Some(0);
        free_b[0] = false;
        free_a[0] = false;
    }
    pass(
        &mut free_b,
        &mut free_a,
        &mut pa,
        |i| Some((kb[i].path, kb[i].content)),
        |j| Some((ka[j].path, ka[j].content)),
    );
    pass(
        &mut free_b,
        &mut free_a,
        &mut pa,
        |i| Some(kb[i].path),
        |j| Some(ka[j].path),
    );
    pass(
        &mut free_b,
        &mut free_a,
        &mut pa,
        |i| Some(kb[i].lower),
        |j| Some(ka[j].lower),
    );
    pass(
        &mut free_b,
        &mut free_a,
        &mut pa,
        |i| kb[i].has_body.then_some(kb[i].content),
        |j| ka[j].has_body.then_some(ka[j].content),
    );
    // Las secciones que solo están en el viejo son las que siguen en el viejo
    // a una pareja, hasta la siguiente pareja: salen justo detrás de ella.
    let mut out = Vec::with_capacity(before.len().max(after.len()));
    for (j, p) in pa.iter().enumerate() {
        out.push((*p, Some(j)));
        if let Some(i) = *p {
            let extra = free_b[i + 1..].iter().take_while(|&&f| f).count();
            out.extend((i + 1..i + 1 + extra).map(|k| (Some(k), None)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Doc;

    /// Texto "#N título" = encabezado de nivel N; otro texto = párrafo.
    fn doc(items: &[&str]) -> Vec<Node> {
        let mut d = Doc::new("md", "text/markdown");
        for it in items {
            let level = it.bytes().take_while(|&b| b == b'#').count() as u8;
            d.nodes.push(Node::new(if level > 0 {
                Block::Heading {
                    level,
                    text: it[level as usize..].trim().into(),
                }
            } else {
                Block::Para((*it).into())
            }));
        }
        d.finalize();
        d.nodes
    }

    fn run(a: &[&str], b: &[&str]) -> Vec<(Option<usize>, Option<usize>)> {
        let (na, nb) = (doc(a), doc(b));
        pair(&split(&na), &split(&nb))
    }

    fn t(text: &str, sid: &str) -> String {
        let mut n = Node::new(Block::Heading {
            level: 1,
            text: text.into(),
        });
        n.sid = sid.into();
        title(&n).to_string()
    }

    #[test]
    fn split_always_has_preamble() {
        let n = doc(&["# A", "x", "## B", "y", "z"]);
        let s = split(&n);
        assert_eq!(s.len(), 3);
        assert!(s[0].head.is_none() && s[0].body.is_empty());
        assert_eq!(s[1].body.len(), 1);
        assert_eq!(s[2].body.len(), 2);
        assert_eq!(split(&doc(&["x"])).len(), 1);
        assert_eq!(split(&[]).len(), 1);
    }

    #[test]
    fn title_numbering() {
        assert_eq!(t("3. Plazo", "3"), "Plazo");
        assert_eq!(t("2.1) X", "2.1"), "X");
        assert_eq!(t("2.1. X", "9"), "X");
        assert_eq!(t("1.1 Alcance", "1.1.1"), "Alcance");
        assert_eq!(t("1.1 Alcance", "1.1"), "Alcance");
        assert_eq!(t("1 Alcance", "1.1.1"), "Alcance");
        assert_eq!(t("30 días", "1"), "30 días");
        assert_eq!(t("2024 Budget", "1"), "2024 Budget");
        assert_eq!(t("3.5 millones", "1.2"), "3.5 millones");
        assert_eq!(t("11 Alcance", "1.1"), "11 Alcance");
        assert_eq!(t("3.", "3"), "3.");
        assert_eq!(t("2", "2"), "2");
        assert_eq!(t("1.2.3.4. X", "1"), "X");
        assert_eq!(t("1234. X", "1"), "1234. X");
        let p = Node::new(Block::Para("1. x".into()));
        assert_eq!(title(&p), "");
    }

    #[test]
    fn insertion_at_start_keeps_the_rest_paired() {
        let r = run(
            &["# A", "a", "# B", "b"],
            &["# N", "n", "# A", "a", "# B", "b"],
        );
        assert_eq!(
            r,
            [
                (Some(0), Some(0)),
                (None, Some(1)),
                (Some(1), Some(2)),
                (Some(2), Some(3))
            ]
        );
    }

    #[test]
    fn renumbering_does_not_matter() {
        let r = run(
            &["# 1. Plazo", "x"],
            &["# 1. Intro", "i", "# 2. Plazo", "x"],
        );
        assert_eq!(r, [(Some(0), Some(0)), (None, Some(1)), (Some(1), Some(2))]);
    }

    #[test]
    fn same_title_pairs_by_position() {
        let a = ["# R", "uno", "# R", "dos"];
        assert_eq!(
            run(&a, &a),
            [(Some(0), Some(0)), (Some(1), Some(1)), (Some(2), Some(2))]
        );
        // Con cambios: primero la que tiene mismo contenido, luego por posición.
        let r = run(&a, &["# R", "dos", "# R", "tres"]);
        assert_eq!(
            r,
            [(Some(0), Some(0)), (Some(2), Some(1)), (Some(1), Some(2))]
        );
    }

    #[test]
    fn path_distinguishes_parents() {
        let a = ["# A", "## X", "a", "# B", "## X", "b"];
        let b = ["# B", "## X", "b2", "# A", "## X", "a2"];
        let r = run(&a, &b);
        // B/X (idx 4 antes) con B/X (idx 2 después); A/X (2) con A/X (5).
        assert!(r.contains(&(Some(4), Some(2))) && r.contains(&(Some(2), Some(4))));
    }

    #[test]
    fn title_case_insensitive_and_renamed() {
        let r = run(&["# Plazo", "x"], &["# PLAZO", "y"]);
        assert_eq!(r, [(Some(0), Some(0)), (Some(1), Some(1))]);
        let r = run(&["# Plazo", "texto largo"], &["# Término", "texto largo"]);
        assert_eq!(r, [(Some(0), Some(0)), (Some(1), Some(1))]);
        // Cuerpo vacío no sirve para emparejar secciones renombradas.
        let r = run(&["# A"], &["# B"]);
        assert_eq!(r, [(Some(0), Some(0)), (Some(1), None), (None, Some(1))]);
    }

    #[test]
    fn deleted_goes_after_previous_pair() {
        let r = run(&["# A", "# B", "# C", "# D"], &["# D", "# A"]);
        assert_eq!(
            r,
            [
                (Some(0), Some(0)),
                (Some(4), Some(1)),
                (Some(1), Some(2)),
                (Some(2), None),
                (Some(3), None),
            ]
        );
    }

    #[test]
    fn no_headings_and_symmetry() {
        assert_eq!(run(&["a"], &["b"]), [(Some(0), Some(0))]);
        let a = [
            "x", "# A", "1", "# B", "2", "## B", "3", "# A", "1", "# Z", "z",
        ];
        let b = ["# B", "9", "# A", "1", "# Q", "2", "## b", "3", "# A", "8"];
        let norm = |v: Vec<(Option<usize>, Option<usize>)>| {
            let mut v: Vec<_> = v
                .into_iter()
                .filter(|p| p.0.is_some() && p.1.is_some())
                .collect();
            v.sort();
            v
        };
        let fwd = norm(run(&a, &b));
        let rev: Vec<_> = norm(run(&b, &a)).into_iter().map(|(x, y)| (y, x)).collect();
        let mut rev = rev;
        rev.sort();
        assert_eq!(fwd, rev);
        // Cada índice sale exactamente una vez.
        let all = run(&a, &b);
        let mut ib: Vec<_> = all.iter().filter_map(|p| p.0).collect();
        let mut ia: Vec<_> = all.iter().filter_map(|p| p.1).collect();
        ib.sort();
        ia.sort();
        assert_eq!(
            ib,
            (0..doc(&a).iter().filter(|n| !n.sid.is_empty()).count() + 1).collect::<Vec<_>>()
        );
        assert_eq!(
            ia,
            (0..doc(&b).iter().filter(|n| !n.sid.is_empty()).count() + 1).collect::<Vec<_>>()
        );
    }

    #[test]
    fn hundred_thousand_headings() {
        let n = 100_000;
        let flat = |title: &str| -> Vec<Node> {
            let mut d = Doc::new("md", "text/markdown");
            for _ in 0..n {
                d.nodes.push(Node::new(Block::Heading {
                    level: 1,
                    text: title.into(),
                }));
            }
            d.finalize();
            d.nodes
        };
        let a = flat("Igual");
        let r = pair(&split(&a), &split(&a));
        assert_eq!(r.len(), n + 1);
        assert!(r.iter().enumerate().all(|(i, p)| *p == (Some(i), Some(i))));
        // Anidados al máximo de niveles, repetidos.
        let mut d = Doc::new("md", "text/markdown");
        for i in 0..n {
            d.nodes.push(Node::new(Block::Heading {
                level: (i % 200 + 1) as u8,
                text: "T".into(),
            }));
        }
        d.finalize();
        let r = pair(&split(&d.nodes), &split(&d.nodes));
        assert_eq!(r.len(), n + 1);
    }

    #[test]
    fn renamed_sheet_on_another_page_is_the_same_section() {
        let sheet = |name: &str, page| {
            let mut d = Doc::new("xlsx", "x");
            let rows = vec![vec!["a".to_string()], vec!["1".to_string()]];
            d.nodes = vec![
                Node::on_page(
                    Block::Heading {
                        level: 1,
                        text: name.into(),
                    },
                    page,
                ),
                Node::on_page(
                    Block::Table {
                        name: Some(name.into()),
                        rows,
                    },
                    page,
                ),
            ];
            d.finalize();
            d.nodes
        };
        let (a, b) = (sheet("Enero", 1), sheet("Febrero", 2));
        let both = vec![(Some(0), Some(0)), (Some(1), Some(1))];
        assert_eq!(pair(&split(&a), &split(&b)), both);
    }
}
