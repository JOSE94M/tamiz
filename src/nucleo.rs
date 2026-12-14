//! Interfaz de bytes para incrustar Tamiz (navegador vía WASM u otro anfitrión).
//!
//! Versión [`INTERFAZ`]. Contrato estable: añadir campos sube la versión menor de la
//! documentación; quitar o cambiar uno sube `INTERFAZ`.
//!
//! - Entrada: bytes de un PDF. Sin rutas, red, reloj, hilos ni sistema de archivos.
//! - Mismo orden que la CLI: límites → contenido oculto descartado → riesgo sobre todo el
//!   texto → renderizado → sobre. Riesgo medio o alto bloquea siempre (`--on-injection block`).
//! - Salida: el mismo sobre que `tamiz extract - --format md --on-injection block`, byte a
//!   byte, más datos estructurados. Error y bloqueo no devuelven texto.
//! - Límites comprobados antes de trabajar: tamaño de entrada antes de parsear, páginas
//!   antes de recorrerlas y cada bloque antes de construirlo (escritor acotado).
//! - Capacidades reales en [`capacidades`]: sin `nativo` no hay OCR ni detector por modelo.

use crate::doc::{Doc, texts};
use crate::error::{Code, TzError};
use crate::limits::Limits;
use crate::{render, risk};
use serde_json::{Value, json};

/// Versión del contrato de esta interfaz.
pub const INTERFAZ: u32 = 1;

/// Techos del motor: ninguna opción puede superarlos.
const TECHO_BYTES: usize = 256 << 20;
const TECHO_PAGINAS: u32 = 10_000;
const TECHO_SALIDA: usize = 64 << 20;

/// Límites de un trabajo. Se validan dentro del motor.
#[derive(Clone, Debug)]
pub struct Opciones {
    pub max_bytes: usize,
    pub max_paginas: u32,
    pub max_salida: usize,
}

impl Default for Opciones {
    /// Presupuesto pensado para un navegador: 10 MiB, 100 páginas y 2 MiB de salida.
    fn default() -> Self {
        Opciones {
            max_bytes: 10 << 20,
            max_paginas: 100,
            max_salida: 2 << 20,
        }
    }
}

/// Resultado de un documento aceptado.
#[derive(Debug)]
pub struct Salida {
    /// Sobre completo `<untrusted_document …>`, igual que la CLI con stdin.
    pub sobre: String,
    pub paginas: u32,
    pub tokens: usize,
    pub riesgo: &'static str,
    pub motivos: Vec<&'static str>,
    /// Imágenes no leídas (sin OCR) y sus páginas: pueden contener texto.
    pub imagenes_sin_leer: u32,
    pub paginas_con_imagen: Vec<u32>,
    pub paginas_tenues: Vec<u32>,
    /// Elementos ocultos descartados antes de puntuar (texto invisible, fuera de página…).
    pub ocultos: u32,
}

/// Fallo con el mismo código de salida que la CLI. Sin mensaje del documento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fallo {
    pub codigo: i32,
    pub nombre: &'static str,
}

impl From<Code> for Fallo {
    fn from(c: Code) -> Self {
        Fallo {
            codigo: c.exit(),
            nombre: c.name(),
        }
    }
}

impl From<TzError> for Fallo {
    fn from(e: TzError) -> Self {
        e.code.into()
    }
}

/// Lo que esta compilación sabe hacer.
pub fn capacidades() -> Value {
    let o = Opciones::default();
    json!({
        "interfaz": INTERFAZ,
        "motor": env!("CARGO_PKG_VERSION"),
        "formatos": ["pdf"],
        "ocr": cfg!(feature = "nativo"),
        "detector_modelo": cfg!(feature = "nativo"),
        "firmas_riesgo": true,
        "tokens": "o200k",
        "politica_riesgo": "block",
        "limites_por_defecto": {"max_bytes": o.max_bytes, "max_paginas": o.max_paginas, "max_salida": o.max_salida},
        "techos": {"max_bytes": TECHO_BYTES, "max_paginas": TECHO_PAGINAS, "max_salida": TECHO_SALIDA},
    })
}

/// Extrae un PDF a Markdown en su sobre.
pub fn extraer_pdf(bytes: &[u8], op: &Opciones) -> Result<Salida, Fallo> {
    if op.max_bytes == 0
        || op.max_bytes > TECHO_BYTES
        || op.max_paginas == 0
        || op.max_paginas > TECHO_PAGINAS
        || op.max_salida == 0
        || op.max_salida > TECHO_SALIDA
    {
        return Err(Code::Args.into());
    }
    if bytes.is_empty() {
        return Err(Code::Empty.into());
    }
    if bytes.len() > op.max_bytes {
        return Err(Code::Limit.into());
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err(Code::Unsupported.into());
    }
    let lim = Limits {
        max_file_bytes: op.max_bytes as u64,
        max_pages: Some(op.max_paginas),
        ..Limits::default()
    };
    let mut doc = leer(bytes, &lim)?;
    doc.finalize();
    if !doc.has_content() {
        return Err(Code::Empty.into());
    }
    let r = risk::assess(&doc);
    if r.at_least_medium() {
        return Err(Code::Injection.into());
    }
    let texto = markdown_acotado(&doc, op.max_salida)?;
    let tokens = render::out_tokens(&texto, true);
    let sobre = sobre(&texto, tokens, &r);
    if sobre.len() > op.max_salida {
        return Err(Code::Limit.into());
    }
    Ok(Salida {
        sobre,
        paginas: doc.pages,
        tokens,
        riesgo: r.level,
        motivos: r.reasons.clone(),
        imagenes_sin_leer: r.images,
        paginas_con_imagen: r.image_pages.clone(),
        paginas_tenues: r.faint_pages.clone(),
        ocultos: doc.hidden,
    })
}

/// Con `panic = unwind` un pánico del lector es un fallo de lectura, como en la CLI.
/// En WASM (`panic = abort`) termina la instancia: el anfitrión la descarta.
fn leer(bytes: &[u8], lim: &Limits) -> Result<Doc, Fallo> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::formats::pdf::parse(bytes, lim)
    }))
    .map_err(|_| Fallo::from(Code::Parse))?
    .map_err(Fallo::from)
}

/// `render::render(nodes, Md)` con tope: mide cada bloque antes de construirlo.
fn markdown_acotado(doc: &Doc, max: usize) -> Result<String, Fallo> {
    let mut s = String::new();
    for n in &doc.nodes {
        let sep = if s.is_empty() { 0 } else { 2 };
        let bruto: usize = texts(&n.block).iter().map(|t| t.len()).sum();
        if s.len() + sep + bruto > max {
            return Err(Code::Limit.into());
        }
        let bloque = render::md_block(n);
        if s.len() + sep + bloque.len() + 1 > max {
            return Err(Code::Limit.into());
        }
        if sep > 0 {
            s.push_str("\n\n");
        }
        s.push_str(&bloque);
    }
    s.push('\n');
    Ok(s)
}

/// El sobre de `main::envelope_from` para stdin, Markdown y sin recorte.
fn sobre(texto: &str, tokens: usize, r: &risk::Risk) -> String {
    let mut body = render::esc_text(texto);
    let mut attrs = format!(
        "id=\"{}\" source=\"stdin\" format=\"md\" tokens=\"{tokens}\" risk=\"{}\"",
        risk::envelope_id(&body),
        r.level
    );
    if !r.is_none() {
        attrs.push_str(&format!(" reasons=\"{}\"", r.reasons_csv()));
    }
    if let Some(d) = &r.detector {
        attrs.push_str(&format!(" detector=\"{}\"", render::esc(d)));
    }
    if !body.ends_with('\n') {
        body.push('\n');
    }
    body.push_str("</untrusted_document>\n");
    body.insert_str(0, &format!("<untrusted_document {attrs}>\n"));
    body
}

impl Salida {
    /// Forma serializada para el anfitrión (mensaje del Worker).
    pub fn json(&self) -> Value {
        json!({
            "interfaz": INTERFAZ, "status": "ok", "sobre": self.sobre, "paginas": self.paginas,
            "tokens": self.tokens, "riesgo": self.riesgo, "motivos": self.motivos,
            "imagenes_sin_leer": self.imagenes_sin_leer, "paginas_con_imagen": self.paginas_con_imagen,
            "paginas_tenues": self.paginas_tenues, "ocultos": self.ocultos,
        })
    }
}

impl Fallo {
    pub fn json(&self) -> Value {
        json!({"interfaz": INTERFAZ, "status": if self.codigo == 16 { "blocked" } else { "error" },
               "codigo": self.codigo, "nombre": self.nombre})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(n: &str) -> Vec<u8> {
        std::fs::read(format!("{}/tests/fixtures/{n}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn rechaza_opciones_fuera_de_techo() {
        let pdf = fixture("pdf_multipage.pdf");
        for op in [
            Opciones {
                max_bytes: 0,
                ..Default::default()
            },
            Opciones {
                max_bytes: TECHO_BYTES + 1,
                ..Default::default()
            },
            Opciones {
                max_paginas: 0,
                ..Default::default()
            },
            Opciones {
                max_salida: TECHO_SALIDA + 1,
                ..Default::default()
            },
        ] {
            assert_eq!(extraer_pdf(&pdf, &op).unwrap_err().codigo, 2);
        }
    }

    #[test]
    fn limites_antes_de_trabajar() {
        let pdf = fixture("pdf_multipage.pdf"); // 4 páginas
        assert_eq!(
            extraer_pdf(
                &pdf,
                &Opciones {
                    max_bytes: pdf.len() - 1,
                    ..Default::default()
                }
            )
            .unwrap_err()
            .codigo,
            13
        );
        assert_eq!(
            extraer_pdf(
                &pdf,
                &Opciones {
                    max_paginas: 3,
                    ..Default::default()
                }
            )
            .unwrap_err()
            .codigo,
            13
        );
        assert!(
            extraer_pdf(
                &pdf,
                &Opciones {
                    max_paginas: 4,
                    ..Default::default()
                }
            )
            .is_ok()
        );
        assert_eq!(
            extraer_pdf(
                &pdf,
                &Opciones {
                    max_salida: 64,
                    ..Default::default()
                }
            )
            .unwrap_err()
            .codigo,
            13
        );
        assert_eq!(
            extraer_pdf(b"", &Opciones::default()).unwrap_err().codigo,
            10
        );
        assert_eq!(
            extraer_pdf(b"hola", &Opciones::default())
                .unwrap_err()
                .codigo,
            4
        );
    }

    #[test]
    fn sobre_y_datos() {
        let s = extraer_pdf(&fixture("pdf_multipage.pdf"), &Opciones::default()).unwrap();
        assert!(
            s.sobre.starts_with("<untrusted_document id=\"")
                && s.sobre.contains(" source=\"stdin\" format=\"md\" ")
        );
        assert!(s.sobre.ends_with("</untrusted_document>\n"));
        assert_eq!(s.paginas, 4);
        assert!(s.tokens > 0);
        assert_eq!(capacidades()["interfaz"], INTERFAZ);
    }
}
