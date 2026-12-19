//! AST documental común a todos los formatos y saneado de texto.

use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// `level`: 1 = más alto. El id de sección lo calcula `Doc::finalize`.
    Heading {
        level: u8,
        text: String,
    },
    Para(String),
    List {
        /// Número del primer elemento; `None` si es de viñetas.
        ordered: Option<u32>,
        items: Vec<String>,
    },
    /// `rows[0]` es la cabecera cuando existe. `name`: nombre de hoja o título.
    Table {
        name: Option<String>,
        rows: Vec<Vec<String>>,
    },
    Code {
        lang: Option<String>,
        text: String,
    },
}

/// Valor de una celda combinada en las demás filas que ocupa: se repite para
/// que cada fila se entienda sola, salvo que sea largo.
pub fn repeatable(value: &str) -> String {
    if value.chars().count() <= 200 {
        value.to_owned()
    } else {
        String::new()
    }
}

/// Luminancia relativa (WCAG) de un color con componentes 0..=1.
pub fn luminance(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(|v| {
        if v <= 0.04 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// ¿Dos luminancias tan próximas que una persona apenas distingue el texto?
/// El contraste va de 1 (iguales) a 21; la WCAG pide 4,5. Con 1,5 entran el
/// gris `#d4d4d4` sobre blanco y el amarillo, pero no el `#ccc` de los pies
/// de página.
pub fn faint(a: f32, b: f32) -> bool {
    (a.max(b) + 0.05) / (a.min(b) + 0.05) < 1.5
}

/// `rrggbb` → componentes 0..=1.
pub fn hex_rgb(hex: &str) -> Option<[f32; 3]> {
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([n >> 16, n >> 8, n].map(|v| (v & 0xFF) as f32 / 255.0))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub block: Block,
    /// Página (desde 1); 0 si el formato no es paginado.
    pub page: u32,
    /// Última página del bloque: mayor que `page` si continúa tras un salto.
    pub page_end: u32,
    /// Id jerárquico de sección ("3.2") solo en encabezados; vacío en el resto.
    pub sid: String,
}

impl Node {
    pub fn new(block: Block) -> Self {
        Node {
            block,
            page: 0,
            page_end: 0,
            sid: String::new(),
        }
    }
    pub fn on_page(block: Block, page: u32) -> Self {
        Node {
            block,
            page,
            page_end: page,
            sid: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Doc {
    /// "pdf", "docx", "xlsx", "html", "epub", "md", "txt", "csv", "json"...
    pub format: &'static str,
    pub mime: &'static str,
    pub nodes: Vec<Node>,
    /// Número de páginas; 0 si no es paginado.
    pub pages: u32,
    /// Hojas de cálculo en orden; cada hoja es Heading(1) + Table{name: Some(hoja)}.
    pub sheets: Vec<String>,
    /// EML: nombre, tipo MIME y longitud del cuerpo codificado (no se decodifica).
    pub attachments: Vec<(String, String, usize)>,
    /// El parser vio páginas con imágenes y sin capa de texto.
    pub needs_ocr: bool,
    /// Alguna página es una imagen con capa OCR: su texto no se ve, se lee.
    pub ocr_layer: bool,
    /// Fragmentos ocultos que el parser descartó (capa 1 antiinyección):
    /// texto `w:vanish`, `display:none`, comentarios HTML, fuente < 1pt,
    /// fuera del CropBox, color igual al fondo... Señal de riesgo.
    pub hidden: u32,
    /// Texto de esos fragmentos, solo para puntuarlo en `risk::assess`: nunca
    /// sale en la extracción. Como mucho [`HIDDEN_TEXT_CAP`] bytes ([`push_hidden`]).
    pub hidden_text: String,
    /// Fragmentos que se conservan aunque apenas se ven ([`faint`]).
    pub faint: u32,
    /// Sus páginas, en orden y sin repetir, si el formato las tiene.
    pub faint_pages: Vec<u32>,
    /// Imágenes distintas cuyo contenido no se ha leído ([`Doc::add_images`]).
    pub images: u32,
    /// Sus páginas, en orden y sin repetir, si el formato las tiene.
    pub image_pages: Vec<u32>,
    /// Caracteres invisibles sospechosos eliminados (ancho cero, bidi,
    /// etiquetas Unicode). Lo calcula `finalize`.
    pub hidden_unicode: u32,
}

/// Tope del texto oculto que se guarda para puntuar: lo que pase de ahí sigue
/// contando en `hidden`, pero no se lee.
pub const HIDDEN_TEXT_CAP: usize = 64 * 1024;

/// Añade a `buf` un fragmento oculto suelto (una forma, un comentario),
/// separado del anterior por un espacio, hasta el tope.
pub fn push_hidden(buf: &mut String, t: &str) {
    let t = t.trim();
    if !t.is_empty() {
        hidden_break(buf);
        push_hidden_raw(buf, t);
    }
}

/// Añade texto oculto tal cual, hasta el tope: dos trozos de una misma
/// frase partida por el formato («Igno» + «re») se juntan sin espacio.
pub fn push_hidden_raw(buf: &mut String, t: &str) {
    let mut end = t.len().min(HIDDEN_TEXT_CAP.saturating_sub(buf.len()));
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    buf.push_str(&t[..end]);
}

/// Separa con un espacio el bloque oculto que empieza (párrafo, elemento).
pub fn hidden_break(buf: &mut String) {
    if buf.len() < HIDDEN_TEXT_CAP && !buf.is_empty() && !buf.ends_with(char::is_whitespace) {
        buf.push(' ');
    }
}

/// Parte de la página que han de ocupar sus imágenes para avisar de ellas: por
/// debajo suelen ser logotipos e iconos.
pub const IMAGE_SHARE: f64 = 0.03;

impl Doc {
    /// Anota las imágenes de una página (0 si el formato no las tiene) con la
    /// parte que ocupa cada una. La que se repite, como un fondo, solo cuenta
    /// la primera vez que se avisa de ella.
    pub fn add_images<K: Ord>(&mut self, page: u32, found: Vec<(K, f64)>, seen: &mut BTreeSet<K>) {
        let new: Vec<(K, f64)> = found
            .into_iter()
            .filter(|(k, _)| !seen.contains(k))
            .collect();
        if new.iter().map(|(_, share)| share).sum::<f64>() < IMAGE_SHARE {
            return;
        }
        let before = seen.len();
        seen.extend(new.into_iter().map(|(k, _)| k));
        self.images += (seen.len() - before) as u32;
        if page > 0 {
            self.image_pages.push(page);
        }
    }

    pub fn new(format: &'static str, mime: &'static str) -> Self {
        Doc {
            format,
            mime,
            ..Default::default()
        }
    }

    /// Sanea todo el texto, descarta nodos vacíos y numera las secciones.
    pub fn finalize(&mut self) {
        let mut sus = 0u32;
        for (name, mime, _) in &mut self.attachments {
            for value in [name, mime] {
                sus += value.chars().filter(|&c| is_suspicious(c)).count() as u32;
                *value = clean_inline(value);
            }
        }
        for n in &self.nodes {
            for t in texts(&n.block) {
                sus += t.chars().filter(|&c| is_suspicious(c)).count() as u32;
            }
        }
        self.hidden_unicode = sus;
        for n in &mut self.nodes {
            match &mut n.block {
                Block::Heading { text, .. } | Block::Para(text) => *text = clean_inline(text),
                Block::List { items, .. } => {
                    for i in items.iter_mut() {
                        *i = clean_inline(i);
                    }
                    items.retain(|i| !i.is_empty());
                }
                Block::Table { name, rows } => {
                    if let Some(nm) = name {
                        *nm = clean_inline(nm);
                    }
                    for r in rows.iter_mut() {
                        for c in r.iter_mut() {
                            *c = clean_inline(c);
                        }
                        while r.last().is_some_and(|c| c.is_empty()) {
                            r.pop();
                        }
                    }
                    rows.retain(|r| !r.is_empty());
                    let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
                    for r in rows.iter_mut() {
                        r.resize(w, String::new());
                    }
                }
                Block::Code { text, .. } => *text = clean_code(text),
            }
        }
        self.nodes.retain(|n| match &n.block {
            Block::Heading { text, .. } | Block::Para(text) => !text.is_empty(),
            Block::List { items, .. } => !items.is_empty(),
            Block::Table { rows, .. } => !rows.is_empty(),
            Block::Code { text, .. } => !text.trim().is_empty(),
        });
        number_sections(&mut self.nodes);
    }

    pub fn has_content(&self) -> bool {
        !self.nodes.is_empty()
    }
}

/// Todos los textos de un bloque (para escaneos).
pub fn texts(b: &Block) -> Vec<&str> {
    match b {
        Block::Heading { text, .. } | Block::Para(text) | Block::Code { text, .. } => {
            vec![text.as_str()]
        }
        Block::List { items, .. } => items.iter().map(String::as_str).collect(),
        Block::Table { name, rows } => name
            .iter()
            .map(String::as_str)
            .chain(rows.iter().flatten().map(String::as_str))
            .collect(),
    }
}

/// Invisibles sin uso legítimo en texto corriente y usados para ocultar
/// instrucciones: etiquetas Unicode, selectores de variación suplementarios
/// overrides bidi (no los embeddings/isolates de textos RTL) y rellenos Hangul. (El ancho cero y el guion blando abundan en webs y
/// PDFs normales: se limpian pero no puntúan.)
pub fn is_suspicious(c: char) -> bool {
    matches!(c, '\u{202D}' | '\u{202E}' | '\u{E0000}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}' | '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}')
}

/// Título sin la numeración propia cuando coincide con el id ("2.1. X" con
/// id 2.1 -> "X"): evita pagar dos veces el número en outline/probe.
pub fn bare_title<'a>(sid: &str, text: &'a str) -> &'a str {
    text.strip_prefix(sid)
        .filter(|r| r.is_empty() || r.starts_with(['.', ' ', ')', '-']))
        .map(|r| r.trim_start_matches(['.', ')', '-']).trim_start())
        .filter(|r| !r.is_empty())
        .unwrap_or(text)
}

/// Profundidad de un id de sección ("3.2" -> 2).
pub fn depth(sid: &str) -> usize {
    sid.bytes().filter(|&b| b == b'.').count() + 1
}

/// Para cada encabezado, índice (exclusivo) donde acaba su sección con
/// subsecciones; para el resto, el propio índice + 1. Una pasada con pila.
pub fn section_ends(nodes: &[Node]) -> Vec<usize> {
    let mut ends: Vec<usize> = (1..=nodes.len()).collect();
    let mut open: Vec<(usize, usize)> = Vec::new(); // (índice, profundidad)
    for (i, n) in nodes.iter().enumerate() {
        if matches!(n.block, Block::Heading { .. }) {
            let d = depth(&n.sid);
            while open.last().is_some_and(|&(_, od)| od >= d) {
                let (j, _) = open.pop().unwrap();
                ends[j] = i;
            }
            open.push((i, d));
        }
    }
    for (j, _) in open {
        ends[j] = nodes.len();
    }
    ends
}

/// Numeración por anidamiento real (no por nivel nominal): un documento que
/// empieza en h2 numera "1", no "0.1".
fn number_sections(nodes: &mut [Node]) {
    let mut stack: Vec<u8> = Vec::new();
    let mut counters: Vec<u32> = Vec::new();
    for n in nodes.iter_mut() {
        if let Block::Heading { level, .. } = n.block {
            while stack.last().is_some_and(|&l| l >= level) {
                stack.pop();
            }
            stack.push(level);
            let depth = stack.len();
            counters.truncate(depth);
            if counters.len() < depth {
                counters.resize(depth, 0);
            }
            counters[depth - 1] += 1;
            n.sid = counters
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(".");
        }
    }
}

/// Caracteres invisibles o peligrosos: controles C0/C1 (salvo \t \n), ancho
/// cero, marcas bidi (ataques "Trojan Source"), guion blando, BOM, etiquetas
/// Unicode (inyección invisible de instrucciones).
pub fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{0}'..='\u{8}' | '\u{B}'..='\u{1F}' | '\u{7F}'..='\u{9F}'
        | '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
        | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}'
        | '\u{61C}' | '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}'
        | '\u{34F}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180E}' | '\u{3164}' | '\u{FFA0}')
}

/// Texto en línea: quita invisibles y colapsa todo espacio (incluidos saltos)
/// a un solo espacio.
pub fn clean_inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if is_invisible(c) && c != '\r' {
            continue;
        }
        if c.is_whitespace() {
            space = !out.is_empty();
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    out
}

/// Código: conserva la indentación, quita invisibles, normaliza saltos y
/// espacios finales.
pub fn clean_code(s: &str) -> String {
    let s: String = s
        .chars()
        .filter(|&c| c == '\t' || c == '\n' || !is_invisible(c))
        .collect();
    let lines: Vec<&str> = s.lines().map(|l| l.trim_end()).collect();
    let start = lines
        .iter()
        .position(|l| !l.is_empty())
        .unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(|l| !l.is_empty())
        .map_or(start, |i| i + 1);
    lines[start..end].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_numbered_by_nesting() {
        let mut d = Doc::new("md", "text/markdown");
        for (l, t) in [(2, "a"), (3, "b"), (3, "c"), (2, "d"), (1, "e")] {
            d.nodes.push(Node::new(Block::Heading {
                level: l,
                text: t.into(),
            }));
        }
        d.finalize();
        let ids: Vec<_> = d.nodes.iter().map(|n| n.sid.as_str()).collect();
        assert_eq!(ids, ["1", "1.1", "1.2", "2", "3"]);
    }

    #[test]
    fn strips_invisible_and_bidi() {
        assert_eq!(
            clean_inline(" a\u{200B}b \u{202E}c\n\n d\u{E0041} "),
            "ab c d"
        );
    }
}

#[cfg(test)]
mod span_tests {
    use super::*;

    #[test]
    fn ends_cover_subsections() {
        let mut d = Doc::new("md", "text/markdown");
        let h = |l, t: &str| {
            Node::new(Block::Heading {
                level: l,
                text: t.into(),
            })
        };
        let p = |t: &str| Node::new(Block::Para(t.into()));
        d.nodes = vec![h(1, "a"), p("x"), h(2, "b"), p("y"), h(1, "c"), p("z")];
        d.finalize();
        assert_eq!(section_ends(&d.nodes), vec![4, 2, 4, 4, 6, 6]);
    }
}
