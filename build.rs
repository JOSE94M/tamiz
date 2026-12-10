//! Precompila el vocabulario o200k (assets/o200k_base.tiktoken) en tres tablas
//! binarias que `src/tokens.rs` embebe con `include_bytes!`:
//! - `o200k_bytes.bin`: los bytes de cada token, concatenados por rango;
//! - `o200k_offs.bin`: desplazamientos u32 LE (n + 1) de cada token en lo anterior;
//! - `o200k_table.bin`: tabla hash de direccionamiento abierto, u32 LE por hueco
//!   (rango + 1; 0 = vacío), con la función de `src/bpe_hash.rs`.
//!
//! Así contar tokens no construye ningún `HashMap` al arrancar.

use base64::Engine;
use std::path::PathBuf;

include!("src/bpe_hash.rs");

fn main() {
    println!("cargo:rerun-if-changed=assets/o200k_base.tiktoken");
    println!("cargo:rerun-if-changed=src/bpe_hash.rs");
    let src =
        std::fs::read_to_string("assets/o200k_base.tiktoken").expect("assets/o200k_base.tiktoken");
    let mut bytes = Vec::new();
    let mut offs: Vec<u32> = vec![0];
    for (i, line) in src.lines().enumerate() {
        let (tok, rank) = line.split_once(' ').expect("línea `base64 rango`");
        assert_eq!(
            rank.parse::<usize>().expect("rango"),
            i,
            "rangos contiguos desde 0"
        );
        let tok = base64::engine::general_purpose::STANDARD
            .decode(tok)
            .expect("base64");
        bytes.extend_from_slice(&tok);
        offs.push(u32::try_from(bytes.len()).unwrap());
    }
    let n = offs.len() - 1;
    assert!(n * 2 < SLOTS, "la tabla necesita huecos libres");
    let token = |r: usize| &bytes[offs[r] as usize..offs[r + 1] as usize];
    let mut table = vec![0u32; SLOTS];
    for r in 0..n {
        let mut i = slot_of(token(r));
        while table[i] != 0 {
            assert_ne!(token(table[i] as usize - 1), token(r), "token duplicado");
            i = (i + 1) & (SLOTS - 1);
        }
        table[i] = r as u32 + 1;
    }
    for b in 0..=255u8 {
        assert!((0..n).any(|r| token(r) == [b]), "falta el byte {b}");
    }
    let le = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out.join("o200k_bytes.bin"), &bytes).unwrap();
    std::fs::write(out.join("o200k_offs.bin"), le(&offs)).unwrap();
    std::fs::write(out.join("o200k_table.bin"), le(&table)).unwrap();
}
