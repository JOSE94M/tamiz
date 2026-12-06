// Hash de la tabla de tokens o200k. Lo comparten `build.rs` (con `include!`,
// que construye la tabla) y `tokens.rs` (que la consulta): tiene que ser la
// misma función a ambos lados. Sin dependencias ni atributos de módulo.

/// Huecos de la tabla de direccionamiento abierto (potencia de 2, ≈ 2,6 × tokens).
pub const SLOTS: usize = 1 << 19;

/// FNV-1a de 64 bits reducido a un hueco.
pub fn slot_of(b: &[u8]) -> usize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &c in b {
        h ^= c as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (h as usize) & (SLOTS - 1)
}
