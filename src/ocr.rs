//! Lector de imágenes propio (R-13), solo con `--ocr`. Lee las imágenes que tamiz ya
//! detecta; su texto entra en el documento antes del riesgo, como cualquier otro.
//!
//! Modelo: rol `ocr` de `modelos.json` (formato `lector-v1`, un fichero de ~4 MB), nunca
//! embebido. Topes por imagen: píxeles (`MAX_PIXELS`) y manchas de tinta
//! (`lines::MAX_MANCHAS`); la que los pasa, o no se puede descodificar, queda sin leer.
//! Medidas y decisiones: `docs/research/ocr.md`.

mod auto;

#[derive(Clone, Copy, Debug, clap::ValueEnum, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Document {
    Invoice,
    Contract,
}

enum Layout {
    Plain,
    Auto,
    Document(Document),
}

mod lines;
mod net;
mod scale;

use crate::models::{self, Entry};
use crate::safety::Limits;
use std::sync::OnceLock;

pub const FORMAT: &str = "lector-v1";
/// Un A4 a 600 ppp tiene unos 35 millones de píxeles.
pub const MAX_PIXELS: u64 = 40_000_000;
/// Con menos píxeles de lado no cabe una línea de texto.
const MIN_SIDE: usize = 8;
/// Confianza media mínima de una línea: por debajo suele ser basura (diagramas, fotos).
const MIN_CONFIDENCE: f32 = 0.9;
/// El fichero de pesos mide unos 4 MB.
const MAX_WEIGHTS: u64 = 64 << 20;
/// Columnas de una línea ya escalada: la red cuesta lo que mide. Una línea de A4 a
/// 600 ppp da unas 4000; las más anchas no son texto (o son un ataque) y se saltan.
const MAX_COLS: usize = 8192;
/// Columnas de una imagen entera (~1,5 s): una página densa da unas 150 000.
const MAX_IMAGE_COLS: usize = 400_000;

struct Budget {
    blobs: usize,
    cols: usize,
}

impl Budget {
    fn new() -> Self {
        Self {
            blobs: lines::MAX_MANCHAS,
            cols: MAX_IMAGE_COLS,
        }
    }
}

pub struct Reader {
    net: net::Net,
}

/// El lector del rol `ocr`, cargado una vez por proceso.
pub fn reader() -> Result<&'static Reader, String> {
    static R: OnceLock<Result<Reader, String>> = OnceLock::new();
    R.get_or_init(|| match models::entry("ocr") {
        Entry::NotConfigured => Err("no model for role ocr in the models file".into()),
        Entry::Invalid(e) => Err(e),
        Entry::Model(m) if m.format != FORMAT => Err(format!("unknown formato {}", m.format)),
        Entry::Model(m) => {
            let b = m.verify_file(MAX_WEIGHTS)?;
            net::Net::load(&b)
                .map(|net| Reader { net })
                .ok_or_else(|| "invalid ocr weights".into())
        }
    })
    .as_ref()
    .map_err(String::clone)
}

/// Resultado de `read_image`. Lo que no es `Text` sigue en `UNREAD_IMAGES`.
pub enum Read {
    /// Sin intentar: sin presupuesto o fuera de `--pages`; otra aparición puede leerse.
    Skipped,
    /// Intentada sin texto (error, pánico, tope o nada legible): no se reintenta.
    Failed,
    Text(Vec<String>),
}

/// `--ocr`: lee una imagen si queda presupuesto en el archivo y su página se ha pedido
/// (`page` 0: formato sin páginas). Gasta una lectura aunque falle; un error o un pánico
/// del lector no cortan el documento.
pub fn read_image(lim: &Limits, page: u32, pixels: impl FnOnce() -> Result<Gray, String>) -> Read {
    let left = lim.ocr_left.get();
    if left == 0 || (page > 0 && (page < lim.ocr_pages.0 || page > lim.ocr_pages.1)) {
        return Read::Skipped;
    }
    lim.ocr_left.set(left - 1);
    let Ok(reader) = reader() else {
        return Read::Failed;
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pixels().and_then(|g| {
            if lim.ocr_photo {
                auto::photo(reader, g, lim.ocr_threads)
            } else if lim.ocr_auto {
                auto::read(reader, g, lim.ocr_threads)
            } else {
                reader.read(
                    &g,
                    lim.ocr_threads,
                    &mut Budget::new(),
                    lim.ocr_document.map_or(Layout::Plain, Layout::Document),
                )
            }
        })
    })) {
        Ok(Ok(lines)) if !lines.is_empty() => Read::Text(lines),
        _ => Read::Failed,
    }
}

/// Imagen en escala de grises, de 0 (negro) a 1 (blanco).
pub struct Gray {
    pub px: Vec<f32>,
    pub w: usize,
    pub h: usize,
}

impl Gray {
    /// Comprueba el tamaño antes de reservar nada.
    pub fn check(w: usize, h: usize) -> Result<(), String> {
        if w < MIN_SIDE || h < MIN_SIDE {
            return Err(format!("{w}x{h} pixels: too small"));
        }
        if w as u64 * h as u64 > MAX_PIXELS {
            return Err(format!("{w}x{h} pixels: over the limit of {MAX_PIXELS}"));
        }
        Ok(())
    }
}

/// PNG o JPEG (DOCX, PPTX, `DCTDecode` de PDF), con el tope de píxeles leído de la
/// cabecera antes de descomprimir.
pub fn decode(bytes: &[u8]) -> Result<Gray, String> {
    let open = || {
        image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())
    };
    let (w, h) = open()?.into_dimensions().map_err(|e| e.to_string())?;
    Gray::check(w as usize, h as usize)?;
    let mut r = open()?;
    let mut lim = image::Limits::default();
    lim.max_alloc = Some(MAX_PIXELS * 4);
    r.limits(lim);
    let i = r.decode().map_err(|e| e.to_string())?.into_rgb8();
    let (w, h) = (i.width() as usize, i.height() as usize);
    let px = i
        .pixels()
        .map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0)
        .collect();
    Ok(Gray { px, w, h })
}

impl Reader {
    /// Líneas de texto de la imagen, de arriba abajo. `threads` no cambia la salida.
    fn read(
        &self,
        g: &Gray,
        threads: usize,
        left: &mut Budget,
        layout: Layout,
    ) -> Result<Vec<String>, String> {
        Gray::check(g.w, g.h)?;
        // Las líneas se buscan con medidas pensadas para páginas: una franja baja (una
        // captura de una línea) se completa con blanco por debajo hasta la mitad del ancho.
        let tall = (g.w / 2).min((MAX_PIXELS / g.w as u64) as usize);
        let padded;
        let (p, w, h) = if g.h < tall {
            let mut v = g.px.clone();
            v.resize(g.w * tall, 1.0);
            padded = v;
            (&padded[..], g.w, tall)
        } else {
            (&g.px[..], g.w, g.h)
        };
        let mut boxes = lines::buscar(p, w, h, &mut left.blobs)
            .ok_or_else(|| format!("more than {} ink blobs", lines::MAX_MANCHAS))?;
        let cols =
            |c: &lines::Linea| ((c.x1 - c.x0) as f32 * net::H as f32 / c.h().max(1.0)) as usize;
        boxes.retain(|c| cols(c) <= MAX_COLS);
        let needed = boxes.iter().map(cols).sum::<usize>();
        if needed > left.cols {
            return Err("too much text in one image".into());
        }
        left.cols -= needed;
        let next = std::sync::atomic::AtomicUsize::new(0);
        let res = std::sync::Mutex::new(vec![(String::new(), 0f32); boxes.len()]);
        std::thread::scope(|s| {
            for _ in 0..threads.max(1) {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(c) = boxes.get(i) else { break };
                        let (q, qw, qh) = c.recorte(p, w, h);
                        let (nw, x) = scale::prepare(&q, qw, qh);
                        let r = self.net.read(nw, &x);
                        if let Ok(mut v) = res.lock() {
                            v[i] = r;
                        }
                    }
                });
            }
        });
        let res = res
            .into_inner()
            .map_err(|_| "ocr thread failed".to_string())?;
        let mut accepted: Vec<_> = res
            .into_iter()
            .zip(boxes)
            .filter(|((s, c), _)| *c > MIN_CONFIDENCE && plausible(s))
            .map(|((s, _), line)| (line, s))
            .collect();
        if matches!(layout, Layout::Document(Document::Invoice)) {
            return Ok(invoice_rows(&mut accepted));
        }
        let mut accepted: Vec<_> = accepted
            .into_iter()
            .map(|(line, s)| (line.x0, line.x1, s))
            .collect();
        match layout {
            Layout::Auto => lines::by_column(&mut accepted, w, 5),
            Layout::Document(Document::Contract) => lines::by_column(&mut accepted, w, 3),
            _ => {}
        }
        Ok(accepted.into_iter().map(|(_, _, s)| s).collect())
    }
}

// Mantener el ancla de cada fila fija evita unir filas por solapamiento transitivo.
fn invoice_rows(cells: &mut [(lines::Linea, String)]) -> Vec<String> {
    let center = |c: &lines::Linea| (c.y0 + c.y1 + c.m * (c.x0 + c.x1) as f32) / 2.0;
    cells.sort_by(|a, b| center(&a.0).total_cmp(&center(&b.0)));
    let mut rows = Vec::new();
    let mut start = 0;
    while start < cells.len() {
        let anchor = cells[start].0;
        let mut end = start + 1;
        while end < cells.len() {
            let c = cells[end].0;
            if center(&c) - center(&anchor) > 0.45 * c.h().min(anchor.h()) {
                break;
            }
            end += 1;
        }
        let row = &mut cells[start..end];
        row.sort_by_key(|(c, _)| c.x0);
        rows.push(
            row.iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        );
        start = end;
    }
    rows
}

#[test]
fn invoice_keeps_amounts_with_their_labels() {
    let cell = |x, y, s: &str| {
        (
            lines::Linea {
                x0: x,
                x1: x + 30,
                y0: y,
                y1: y + 12.,
                m: 0.,
            },
            s.to_string(),
        )
    };
    assert_eq!(
        invoice_rows(&mut [
            cell(120, 1., "12,30"),
            cell(0, 4., "Base"),
            cell(0, 19., "Total"),
            cell(120, 17., "14,88")
        ]),
        ["Base 12,30", "Total 14,88"]
    );
}

/// Una línea con una palabra de 3 letras o un número de 2 cifras: lo que no lo tiene
/// en imágenes reales eran trazos de dibujos leídos como símbolos sueltos (`+b a+b / %`).
fn plausible(s: &str) -> bool {
    let run = |f: fn(&char) -> bool, n: usize| {
        s.chars()
            .collect::<Vec<_>>()
            .split(|c| !f(c))
            .any(|w| w.len() >= n)
    };
    run(|c| c.is_alphabetic(), 3) || run(|c| c.is_ascii_digit(), 2)
}

/// Texto de una imagen leída, listo para un bloque: `[imagen p.N, OCR]` y sus líneas.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_checked_before_decoding() {
        assert!(Gray::check(7, 100).is_err());
        assert!(Gray::check(30_000, 30_000).is_err());
        assert!(Gray::check(2480, 3508).is_ok());
        // PNG de 30 000 × 30 000 declarado en la cabecera: se rechaza sin descomprimir.
        let mut ihdr = b"IHDR".to_vec();
        ihdr.extend_from_slice(&30_000u32.to_be_bytes());
        ihdr.extend_from_slice(&30_000u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 0, 0, 0, 0]);
        let mut crc = flate2::Crc::new();
        crc.update(&ihdr);
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0d".to_vec();
        png.extend_from_slice(&ihdr);
        png.extend_from_slice(&crc.sum().to_be_bytes());
        // Un IDAT vacío basta: la cabecera se lee antes de descomprimir nada.
        png.extend_from_slice(b"\0\0\0\0IDAT\x35\xaf\x06\x1e");
        let e = decode(&png).err().unwrap();
        assert!(e.contains("over the limit"), "{e}");
        assert!(decode(b"not an image").is_err());
    }

    #[test]
    fn symbol_soup_is_dropped() {
        for t in ["Universidad Europea", "(1 punto)", "Total: 120", "IVA 21 %"] {
            assert!(plausible(t), "{t}");
        }
        for t in ["+b a+b a+b / / %", "\\ A e / \" p N N", "a4b", "", "7"] {
            assert!(!plausible(t), "{t}");
        }
    }

    #[test]
    fn passes_share_the_ink_limit() {
        let mut px = vec![1.; 100 * 100];
        for y in 40..49 {
            px[y * 100 + 10..y * 100 + 14].fill(0.);
        }
        let mut remaining = 1;
        assert!(lines::buscar(&px, 100, 100, &mut remaining).is_some());
        assert_eq!(remaining, 0);
        assert!(lines::buscar(&px, 100, 100, &mut remaining).is_none());
    }

    #[test]
    fn a_blank_image_has_no_lines() {
        let g = Gray {
            px: vec![1.0; 200 * 100],
            w: 200,
            h: 100,
        };
        assert_eq!(
            lines::buscar(&g.px, g.w, g.h, &mut Budget::new().blobs).map(|l| l.len()),
            Some(0)
        );
    }
}
