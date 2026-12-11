//! Alineación de secuencias con trabajo acotado y marcas por palabra.

use std::collections::HashMap;

use super::{Kind, Line, Work};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Keep(usize, usize),
    Del(usize),
    Add(usize),
}

/// Niveles de anclas únicas que se prueban cuando la programación dinámica no cabe.
const MAX_DEPTH: u8 = 8;
/// Palabras sin cambio que se conservan a cada lado de un cambio en `mark`.
const CONTEXT: usize = 8;

/// Alinea `a` con `b`, en orden; dentro de cada hueco, los `Del` antes que los `Add`.
pub fn align(a: &[&str], b: &[&str], work: &mut Work) -> Vec<Op> {
    // Se calcula siempre con el menor primero: así `align(b, a)` es exactamente
    // el reflejo de `align(a, b)`, sin depender de ids ni de empates.
    if a > b {
        let flipped = core(b, a, work).into_iter().map(flip).collect();
        return order_gaps(flipped);
    }
    core(a, b, work)
}

fn flip(op: Op) -> Op {
    match op {
        Op::Keep(i, j) => Op::Keep(j, i),
        Op::Del(i) => Op::Add(i),
        Op::Add(j) => Op::Del(j),
    }
}

/// Dentro de cada tramo sin `Keep`, todos los `Del` (en orden) y luego los `Add`.
fn order_gaps(ops: Vec<Op>) -> Vec<Op> {
    let mut out = Vec::with_capacity(ops.len());
    let mut adds = Vec::new();
    for op in ops {
        match op {
            Op::Add(_) => adds.push(op),
            Op::Del(_) => out.push(op),
            Op::Keep(..) => {
                out.append(&mut adds);
                out.push(op);
            }
        }
    }
    out.append(&mut adds);
    out
}

enum Item {
    /// Huecos `a[alo..ahi]`, `b[blo..bhi]` y niveles de anclas que quedan.
    Gap(usize, usize, usize, usize, u8),
    /// `n` coincidencias seguidas desde `(i, j)`.
    Run(usize, usize, usize),
}

fn core<'a>(a: &[&'a str], b: &[&'a str], work: &mut Work) -> Vec<Op> {
    let mut ids: HashMap<&str, u32> = HashMap::new();
    let mut intern = |s: &&'a str| {
        let n = ids.len() as u32;
        *ids.entry(*s).or_insert(n)
    };
    let ia: Vec<u32> = a.iter().map(&mut intern).collect();
    let ib: Vec<u32> = b.iter().map(&mut intern).collect();

    let mut out = Vec::with_capacity(ia.len().max(ib.len()));
    // Pila explícita: el orden de salida es el de lectura y no hay recursión.
    let mut stack = vec![Item::Gap(0, ia.len(), 0, ib.len(), MAX_DEPTH)];
    while let Some(item) = stack.pop() {
        let (mut alo, mut ahi, mut blo, mut bhi, depth) = match item {
            Item::Run(i, j, n) => {
                out.extend((0..n).map(|k| Op::Keep(i + k, j + k)));
                continue;
            }
            Item::Gap(alo, ahi, blo, bhi, depth) => (alo, ahi, blo, bhi, depth),
        };
        while alo < ahi && blo < bhi && ia[alo] == ib[blo] {
            out.push(Op::Keep(alo, blo));
            alo += 1;
            blo += 1;
        }
        let mut suffix = 0;
        while ahi - suffix > alo
            && bhi - suffix > blo
            && ia[ahi - suffix - 1] == ib[bhi - suffix - 1]
        {
            suffix += 1;
        }
        ahi -= suffix;
        bhi -= suffix;
        if suffix > 0 {
            stack.push(Item::Run(ahi, bhi, suffix));
        }
        if alo == ahi || blo == bhi {
            dump(&mut out, alo, ahi, blo, bhi);
        } else if work.take(ahi - alo, bhi - blo) {
            lcs(&ia[alo..ahi], &ib[blo..bhi], alo, blo, &mut out);
        } else if depth == 0 {
            dump(&mut out, alo, ahi, blo, bhi);
        } else {
            let anchors = anchors(&ia, &ib, alo, ahi, blo, bhi);
            if anchors.is_empty() {
                dump(&mut out, alo, ahi, blo, bhi);
                continue;
            }
            // Se apila al revés para procesar de izquierda a derecha.
            let (mut hi_a, mut hi_b) = (ahi, bhi);
            for &(i, j) in anchors.iter().rev() {
                stack.push(Item::Gap(i + 1, hi_a, j + 1, hi_b, depth - 1));
                stack.push(Item::Run(i, j, 1));
                (hi_a, hi_b) = (i, j);
            }
            stack.push(Item::Gap(alo, hi_a, blo, hi_b, depth - 1));
        }
    }
    order_gaps(out)
}

fn dump(out: &mut Vec<Op>, alo: usize, ahi: usize, blo: usize, bhi: usize) {
    out.extend((alo..ahi).map(Op::Del));
    out.extend((blo..bhi).map(Op::Add));
}

/// LCS por programación dinámica (celdas `u32`: un hueco tiene a lo sumo 4M).
fn lcs(a: &[u32], b: &[u32], off_a: usize, off_b: usize, out: &mut Vec<Op>) {
    let (n, m) = (a.len(), b.len());
    let w = m + 1;
    let mut t = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i * w + j] = if a[i] == b[j] {
                t[(i + 1) * w + j + 1] + 1
            } else {
                t[(i + 1) * w + j].max(t[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(Op::Keep(off_a + i, off_b + j));
            i += 1;
            j += 1;
        } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
            out.push(Op::Del(off_a + i));
            i += 1;
        } else {
            out.push(Op::Add(off_b + j));
            j += 1;
        }
    }
    out.extend((i..n).map(|i| Op::Del(off_a + i)));
    out.extend((j..m).map(|j| Op::Add(off_b + j)));
}

/// Elementos únicos en ambos lados, en la subsecuencia creciente más larga (O(n log n)).
fn anchors(
    ia: &[u32],
    ib: &[u32],
    alo: usize,
    ahi: usize,
    blo: usize,
    bhi: usize,
) -> Vec<(usize, usize)> {
    // (veces en a, veces en b, posición en b); solo se consulta, nunca se recorre.
    let mut seen: HashMap<u32, (u32, u32, usize)> = HashMap::new();
    for &id in &ia[alo..ahi] {
        seen.entry(id).or_default().0 += 1;
    }
    for (j, &id) in ib.iter().enumerate().take(bhi).skip(blo) {
        let e = seen.entry(id).or_default();
        e.1 += 1;
        e.2 = j;
    }
    let cand: Vec<(usize, usize)> = (alo..ahi)
        .filter_map(|i| match seen.get(&ia[i]) {
            Some(&(1, 1, j)) => Some((i, j)),
            _ => None,
        })
        .collect();
    let mut tails: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; cand.len()];
    for (k, &(_, j)) in cand.iter().enumerate() {
        let pos = tails.partition_point(|&t| cand[t].1 < j);
        prev[k] = pos.checked_sub(1).map(|p| tails[p]);
        if pos == tails.len() {
            tails.push(k);
        } else {
            tails[pos] = k;
        }
    }
    let mut chain = Vec::with_capacity(tails.len());
    let mut cur = tails.last().copied();
    while let Some(k) = cur {
        chain.push(cand[k]);
        cur = prev[k];
    }
    chain.reverse();
    chain
}

/// Cambios entre dos listas de párrafos: `Del`, `Add` y `Change` con las palabras marcadas.
pub fn lines(a: &[&str], b: &[&str], work: &mut Work) -> Vec<Line> {
    let swapped = a > b;
    let mut out = Vec::new();
    let (mut dels, mut adds) = (Vec::new(), Vec::new());
    for op in align(a, b, work) {
        match op {
            Op::Del(i) => dels.push(i),
            Op::Add(j) => adds.push(j),
            Op::Keep(..) => flush(a, b, swapped, &mut dels, &mut adds, work, &mut out),
        }
    }
    flush(a, b, swapped, &mut dels, &mut adds, work, &mut out);
    out
}

/// Resuelve un hueco: parejas parecidas como `Change`, el resto como `Del` y `Add`.
fn flush(
    a: &[&str],
    b: &[&str],
    swapped: bool,
    dels: &mut Vec<usize>,
    adds: &mut Vec<usize>,
    work: &mut Work,
    out: &mut Vec<Line>,
) {
    let mut pairs = Vec::new();
    if !dels.is_empty() && !adds.is_empty() {
        let x: Vec<&str> = dels.iter().map(|&i| a[i]).collect();
        let y: Vec<&str> = adds.iter().map(|&j| b[j]).collect();
        // El emparejado se decide en la orientación canónica para que sea simétrico.
        pairs = if swapped {
            pair(&y, &x, work)
                .into_iter()
                .map(|(j, i)| (i, j))
                .collect()
        } else {
            pair(&x, &y, work)
        };
    }
    let (mut di, mut ai) = (0, 0);
    for (pd, pa) in pairs {
        for &i in &dels[di..pd] {
            out.push(Line::new(Kind::Del, a[i]));
        }
        for &j in &adds[ai..pa] {
            out.push(Line::new(Kind::Add, b[j]));
        }
        let (old, new) = (a[dels[pd]], b[adds[pa]]);
        // Sin trabajo, `align` puede dejar dos textos iguales en un hueco.
        if old.split_whitespace().eq(new.split_whitespace()) {
            // Solo la sangría de una línea de código: no hay palabra que marcar.
            if old != new {
                out.push(Line::new(Kind::Del, old));
                out.push(Line::new(Kind::Add, new));
            }
        } else {
            out.push(Line::new(Kind::Change, mark(old, new, work)));
        }
        (di, ai) = (pd + 1, pa + 1);
    }
    for &i in &dels[di..] {
        out.push(Line::new(Kind::Del, a[i]));
    }
    for &j in &adds[ai..] {
        out.push(Line::new(Kind::Add, b[j]));
    }
    dels.clear();
    adds.clear();
}

/// Palabras comunes (multiconjunto) entre dos listas de ids ordenadas.
fn common(x: &[u32], y: &[u32]) -> u32 {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < x.len() && j < y.len() {
        match x[i].cmp(&y[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    n
}

/// Emparejado en orden que maximiza el parecido total; solo parejas con
/// 2 * comunes / total >= 0.5. Devuelve índices en `x` e `y`.
fn pair<'a>(x: &[&'a str], y: &[&'a str], work: &mut Work) -> Vec<(usize, usize)> {
    let mut ids: HashMap<&str, u32> = HashMap::new();
    let mut words = |t: &'a str| {
        let mut v: Vec<u32> = t
            .split_whitespace()
            .map(|w| {
                let n = ids.len() as u32;
                *ids.entry(w).or_insert(n)
            })
            .collect();
        v.sort_unstable();
        v
    };
    let wx: Vec<Vec<u32>> = x.iter().map(|t| words(t)).collect();
    let wy: Vec<Vec<u32>> = y.iter().map(|t| words(t)).collect();
    let (p, q) = (wx.len(), wy.len());
    // Coste real: p*q celdas más recorrer las palabras de cada pareja.
    let total_x: usize = wx.iter().map(Vec::len).sum();
    let total_y: usize = wy.iter().map(Vec::len).sum();
    let score = |i: usize, j: usize| -> u32 {
        let total = (wx[i].len() + wy[j].len()) as u32;
        let c = common(&wx[i], &wy[j]);
        if c > 0 && 4 * c >= total {
            2000 * c / total
        } else {
            0
        }
    };
    let cells = p as u64 * (q + total_y) as u64 + q as u64 * total_x as u64;
    if !work.take_cells(cells) {
        // Lineal: el k-ésimo con el k-ésimo, lo normal al retocar muchos seguidos.
        return (0..p.min(q))
            .filter(|&k| score(k, k) > 0)
            .map(|k| (k, k))
            .collect();
    }
    let w = q + 1;
    let mut d = vec![0u32; (p + 1) * w];
    for i in 1..=p {
        for j in 1..=q {
            let s = score(i - 1, j - 1);
            let diag = if s > 0 { d[(i - 1) * w + j - 1] + s } else { 0 };
            d[i * w + j] = d[(i - 1) * w + j].max(d[i * w + j - 1]).max(diag);
        }
    }
    let mut pairs = Vec::new();
    let (mut i, mut j) = (p, q);
    while i > 0 && j > 0 {
        let here = d[i * w + j];
        if here == d[(i - 1) * w + j] {
            i -= 1;
        } else if here == d[i * w + j - 1] {
            j -= 1;
        } else {
            pairs.push((i - 1, j - 1));
            i -= 1;
            j -= 1;
        }
    }
    pairs.reverse();
    pairs
}

enum Seg<'a> {
    Same(Vec<&'a str>),
    Changed(String),
}

/// `b` con las palabras que cambian respecto de `a`: `… plazo de [-30-]{+45+} días …`.
pub fn mark(a: &str, b: &str, work: &mut Work) -> String {
    if a == b {
        return b.to_string();
    }
    let wa: Vec<&str> = a.split_whitespace().collect();
    let wb: Vec<&str> = b.split_whitespace().collect();
    let mut segs: Vec<Seg> = Vec::new();
    let (mut same, mut del, mut add): (Vec<&str>, Vec<&str>, Vec<&str>) = Default::default();
    let close = |segs: &mut Vec<Seg<'_>>, del: &mut Vec<&str>, add: &mut Vec<&str>| {
        if del.is_empty() && add.is_empty() {
            return;
        }
        let mut s = String::new();
        if !del.is_empty() {
            s.push_str(&format!("[-{}-]", del.join(" ")));
        }
        if !add.is_empty() {
            s.push_str(&format!("{{+{}+}}", add.join(" ")));
        }
        segs.push(Seg::Changed(s));
        del.clear();
        add.clear();
    };
    for op in align(&wa, &wb, work) {
        match op {
            Op::Keep(_, j) => {
                if !del.is_empty() || !add.is_empty() {
                    close(&mut segs, &mut del, &mut add);
                }
                same.push(wb[j]);
                continue;
            }
            Op::Del(i) => del.push(wa[i]),
            Op::Add(j) => add.push(wb[j]),
        }
        if !same.is_empty() {
            segs.push(Seg::Same(std::mem::take(&mut same)));
        }
    }
    close(&mut segs, &mut del, &mut add);
    if !same.is_empty() {
        segs.push(Seg::Same(same));
    }
    if segs.iter().all(|s| matches!(s, Seg::Same(_))) {
        // Solo cambian los espacios: no hay palabras que marcar.
        return b.to_string();
    }
    let mut out: Vec<&str> = Vec::new();
    for (k, seg) in segs.iter().enumerate() {
        match seg {
            Seg::Changed(s) => out.push(s),
            Seg::Same(w) => {
                let (before, after) = (k > 0, k + 1 < segs.len());
                let keep = |n: usize| w.len() > n;
                if before && after && keep(2 * CONTEXT) {
                    out.extend(&w[..CONTEXT]);
                    out.push("…");
                    out.extend(&w[w.len() - CONTEXT..]);
                } else if before && !after && keep(CONTEXT) {
                    out.extend(&w[..CONTEXT]);
                    out.push("…");
                } else if !before && after && keep(CONTEXT) {
                    out.push("…");
                    out.extend(&w[w.len() - CONTEXT..]);
                } else {
                    out.extend(w);
                }
            }
        }
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn big() -> Work {
        Work(u64::MAX)
    }

    fn rng(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    fn random_seq(seed: &mut u64, max_len: u64, alphabet: u64) -> Vec<String> {
        let n = rng(seed) % (max_len + 1);
        (0..n)
            .map(|_| format!("w{}", rng(seed) % alphabet))
            .collect()
    }

    fn refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }

    fn check(a: &[&str], b: &[&str], ops: &[Op]) {
        let (mut i, mut j) = (0, 0);
        let mut last_add = false;
        for &op in ops {
            match op {
                Op::Keep(x, y) => {
                    assert_eq!((x, y), (i, j));
                    assert_eq!(a[x], b[y]);
                    i += 1;
                    j += 1;
                    last_add = false;
                }
                Op::Del(x) => {
                    assert_eq!(x, i);
                    assert!(!last_add, "Del después de Add en el mismo hueco");
                    i += 1;
                }
                Op::Add(y) => {
                    assert_eq!(y, j);
                    j += 1;
                    last_add = true;
                }
            }
        }
        assert_eq!((i, j), (a.len(), b.len()));
    }

    fn lcs_len(a: &[&str], b: &[&str]) -> usize {
        let mut t = vec![vec![0; b.len() + 1]; a.len() + 1];
        for i in 0..a.len() {
            for j in 0..b.len() {
                t[i + 1][j + 1] = if a[i] == b[j] {
                    t[i][j] + 1
                } else {
                    t[i][j + 1].max(t[i + 1][j])
                };
            }
        }
        t[a.len()][b.len()]
    }

    fn keeps(ops: &[Op]) -> usize {
        ops.iter().filter(|o| matches!(o, Op::Keep(..))).count()
    }

    #[test]
    fn ejemplo_de_referencia() {
        let m = mark("plazo de 30 días", "plazo de 45 días", &mut big());
        assert_eq!(m, "plazo de [-30-]{+45+} días");
    }

    #[test]
    fn mark_casos_limite() {
        let w = &mut big();
        assert_eq!(mark("10", "12", w), "[-10-]{+12+}");
        assert_eq!(mark("", "v", w), "{+v+}");
        assert_eq!(mark("v", "", w), "[-v-]");
        assert_eq!(mark("a b", "a b", w), "a b");
        assert_eq!(mark("a 30, b", "a 45, b", w), "a [-30,-]{+45,+} b");
        assert_eq!(mark("a b c", "a c", w), "a [-b-] c");
        assert_eq!(mark("a c", "a b c", w), "a {+b+} c");
    }

    #[test]
    fn mark_elide_contexto_lejano() {
        let w = &mut big();
        let largo = |n: usize| {
            (1..=n)
                .map(|i| format!("p{i}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let a = format!("{} x {}", largo(12), largo(12));
        let b = format!("{} y {}", largo(12), largo(12));
        let esperado = "… p5 p6 p7 p8 p9 p10 p11 p12 [-x-]{+y+} p1 p2 p3 p4 p5 p6 p7 p8 …";
        assert_eq!(mark(&a, &b, w), esperado);
        // Medio: más de 16 comunes entre dos cambios.
        let a = format!("x {} x", largo(20));
        let b = format!("y {} y", largo(20));
        let m = mark(&a, &b, w);
        assert!(m.contains("p8 … p13"), "{m}");
    }

    #[test]
    fn mark_simetrico() {
        let w = &mut big();
        assert_eq!(mark("a b c d", "a x c y", w), "a [-b-]{+x+} c [-d-]{+y+}");
        assert_eq!(mark("a x c y", "a b c d", w), "a [-x-]{+b+} c [-y-]{+d+}");
    }

    #[test]
    fn align_basico() {
        let a = ["a", "b", "c"];
        let b = ["a", "x", "c", "d"];
        let ops = align(&a, &b, &mut big());
        assert_eq!(
            ops,
            [
                Op::Keep(0, 0),
                Op::Del(1),
                Op::Add(1),
                Op::Keep(2, 2),
                Op::Add(3)
            ]
        );
    }

    #[test]
    fn aleatorias_integras_simetricas_y_optimas() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        for k in 0..400 {
            let alphabet = [2, 4, 10, 40][k % 4];
            let (sa, sb) = (
                random_seq(&mut seed, 30, alphabet),
                random_seq(&mut seed, 30, alphabet),
            );
            let (a, b) = (refs(&sa), refs(&sb));
            let ab = align(&a, &b, &mut big());
            let ba = align(&b, &a, &mut big());
            check(&a, &b, &ab);
            check(&b, &a, &ba);
            let reflejo = order_gaps(ab.iter().copied().map(flip).collect());
            assert_eq!(ba, reflejo);
            assert_eq!(keeps(&ab), lcs_len(&a, &b));
        }
    }

    #[test]
    fn sin_presupuesto_sigue_siendo_correcto() {
        let mut seed = 42u64;
        for k in 0..200 {
            let (sa, sb) = (
                random_seq(&mut seed, 40, [3, 30][k % 2]),
                random_seq(&mut seed, 40, 30),
            );
            let (a, b) = (refs(&sa), refs(&sb));
            let ab = align(&a, &b, &mut Work(0));
            check(&a, &b, &ab);
            let ba = align(&b, &a, &mut Work(0));
            check(&b, &a, &ba);
            assert_eq!(ba, order_gaps(ab.iter().copied().map(flip).collect()));
        }
        // Sin presupuesto, prefijo y sufijo comunes se conservan; el resto, bloques.
        let ops = align(&["a", "b", "c"], &["a", "x", "c"], &mut Work(0));
        assert_eq!(
            ops,
            [Op::Keep(0, 0), Op::Del(1), Op::Add(1), Op::Keep(2, 2)]
        );
    }

    #[test]
    fn cien_mil_distintos_por_lado() {
        let sa: Vec<String> = (0..100_000).map(|i| format!("a{i}")).collect();
        let sb: Vec<String> = (0..100_000).map(|i| format!("b{i}")).collect();
        let (a, b) = (refs(&sa), refs(&sb));
        let ops = align(&a, &b, &mut big());
        check(&a, &b, &ops);
        assert_eq!(keeps(&ops), 0);
        // Un 10 % cambiado: las anclas únicas recuperan el resto.
        let sc: Vec<String> = (0..100_000)
            .map(|i| {
                if i % 10 == 3 {
                    format!("c{i}")
                } else {
                    format!("a{i}")
                }
            })
            .collect();
        let c = refs(&sc);
        let start = std::time::Instant::now();
        let ops = align(&a, &c, &mut big());
        check(&a, &c, &ops);
        assert_eq!(keeps(&ops), 90_000);
        assert!(start.elapsed().as_secs() < 10);
        let ops = align(&c, &a, &mut big());
        check(&c, &a, &ops);
    }

    #[test]
    fn lines_empareja_parecidos_en_orden() {
        let a = ["igual", "plazo de 30 días hábiles", "uno solo dos", "fin"];
        let b = [
            "igual",
            "otra cosa distinta nueva",
            "plazo de 45 días hábiles",
            "fin",
        ];
        let l = lines(&a, &b, &mut big());
        // Antes de cada pareja van los Add sueltos; los Del sueltos finales, al cierre.
        let esperado = [
            Line::new(Kind::Add, "otra cosa distinta nueva"),
            Line::new(Kind::Change, "plazo de [-30-]{+45+} días hábiles"),
            Line::new(Kind::Del, "uno solo dos"),
        ];
        assert_eq!(l, esperado);
    }

    #[test]
    fn lines_simetrico_y_sin_presupuesto() {
        let mut seed = 7u64;
        let frases = [
            "el plazo es de 30 días",
            "el plazo es de 45 días",
            "pago al contado total",
            "pago al contado parcial",
            "cláusula nueva sin relación",
            "otra cosa muy distinta aquí",
        ];
        for _ in 0..200 {
            let pick = |seed: &mut u64| -> Vec<&str> {
                (0..rng(seed) % 7)
                    .map(|_| frases[(rng(seed) % 6) as usize])
                    .collect()
            };
            let (a, b) = (pick(&mut seed), pick(&mut seed));
            let ab = lines(&a, &b, &mut big());
            let ba = lines(&b, &a, &mut big());
            // Entre pares, el orden es Del y luego Add: se compara cada tramo reflejado.
            let tramos = |l: &[Line], reflejar: bool| -> Vec<Vec<(u8, String)>> {
                let mut v = vec![Vec::new()];
                for x in l {
                    let k = match (x.kind, reflejar) {
                        (Kind::Del, false) | (Kind::Add, true) => 0,
                        (Kind::Add, false) | (Kind::Del, true) => 1,
                        _ => 2,
                    };
                    if k == 2 {
                        v.push(Vec::new());
                    } else if let Some(t) = v.last_mut() {
                        t.push((k, x.text.clone()));
                    }
                }
                v.iter_mut().for_each(|t| t.sort());
                v
            };
            assert_eq!(tramos(&ab, false), tramos(&ba, true));
            assert_eq!(
                ab.iter().filter(|l| l.kind == Kind::Change).count(),
                ba.iter().filter(|l| l.kind == Kind::Change).count()
            );
            let sin = lines(&a, &b, &mut Work(0));
            assert!(
                sin.iter()
                    .all(|l| l.kind != Kind::Change || a.is_empty() || !b.is_empty())
            );
        }
    }
}
