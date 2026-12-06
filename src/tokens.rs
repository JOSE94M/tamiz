//! Conteo BPE o200k_base nativo y sin red. Es una estimación: el tokenizador
//! de Claude no es público, pero o200k es un proxy estable.
//!
//! Da los mismos conteos que tiktoken (test dorado contra tiktoken-rs) sin su
//! coste de arranque: el vocabulario llega precompilado por `build.rs` como
//! tablas en el propio binario (solo lectura, se paginan bajo demanda), así
//! que no se construye ningún `HashMap` de 200 k entradas en cada ejecución.
//! La pretokenización (regex) y la fusión BPE son las de tiktoken (MIT).

use std::sync::LazyLock;

include!("bpe_hash.rs");

static BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/o200k_bytes.bin"));
static OFFS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/o200k_offs.bin"));
static TABLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/o200k_table.bin"));

/// Patrón de pretokenización o200k_base (tiktoken).
const PATTERN: &str = concat!(
    r#"[^\r\n\p{L}\p{N}]?[\p{Lu}\p{Lt}\p{Lm}\p{Lo}\p{M}]*[\p{Ll}\p{Lm}\p{Lo}\p{M}]+(?i:'s|'t|'re|'ve|'m|'ll|'d)?"#,
    "|",
    r#"[^\r\n\p{L}\p{N}]?[\p{Lu}\p{Lt}\p{Lm}\p{Lo}\p{M}]+[\p{Ll}\p{Lm}\p{Lo}\p{M}]*(?i:'s|'t|'re|'ve|'m|'ll|'d)?"#,
    "|",
    r#"\p{N}{1,3}"#,
    "|",
    r#" ?[^\s\p{L}\p{N}]+[\r\n/]*"#,
    "|",
    r#"\s*[\r\n]+"#,
    "|",
    r#"\s+(?!\S)"#,
    "|",
    r#"\s+"#
);

static RE: LazyLock<fancy_regex::Regex> =
    LazyLock::new(|| fancy_regex::Regex::new(PATTERN).expect("o200k pattern"));

pub fn count(s: &str) -> usize {
    if s.is_empty() {
        return 0;
    }
    let mut n = 0;
    for m in RE.find_iter(s) {
        match m {
            Ok(m) => n += piece_count(m.as_str().as_bytes()),
            // fancy_regex solo falla si agota su límite de retroceso
            // (tiktoken entraría en pánico): estimación determinista.
            Err(_) => return s.len().div_ceil(4),
        }
    }
    n
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap())
}

fn token(r: u32) -> &'static [u8] {
    let r = r as usize;
    &BYTES[u32_at(OFFS, r) as usize..u32_at(OFFS, r + 1) as usize]
}

/// Rango del token con estos bytes exactos.
fn rank(b: &[u8]) -> Option<u32> {
    let mut i = slot_of(b);
    loop {
        match u32_at(TABLE, i) {
            0 => return None,
            v if token(v - 1) == b => return Some(v - 1),
            _ => i = (i + 1) & (SLOTS - 1),
        }
    }
}

fn rank_or_max(b: &[u8]) -> u32 {
    rank(b).unwrap_or(u32::MAX)
}

/// Tokens de un trozo de la pretokenización (`byte_pair_encode` de tiktoken).
fn piece_count(p: &[u8]) -> usize {
    if p.len() == 1 || rank(p).is_some() {
        1
    } else if p.len() < 100 {
        merge_linear(p)
    } else {
        merge_heap(p)
    }
}

/// `_byte_pair_merge`: O(n·m), rápido para trozos cortos.
fn merge_linear(piece: &[u8]) -> usize {
    let mut parts: Vec<(usize, u32)> = Vec::with_capacity(piece.len() + 1);
    let mut min = (u32::MAX, usize::MAX);
    for i in 0..piece.len() - 1 {
        let r = rank_or_max(&piece[i..i + 2]);
        if r < min.0 {
            min = (r, i);
        }
        parts.push((i, r));
    }
    parts.push((piece.len() - 1, u32::MAX));
    parts.push((piece.len(), u32::MAX));
    let get = |parts: &Vec<(usize, u32)>, i: usize| {
        if i + 3 < parts.len() {
            rank_or_max(&piece[parts[i].0..parts[i + 3].0])
        } else {
            u32::MAX
        }
    };
    while min.0 != u32::MAX {
        let i = min.1;
        if i > 0 {
            parts[i - 1].1 = get(&parts, i - 1);
        }
        parts[i].1 = get(&parts, i);
        parts.remove(i + 1);
        min = (u32::MAX, usize::MAX);
        for (i, &(_, r)) in parts[..parts.len() - 1].iter().enumerate() {
            if r < min.0 {
                min = (r, i);
            }
        }
    }
    parts.len() - 1
}

#[derive(PartialEq, Eq)]
struct Merge {
    start: usize,
    rank: u32,
}

impl Ord for Merge {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        o.rank
            .cmp(&self.rank)
            .then_with(|| o.start.cmp(&self.start))
    }
}

impl PartialOrd for Merge {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

struct State {
    prev: usize,
    end: usize,
    next_end: usize,
    next_rank: u32,
}

/// `_byte_pair_merge_large`: O(n log n) con montículo, para trozos largos
/// (evita el coste cuadrático con "palabras" hostiles de miles de bytes).
fn merge_heap(piece: &[u8]) -> usize {
    use std::collections::BinaryHeap;
    let mut state = Vec::with_capacity(piece.len());
    state.push(State {
        prev: usize::MAX,
        end: 1,
        next_end: 2,
        next_rank: u32::MAX,
    });
    let mut heap = BinaryHeap::with_capacity(piece.len());
    for i in 0..piece.len() - 1 {
        if let Some(rank) = rank(&piece[i..i + 2]) {
            heap.push(Merge { start: i, rank });
            state[i].next_rank = rank;
        }
        state.push(State {
            prev: i,
            end: i + 2,
            next_end: i + 3,
            next_rank: u32::MAX,
        });
    }
    let potential =
        |state: &mut Vec<State>, heap: &mut BinaryHeap<Merge>, start: usize, next_end: usize| {
            state[start].next_end = next_end;
            state[start].next_rank = u32::MAX;
            if next_end <= piece.len()
                && let Some(rank) = rank(&piece[start..next_end])
            {
                heap.push(Merge { start, rank });
                state[start].next_rank = rank;
            }
        };
    while let Some(left) = heap.pop() {
        if left.rank == u32::MAX {
            break;
        }
        if left.rank != state[left.start].next_rank {
            continue;
        }
        let left_start = left.start;
        let right_start = state[left_start].end;
        let right_end = state[left_start].next_end;
        let right_next_end = state[right_start].next_end;
        state[left_start].end = right_end;
        potential(&mut state, &mut heap, left_start, right_next_end);
        if right_end < state.len() {
            state[right_end].prev = left_start;
        }
        if left_start > 0 {
            let prev_start = state[left_start].prev;
            potential(&mut state, &mut heap, prev_start, right_end);
        }
        state[right_start].next_rank = u32::MAX;
    }
    let (mut n, mut i) = (0, 0);
    while i < state.len() {
        n += 1;
        i = state[i].end;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Corpus variado y determinista: fixtures de texto, idiomas, código,
    /// trozos largos (rama del montículo) y cadenas Unicode pseudoaleatorias.
    fn corpus() -> Vec<String> {
        let mut v: Vec<String> = [
            "",
            "a",
            "hola mundo, esto es una prueba",
            "El niño comió pingüino en Ñandú: ¿qué tal? ¡Bien!",
            "The quick brown fox jumps over the lazy dog. I'm sure they'll've done it.",
            "東京は日本の首都です。北京是中国的首都。서울은 한국의 수도입니다.",
            "emoji 👨‍👩‍👧‍👦 🇪🇸 🙂🙃 ✔️",
            "fn main() {\n    let x: Vec<u8> = vec![1, 2, 3];\n    println!(\"{x:?}\");\n}\n",
            "1234567890 3.14159 -42 1e10 0xFFee",
            "   \n\n\t  \r\n  trailing   ",
            "\u{200b}\u{feff}zero\u{200d}width",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        v.push("a".repeat(5000));
        v.push("ab".repeat(3000));
        v.push("supercalifragilisticoespialidoso".repeat(40));
        v.push(" ".repeat(4000) + "x");
        v.push("ñ".repeat(800));
        v.push("€$%&/()=?¿".repeat(300));
        for e in std::fs::read_dir("tests/fixtures").unwrap() {
            let p = e.unwrap().path();
            if matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("md" | "txt" | "html" | "csv" | "json")
            ) {
                v.push(String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned());
            }
        }
        let ranges: [(u32, u32); 8] = [
            (0x20, 0x7e),
            (0xa0, 0x24f),
            (0x370, 0x3ff),
            (0x400, 0x4ff),
            (0x600, 0x6ff),
            (0x3040, 0x30ff),
            (0x4e00, 0x9fff),
            (0x1f300, 0x1f64f),
        ];
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..1500 {
            let len = (next() % 200) as usize;
            let s: String = (0..len)
                .map(|_| {
                    let r = next() % 10;
                    if r < 2 {
                        [' ', '\n', '\t', '.', ','][(next() % 5) as usize]
                    } else {
                        let (lo, hi) = ranges[(next() % 8) as usize];
                        char::from_u32(lo + (next() % u64::from(hi - lo + 1)) as u32).unwrap_or('?')
                    }
                })
                .collect();
            v.push(s);
        }
        v
    }

    #[test]
    fn counts_match_tiktoken() {
        let bpe = tiktoken_rs::o200k_base().unwrap();
        for s in corpus() {
            let want = if s.is_empty() {
                0
            } else {
                bpe.encode_ordinary(&s).len()
            };
            assert_eq!(
                count(&s),
                want,
                "{:?}",
                s.chars().take(80).collect::<String>()
            );
        }
    }

    #[test]
    fn table_lookups() {
        assert_eq!(rank(b"!"), Some(0));
        for r in [0u32, 255, 1000, 100_000, 199_997] {
            assert_eq!(rank(token(r)), Some(r));
        }
        assert_eq!(rank(b"\xff\xfe no es un token \x00"), None);
    }
}
