//! OCR no incluido en esta compilación (`nucleo` sin `nativo`). Misma interfaz que
//! `ocr.rs` para que el lector PDF compile igual; se comporta como la CLI sin `--ocr`:
//! ninguna imagen se lee y sus páginas se avisan como pendientes. `nucleo::capacidades`
//! lo declara.

pub enum Read {
    Skipped,
    Failed,
    Text(Vec<String>),
}

pub struct Gray {
    pub px: Vec<f32>,
    pub w: usize,
    pub h: usize,
}

impl Gray {
    pub fn check(_w: usize, _h: usize) -> Result<(), String> {
        Err(SIN_OCR.into())
    }
}

const SIN_OCR: &str = "OCR not included in this build";

/// Nunca llama a `pixels`: no se decodifica ninguna imagen.
pub fn read_image(
    _lim: &crate::limits::Limits,
    _page: u32,
    _pixels: impl FnOnce() -> Result<Gray, String>,
) -> Read {
    Read::Skipped
}

pub fn decode(_bytes: &[u8]) -> Result<Gray, String> {
    Err(SIN_OCR.into())
}

pub fn block(page: u32, lines: &[String]) -> String {
    let head = if page > 0 {
        format!("[imagen p.{page}, OCR]")
    } else {
        "[imagen, OCR]".to_string()
    };
    std::iter::once(head)
        .chain(lines.iter().cloned())
        .collect::<Vec<_>>()
        .join("\n")
}
