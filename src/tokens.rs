//! Conteo BPE nativo (o200k_base, embebido: sin red). Es una estimación:
//! el tokenizador de Claude no es público, pero o200k es un proxy estable.

use std::sync::OnceLock;
use tiktoken_rs::CoreBPE;

static BPE: OnceLock<CoreBPE> = OnceLock::new();

pub fn count(s: &str) -> usize {
    if s.is_empty() {
        return 0;
    }
    BPE.get_or_init(|| tiktoken_rs::o200k_base().expect("embedded o200k_base"))
        .encode_ordinary(s)
        .len()
}
