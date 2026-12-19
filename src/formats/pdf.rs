//! PDF: texto por página, limpieza de maquetación y defensa contra texto oculto.
//!
//! Dos fases:
//! 1. **Reescritura** (lopdf, reexportado por pdf-extract): cada página se
//!    aplana a un único flujo de contenido "saneado". Se siguen el modo de
//!    render (`Tr`), los colores (`g/rg/k/sc/scn`), la opacidad (`ca/CA`) y las
//!    capas opcionales apagadas; los XObject de formulario se integran en
//!    línea (con su matriz y fuentes renombradas) y las imágenes se quitan
//!    (solo se anota que existen). Antes de cada operador de texto se inserta
//!    un marcador (un `f` vacío con un color imposible) con su visibilidad y
//!    color; antes de cada relleno, su color RGB. Solo pasan operadores
//!    validados, así pdf-extract no recibe operandos con los que entra en pánico.
//! 2. **Extracción** (pdf-extract `OutputDev`): por glifo se recibe posición,
//!    tamaño y los marcadores. Se descarta lo invisible (fuente efectiva < 1pt,
//!    fuera del CropBox, `Tr 3/7`, opacidad 0, capa apagada, color igual al del
//!    rectángulo de fondo o al blanco del papel) y se cuenta en `doc.hidden`.
//!    Excepción: en una página escaneada sin texto propio, el `Tr 3` sobre la
//!    imagen es la capa que escriben los OCR; se lee y se anota en `ocr_layer`.
//!
//! Luego: líneas → párrafos, cabeceras/pies repetidos, números de página y
//! encabezados por tamaño de letra.

use crate::doc::{Block, Doc, Node, faint, luminance};
use crate::error::{Res, TzError};
use crate::formats::pdf_inflate::{Inflate, prescan_load_streams};
use crate::safety::Limits;
use pdf_extract::content::{Content, Operation};
use pdf_extract::{
    ColorSpace, Dictionary, Document, MediaBox, Object, ObjectId, OutputDev, OutputError,
    Path as PdfPath, PathOp, Stream, Transform,
};
use regex::Regex;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::LazyLock;

/// Tope de operaciones emitidas por página (bombas de XObject anidados).
const OP_BUDGET: usize = 2_000_000;
/// Tope por formulario y por página (suma de sus flujos): limita la memoria
/// temporal que `lopdf::Content::decode` puede amplificar.
const MAX_CONTENT_STREAM_BYTES: u64 = 8 << 20;
const MAX_FORM_DEPTH: usize = 12;
const MAX_RECTS: usize = 4000;
/// Marca del primer componente de color de un marcador de texto.
const TEXT_MARK: f32 = 7.0;
/// Color de relleno que marca una imagen: este valor menos su número en la página.
const IMAGE_MARK: f32 = -2.0;
/// Con menos caracteres visibles, una página con imagen se toma por escaneada.
const SCAN_MAX_CHARS: usize = 20;
/// Con menos píxeles de lado no cabe una letra: rellenos y degradados.
const MIN_IMAGE_SIDE: f32 = 8.0;
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

pub fn parse(bytes: &[u8], lim: &Limits) -> Res<Doc> {
    let mut budget = Inflate::default();
    // lopdf descomprime al cargar los flujos de objetos y de xref: se miden antes.
    prescan_load_streams(bytes, &mut budget)?;
    let mut pdf = match Document::load_mem(bytes) {
        Ok(d) => d,
        Err(e) => {
            if has_encrypt_marker(bytes) {
                return Err(TzError::encrypted());
            }
            return Err(TzError::parse(format!("pdf: {e}")));
        }
    };
    // lopdf ya prueba la contraseña de usuario vacía y, si vale, descifra y
    // quita /Encrypt del trailer. Si sigue cifrado, hace falta contraseña.
    if pdf.is_encrypted() {
        return Err(TzError::encrypted());
    }

    // Todo flujo que lopdf o pdf-extract puedan descomprimir (contenido,
    // formularios, fuentes, CMaps) se mide con tope antes de usarlo. Las
    // imágenes no se decodifican nunca, salvo que se usen como /Contents de
    // una página: la reescritura las leería sin mirar su /Subtype.
    let pages: Vec<(u32, ObjectId)> = pdf.get_pages().into_iter().collect();
    let contents: BTreeSet<ObjectId> = pages
        .iter()
        .flat_map(|&(_, pid)| pdf.get_page_contents(pid))
        .collect();
    let mut content_bytes: BTreeMap<ObjectId, u64> = BTreeMap::new();
    let attached = attachments(&pdf);
    for (id, obj) in &pdf.objects {
        if let Object::Stream(st) = obj
            && !attached.contains(id)
        {
            let image = st.dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok())
                == Some(b"Image".as_slice());
            if !image || contents.contains(id) {
                let subtype = st.dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok());
                let content = contents.contains(id) || subtype == Some(b"Form".as_slice());
                let measured = budget.measure_stream(st)?;
                if content && measured.bytes > MAX_CONTENT_STREAM_BYTES {
                    return Err(content_too_big());
                }
                if contents.contains(id) {
                    content_bytes.insert(*id, measured.bytes);
                }
                if content && measured.invalid_raw {
                    return Err(TzError::parse("pdf: invalid compressed content stream"));
                }
            }
        }
    }

    // Los flujos de una página se unen: cuenta la suma, con repeticiones.
    for &(_, pid) in &pages {
        let ids = pdf.get_page_contents(pid);
        let sum: u64 = ids.iter().filter_map(|id| content_bytes.get(id)).sum();
        if sum > MAX_CONTENT_STREAM_BYTES {
            return Err(content_too_big());
        }
    }

    let off_ocgs = off_ocgs(&pdf);
    let mut col = Collector::default();
    let mut data = Vec::with_capacity(pages.len());
    let mut ocr_layer = false;
    let mut faint_pages = Vec::new();
    let mut doc = Doc::new("pdf", "application/pdf");
    let mut seen_images = BTreeSet::new();
    // `--ocr`: imágenes ya intentadas, y si dieron texto.
    let mut tried = std::collections::BTreeMap::<_, bool>::new();
    for &(num, pid) in &pages {
        let mut info = rewrite_page(&pdf, pid, &off_ocgs);
        let images = std::mem::take(&mut info.images);
        let (crop, has_image) = (info.crop, !images.is_empty());
        col.start(crop);
        if let Some((sid, original)) = install_page(&mut pdf, pid, info) {
            let before = (col.hidden, col.faint, col.hidden_text.len());
            let read = |col: &mut Collector| {
                // Una fuente que falla puede interrumpir esta página.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    pdf_extract::output_doc_page(&pdf, col, num)
                }));
            };
            read(&mut col);
            if col.is_scan_with_ocr() {
                // Segunda lectura, ya sabiendo dónde están las imágenes.
                col.ocr = col.images.iter().map(|i| i.0).collect();
                (col.hidden, col.faint) = (before.0, before.1);
                col.hidden_text.truncate(before.2);
                col.restart();
                read(&mut col);
            }
            // Las siguientes páginas deben resolver recursos sobre el PDF original.
            if let Ok(page) = pdf.get_object_mut(pid) {
                *page = original;
            }
            pdf.objects.remove(&sid);
            if col.faint > before.1 {
                faint_pages.push(num);
            }
        }
        let ocr = col.ocr_chars > 0;
        ocr_layer |= ocr;
        let mut read = Vec::new();
        if !ocr {
            let area = |r: &[f64; 4]| (r[2] - r[0]) * (r[3] - r[1]);
            let found = col
                .images
                .iter()
                .filter_map(|(r, n)| {
                    let image = images.get(*n).filter(|i| i.readable)?;
                    // Una imagen en línea no tiene objeto: es única.
                    let key = image.id.map_or((num, *n as u32, 0), |id| (0, id.0, id.1));
                    let share = area(r) / area(&crop);
                    // Ya intentada en otra página: leída (su texto ya salió) o no.
                    if let Some(&ok) = tried.get(&key) {
                        return (!ok).then_some((key, share));
                    }
                    if let Some(id) = image.id
                        && share >= crate::doc::IMAGE_SHARE
                    {
                        match crate::ocr::read_image(lim, num, || image_gray(&pdf, id)) {
                            crate::ocr::Read::Text(lines) => {
                                tried.insert(key, true);
                                read.push((*r, crate::ocr::block(num, &lines)));
                                return None;
                            }
                            crate::ocr::Read::Failed => {
                                tried.insert(key, false);
                            }
                            crate::ocr::Read::Skipped => {}
                        }
                    }
                    Some((key, share))
                })
                .collect();
            doc.add_images(num, found, &mut seen_images);
        }
        let (mut lines, visible) = col.finish();
        for (r, text) in read {
            // Antes de la primera línea que queda por debajo de lo alto de la imagen.
            let at = lines.iter().position(|l| l.y < r[3]).unwrap_or(lines.len());
            lines.insert(
                at,
                Line {
                    spans: Vec::new(),
                    table: None,
                    ocr: Some(text),
                    text: String::new(),
                    x0: r[0],
                    x1: r[2],
                    y: r[3],
                    size: 0.0,
                    any: 0.0,
                },
            );
        }
        data.push(PageData {
            lines,
            crop,
            has_image,
            visible_chars: visible,
            ocr,
        });
    }

    doc.pages = pages.len() as u32;
    doc.hidden = col.hidden;
    doc.hidden_text = std::mem::take(&mut col.hidden_text);
    doc.faint = col.faint;
    doc.faint_pages = faint_pages;
    doc.needs_ocr = data
        .iter()
        .any(|p| p.has_image && !p.ocr && p.visible_chars < SCAN_MAX_CHARS);
    doc.ocr_layer = ocr_layer;
    build(&mut doc, data);
    Ok(doc)
}

/// Píxeles en gris de un XObject de imagen: JPEG (`DCTDecode`) o muestras de 1 u 8 bits
/// en gris, RGB o CMYK, sin comprimir o con Flate/LZW medidos antes con tope.
fn image_gray(pdf: &Document, id: ObjectId) -> Result<crate::ocr::Gray, String> {
    let e = |x: pdf_extract::Error| x.to_string();
    let st = pdf.get_object(id).and_then(Object::as_stream).map_err(e)?;
    let d = &st.dict;
    let int = |k: &[u8]| d.get(k).ok().and_then(|o| o.as_i64().ok()).unwrap_or(0);
    let (w, h) = (
        int(b"Width").max(0) as usize,
        int(b"Height").max(0) as usize,
    );
    crate::ocr::Gray::check(w, h)?;
    if d.get(b"ImageMask")
        .and_then(Object::as_bool)
        .unwrap_or(false)
    {
        return Err("image mask".into());
    }
    let filters = st.filters().unwrap_or_default();
    // Solo filtros que se miden antes de descomprimir (`pdf_inflate`): con otro detrás,
    // lopdf inflaría el Flate entero antes de fallar.
    if filters.iter().any(|f| {
        !matches!(
            *f,
            b"FlateDecode" | b"LZWDecode" | b"ASCII85Decode" | b"DCTDecode"
        )
    }) {
        return Err("unsupported image filter".into());
    }
    if filters.last() == Some(&b"DCTDecode".as_slice()) {
        if filters.len() > 1 {
            return Err("filters before DCTDecode".into());
        }
        return crate::ocr::decode(&st.content);
    }
    let resolve = |o: &Object| match o {
        Object::Reference(r) => pdf.get_object(*r).ok().cloned(),
        o => Some(o.clone()),
    };
    let space = d.get(b"ColorSpace").ok().and_then(resolve);
    let n = match &space {
        Some(Object::Name(n)) => match n.as_slice() {
            b"DeviceGray" | b"CalGray" => 1,
            b"DeviceRGB" | b"CalRGB" => 3,
            b"DeviceCMYK" => 4,
            _ => 0,
        },
        Some(Object::Array(a)) => match a.first().and_then(|o| o.as_name().ok()) {
            Some(b"CalGray") => 1,
            Some(b"CalRGB") | Some(b"Lab") => 3,
            Some(b"ICCBased") => a
                .get(1)
                .and_then(resolve)
                .and_then(|o| o.as_stream().ok()?.dict.get(b"N").ok()?.as_i64().ok())
                .unwrap_or(0) as usize,
            _ => 0,
        },
        _ => 0,
    };
    let bits = int(b"BitsPerComponent") as usize;
    if !matches!(n, 1 | 3 | 4) || !matches!(bits, 1 | 8) || (bits == 1 && n != 1) {
        return Err("unsupported color space or depth".into());
    }
    let row = (w * n * bits).div_ceil(8);
    let need = row * h;
    // Medido antes de descomprimir: como mucho las muestras y un byte de predictor por fila.
    let measured = Inflate::default()
        .measure_stream(st)
        .map_err(|e| e.msg)?
        .bytes;
    if measured > (need + h + 4096) as u64 {
        return Err("image data larger than its size".into());
    }
    let data = st.decompressed_content().map_err(e)?;
    if data.len() < need {
        return Err("image data shorter than its size".into());
    }
    let invert = d
        .get(b"Decode")
        .and_then(Object::as_array)
        .ok()
        .and_then(|a| a.first()?.as_float().ok())
        .is_some_and(|v| v > 0.5);
    let px = (0..h)
        .flat_map(|y| {
            let r = &data[y * row..(y + 1) * row];
            (0..w).map(move |x| {
                let c = |k: usize| r[x * n + k] as f32 / 255.0;
                let v = match (bits, n) {
                    (1, _) => ((r[x / 8] >> (7 - x % 8)) & 1) as f32,
                    (_, 1) => c(0),
                    (_, 3) => 0.299 * c(0) + 0.587 * c(1) + 0.114 * c(2),
                    _ => (1.0 - (0.3 * c(0) + 0.59 * c(1) + 0.11 * c(2) + c(3))).max(0.0),
                };
                if invert { 1.0 - v } else { v }
            })
        })
        .collect();
    Ok(crate::ocr::Gray { px, w, h })
}

/// Flujos a los que solo se llega como adjunto (`/EF << /F … >>`): nunca se leen.
fn attachments(pdf: &Document) -> BTreeSet<ObjectId> {
    type Ids = BTreeSet<ObjectId>;
    /// `false` si hay demasiado anidamiento para mirarlo todo.
    fn refs(o: &Object, depth: usize, used: &mut Ids, attached: &mut Ids) -> bool {
        let dict = match o {
            Object::Reference(id) => {
                used.insert(*id);
                return true;
            }
            Object::Array(a) => {
                return depth < 100 && a.iter().all(|o| refs(o, depth + 1, used, attached));
            }
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => return true,
        };
        depth < 100
            && dict.iter().all(|(k, v)| match v {
                // Solo con las claves de un adjunto: una fuente llamada `EF`
                // sí se lee.
                Object::Dictionary(files)
                    if k.as_slice() == b"EF"
                        && files.iter().all(|(k, v)| {
                            matches!(k.as_slice(), b"F" | b"UF" | b"DOS" | b"Mac" | b"Unix")
                                && matches!(v, Object::Reference(_))
                        }) =>
                {
                    attached.extend(files.iter().filter_map(|(_, v)| v.as_reference().ok()));
                    true
                }
                _ => refs(v, depth + 1, used, attached),
            })
    }
    let (mut used, mut attached) = (Ids::new(), Ids::new());
    if pdf
        .objects
        .values()
        .all(|o| refs(o, 0, &mut used, &mut attached))
    {
        &attached - &used
    } else {
        Ids::new()
    }
}

fn content_too_big() -> TzError {
    TzError::limit(format!(
        "pdf page content exceeds {} MiB",
        MAX_CONTENT_STREAM_BYTES >> 20
    ))
}

fn has_encrypt_marker(bytes: &[u8]) -> bool {
    bytes.windows(8).any(|w| w == b"/Encrypt")
}

// ───────────────────────── utilidades lopdf ─────────────────────────

fn deref<'a>(doc: &'a Document, mut o: &'a Object) -> Option<&'a Object> {
    for _ in 0..16 {
        match o {
            Object::Reference(id) => o = doc.get_object(*id).ok()?,
            _ => return Some(o),
        }
    }
    None
}

fn dget<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    deref(doc, d.get(key).ok()?)
}

fn ddict<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    dget(doc, d, key)?.as_dict().ok()
}

/// Atributo heredable de página (Resources, MediaBox, CropBox).
fn inherited<'a>(doc: &'a Document, page: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    let mut d = page;
    for _ in 0..32 {
        if let Some(o) = dget(doc, d, key) {
            return Some(o);
        }
        d = ddict(doc, d, b"Parent")?;
    }
    None
}

fn num(o: &Object) -> Option<f32> {
    o.as_float().ok().filter(|f| f.is_finite())
}

fn nums(ops: &[Object]) -> Option<Vec<f32>> {
    ops.iter().map(num).collect()
}

fn rect_of(doc: &Document, o: Option<&Object>) -> Option<[f64; 4]> {
    let a = deref(doc, o?)?.as_array().ok()?;
    if a.len() != 4 {
        return None;
    }
    let v: Vec<f64> = a
        .iter()
        .map(|x| deref(doc, x).and_then(num).map(f64::from))
        .collect::<Option<_>>()?;
    let r = [
        v[0].min(v[2]),
        v[1].min(v[3]),
        v[0].max(v[2]),
        v[1].max(v[3]),
    ];
    (r[2] - r[0] > 1.0 && r[3] - r[1] > 1.0).then_some(r)
}

fn stream_bytes(s: &Stream) -> Option<Cow<'_, [u8]>> {
    if s.filters().is_ok() {
        s.decompressed_content().ok().map(Cow::Owned)
    } else {
        Some(Cow::Borrowed(&s.content))
    }
}

fn decode_ops(raw: &[u8]) -> Vec<Operation> {
    Content::decode(raw).map_or_else(|_| Vec::new(), |c| c.operations)
}

/// Los flujos de `/Contents` son uno solo (ISO 32000-1, 7.8.2): el estado
/// gráfico, y hasta los operandos de un operador, pasan de uno a otro.
fn page_ops(doc: &Document, pid: ObjectId) -> Vec<Operation> {
    /// Operador inexistente: si no aparece al final, lopdf paró antes.
    const END: &str = "TamizEnd";
    let parts: Vec<Cow<[u8]>> = doc
        .get_page_contents(pid)
        .into_iter()
        .filter_map(|id| doc.get_object(id).ok()?.as_stream().ok())
        .filter_map(stream_bytes)
        .collect();
    if let [one] = parts.as_slice() {
        return decode_ops(one);
    }
    let mut joined = Vec::with_capacity(parts.iter().map(|p| p.len() + 1).sum());
    for p in &parts {
        // lopdf no trata NUL ni FF como espacio y pararía en el relleno final.
        let end = p.iter().rposition(|b| !b"\0\t\n\x0c\r ".contains(b));
        joined.extend_from_slice(&p[..end.map_or(0, |i| i + 1)]);
        joined.push(b'\n');
    }
    joined.extend_from_slice(END.as_bytes());
    let mut ops = decode_ops(&joined);
    if ops.pop().is_some_and(|o| o.operator == END) {
        return ops;
    }
    // Un flujo dañado no debe llevarse el texto de los siguientes.
    parts.iter().flat_map(|p| decode_ops(p)).collect()
}

/// Grupos de contenido opcional apagados por defecto (/OCProperties /D /OFF).
fn off_ocgs(doc: &Document) -> BTreeSet<ObjectId> {
    let mut set = BTreeSet::new();
    let off = doc
        .catalog()
        .ok()
        .and_then(|c| ddict(doc, c, b"OCProperties"))
        .and_then(|p| ddict(doc, p, b"D"))
        .and_then(|d| dget(doc, d, b"OFF"))
        .and_then(|o| o.as_array().ok());
    for o in off.into_iter().flatten() {
        if let Ok(id) = o.as_reference() {
            set.insert(id);
        }
    }
    set
}

// ───────────────────────── fase 1: reescritura ─────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Cs {
    Gray,
    Rgb,
    Cmyk,
    Other,
}

#[derive(Clone)]
struct Gs {
    tr: i64,
    fill_cs: Cs,
    fill: Option<[f32; 3]>,
    stroke_cs: Cs,
    stroke: Option<[f32; 3]>,
    fill_a: f32,
    stroke_a: f32,
    font: bool,
}

impl Default for Gs {
    fn default() -> Self {
        Gs {
            tr: 0,
            fill_cs: Cs::Gray,
            fill: Some([0.0; 3]),
            stroke_cs: Cs::Gray,
            stroke: Some([0.0; 3]),
            fill_a: 1.0,
            stroke_a: 1.0,
            font: false,
        }
    }
}

fn to_rgb(cs: Cs, v: &[f32]) -> Option<[f32; 3]> {
    let c = |x: f32| x.clamp(0.0, 1.0);
    match (cs, v.len()) {
        (Cs::Gray, 1) => Some([c(v[0]); 3]),
        (Cs::Rgb, 3) => Some([c(v[0]), c(v[1]), c(v[2])]),
        (Cs::Cmyk, 4) => {
            let k = 1.0 - c(v[3]);
            Some([
                (1.0 - c(v[0])) * k,
                (1.0 - c(v[1])) * k,
                (1.0 - c(v[2])) * k,
            ])
        }
        _ => None,
    }
}

fn op(name: &str, operands: Vec<Object>) -> Operation {
    Operation::new(name, operands)
}

fn reals(v: &[f32]) -> Vec<Object> {
    v.iter().map(|&x| Object::Real(x)).collect()
}

/// Imagen que pinta una página.
struct Image {
    /// `None` si va en línea (`BI`).
    id: Option<ObjectId>,
    /// Se ve y tiene píxeles de sobra para contener una letra.
    readable: bool,
}

struct PageInfo {
    ops: Vec<Operation>,
    fonts: Vec<Object>,
    crop: [f64; 4],
    has_media: bool,
    images: Vec<Image>,
}

struct Rewriter<'a> {
    doc: &'a Document,
    off: &'a BTreeSet<ObjectId>,
    out: Vec<Operation>,
    fonts: Vec<Object>,
    font_ids: BTreeMap<ObjectId, usize>,
    forms: BTreeMap<ObjectId, Rc<Vec<Operation>>>,
    stack: Vec<ObjectId>,
    images: Vec<Image>,
}

fn rewrite_page(doc: &Document, pid: ObjectId, off: &BTreeSet<ObjectId>) -> PageInfo {
    let mut rw = Rewriter {
        doc,
        off,
        out: Vec::new(),
        fonts: Vec::new(),
        font_ids: BTreeMap::new(),
        forms: BTreeMap::new(),
        stack: Vec::new(),
        images: Vec::new(),
    };
    let page = doc.get_dictionary(pid).ok();
    let media = page.and_then(|p| rect_of(doc, inherited(doc, p, b"MediaBox")));
    let crop = page
        .and_then(|p| rect_of(doc, inherited(doc, p, b"CropBox")))
        .map(|c| match media {
            // El área visible es la intersección de ambos.
            Some(m) => [
                c[0].max(m[0]),
                c[1].max(m[1]),
                c[2].min(m[2]),
                c[3].min(m[3]),
            ],
            None => c,
        })
        .filter(|c| c[2] > c[0] && c[3] > c[1])
        .or(media)
        .unwrap_or([0.0, 0.0, 612.0, 792.0]);
    if let Some(p) = page {
        let res = inherited(doc, p, b"Resources").and_then(|o| o.as_dict().ok());
        rw.process(&page_ops(doc, pid), res, Gs::default(), 0, false);
    }
    PageInfo {
        ops: rw.out,
        fonts: rw.fonts,
        crop,
        has_media: media.is_some(),
        images: rw.images,
    }
}

fn install_page(pdf: &mut Document, pid: ObjectId, info: PageInfo) -> Option<(ObjectId, Object)> {
    let mut page = pdf.get_dictionary(pid).ok()?.clone();
    let bytes = Content {
        operations: info.ops,
    }
    .encode()
    .unwrap_or_default();
    let sid = pdf.add_object(Object::Stream(Stream::new(Dictionary::new(), bytes)));
    let mut fonts = Dictionary::new();
    for (i, f) in info.fonts.into_iter().enumerate() {
        fonts.set(format!("TZF{i}"), f);
    }
    let mut res = Dictionary::new();
    res.set("Font", Object::Dictionary(fonts));
    page.set("Contents", Object::Reference(sid));
    page.set("Resources", Object::Dictionary(res));
    if !info.has_media {
        page.set(
            "MediaBox",
            Object::Array(info.crop.iter().map(|&v| Object::Real(v as f32)).collect()),
        );
    }
    let Ok(slot) = pdf.get_object_mut(pid) else {
        pdf.objects.remove(&sid);
        return None;
    };
    Some((sid, std::mem::replace(slot, Object::Dictionary(page))))
}

fn sanitize_font_encoding(font: &mut Object, doc: &Document) {
    let Ok(dict) = font.as_dict_mut() else { return };
    if dget(doc, dict, b"Subtype").and_then(|o| o.as_name().ok()) == Some(b"Type0") {
        let valid_descendant = dget(doc, dict, b"DescendantFonts")
            .and_then(|o| o.as_array().ok())
            .and_then(|a| a.first())
            .and_then(|o| deref(doc, o))
            .and_then(|o| o.as_dict().ok())
            .is_some();
        let valid_encoding = matches!(dget(doc, dict, b"Encoding"), Some(Object::Stream(_)))
            || matches!(
                dget(doc, dict, b"Encoding").and_then(|o| o.as_name().ok()),
                Some(b"Identity-H" | b"Identity-V"),
            );
        if !valid_descendant || !valid_encoding {
            // pdf-extract exige estructuras CID completas y paniquea si faltan.
            *font = Object::Dictionary(Dictionary::from_iter([
                (b"Type".to_vec(), Object::Name(b"Font".to_vec())),
                (b"Subtype".to_vec(), Object::Name(b"Type1".to_vec())),
                (b"BaseFont".to_vec(), Object::Name(b"Helvetica".to_vec())),
                (
                    b"Encoding".to_vec(),
                    Object::Name(b"WinAnsiEncoding".to_vec()),
                ),
            ]));
        }
        return;
    }
    let Ok(encoding) = dict.get(b"Encoding") else {
        return;
    };
    match encoding {
        Object::Name(name)
            if !matches!(
                name.as_slice(),
                b"MacRomanEncoding" | b"MacExpertEncoding" | b"WinAnsiEncoding"
            ) =>
        {
            // pdf-extract hace panic ante nombres de Encoding desconocidos.
            // Quitar el valor conserva el fallback PDF de la fuente.
            dict.remove(b"Encoding");
        }
        Object::Dictionary(enc) => {
            if let Ok(Object::Name(base)) = enc.get(b"BaseEncoding")
                && !matches!(
                    base.as_slice(),
                    b"MacRomanEncoding" | b"MacExpertEncoding" | b"WinAnsiEncoding"
                )
            {
                let mut enc = enc.clone();
                enc.set("BaseEncoding", Object::Name(b"WinAnsiEncoding".to_vec()));
                dict.set("Encoding", Object::Dictionary(enc));
            }
        }
        _ => {}
    }
}

impl<'a> Rewriter<'a> {
    fn emit(&mut self, name: &str, operands: Vec<Object>) {
        self.out.push(op(name, operands));
    }

    fn process(
        &mut self,
        ops: &[Operation],
        res: Option<&'a Dictionary>,
        gs: Gs,
        depth: usize,
        oc_hidden: bool,
    ) {
        let mut gs = gs;
        let mut saved: Vec<Gs> = Vec::new();
        let mut skipped_q = 0usize;
        // Pila de contenido marcado: true si abre una capa apagada.
        let mut mc: Vec<bool> = Vec::new();
        for o in ops {
            if self.out.len() >= OP_BUDGET {
                break;
            }
            let a = o.operands.as_slice();
            let hidden_layer = oc_hidden || mc.iter().any(|&h| h);
            match o.operator.as_str() {
                "q" => {
                    if saved.len() >= 1000 {
                        skipped_q += 1;
                    } else {
                        saved.push(gs.clone());
                        self.emit("q", vec![]);
                    }
                }
                "Q" => {
                    if skipped_q > 0 {
                        skipped_q -= 1;
                    } else if let Some(s) = saved.pop() {
                        gs = s;
                        self.emit("Q", vec![]);
                    }
                }
                "BT" | "ET" | "T*" | "h" => self.emit(&o.operator, vec![]),
                "cm" | "Tm" | "c" if nums(a).is_some_and(|v| v.len() == 6) => {
                    self.emit(&o.operator, a.to_vec())
                }
                "Td" | "TD" | "m" | "l" if nums(a).is_some_and(|v| v.len() == 2) => {
                    self.emit(&o.operator, a.to_vec())
                }
                "v" | "y" | "re" if nums(a).is_some_and(|v| v.len() == 4) => {
                    self.emit(&o.operator, a.to_vec())
                }
                "Tc" | "Tw" | "Tz" | "TL" | "Ts" if nums(a).is_some_and(|v| v.len() == 1) => {
                    self.emit(&o.operator, a.to_vec())
                }
                "Tr" => {
                    if let Some(v) = a.first().and_then(num) {
                        gs.tr = v as i64;
                    }
                }
                "Tf" => {
                    let size = a.get(1).and_then(num);
                    let new = a
                        .first()
                        .and_then(|n| n.as_name().ok())
                        .and_then(|n| self.font(res, n));
                    match (new, size) {
                        (Some(n), Some(s)) => {
                            gs.font = true;
                            self.emit("Tf", vec![Object::Name(n), Object::Real(s)]);
                        }
                        _ => gs.font = false,
                    }
                }
                "Tj" if matches!(a.first(), Some(Object::String(..))) => {
                    self.text(&gs, hidden_layer, op("Tj", a[..1].to_vec()))
                }
                "TJ" if matches!(a.first(), Some(Object::Array(_))) => {
                    self.text(&gs, hidden_layer, op("TJ", a[..1].to_vec()))
                }
                "'" if matches!(a.first(), Some(Object::String(..))) => {
                    self.emit("T*", vec![]);
                    self.text(&gs, hidden_layer, op("Tj", a[..1].to_vec()));
                }
                "\"" if a.len() == 3
                    && num(&a[0]).is_some()
                    && num(&a[1]).is_some()
                    && matches!(a[2], Object::String(..)) =>
                {
                    self.emit("Tw", vec![a[0].clone()]);
                    self.emit("Tc", vec![a[1].clone()]);
                    self.emit("T*", vec![]);
                    self.text(&gs, hidden_layer, op("Tj", vec![a[2].clone()]));
                }
                "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                    if hidden_layer || gs.fill_a < 0.05 {
                        self.emit("n", vec![]);
                    } else {
                        let c = gs.fill.map_or(vec![-1.0], |c| c.to_vec());
                        self.emit("sc", reals(&c));
                        self.emit("f", vec![]);
                    }
                }
                "S" | "s" | "n" => self.emit("n", vec![]),
                "g" | "rg" | "k" | "G" | "RG" | "K" => {
                    let cs = match o.operator.as_str() {
                        "g" | "G" => Cs::Gray,
                        "rg" | "RG" => Cs::Rgb,
                        _ => Cs::Cmyk,
                    };
                    let c = nums(a).and_then(|v| to_rgb(cs, &v));
                    if o.operator
                        .chars()
                        .next()
                        .is_some_and(|ch| ch.is_lowercase())
                    {
                        (gs.fill_cs, gs.fill) = (cs, c);
                    } else {
                        (gs.stroke_cs, gs.stroke) = (cs, c);
                    }
                }
                "cs" | "CS" => {
                    let cs = a
                        .first()
                        .and_then(|n| n.as_name().ok())
                        .map_or(Cs::Other, |n| self.colorspace(res, n));
                    let c = match cs {
                        Cs::Gray => Some([0.0; 3]),
                        Cs::Rgb => Some([0.0; 3]),
                        Cs::Cmyk => Some([0.0; 3]),
                        Cs::Other => None,
                    };
                    if o.operator == "cs" {
                        (gs.fill_cs, gs.fill) = (cs, c);
                    } else {
                        (gs.stroke_cs, gs.stroke) = (cs, c);
                    }
                }
                "sc" | "scn" => gs.fill = nums(a).and_then(|v| to_rgb(gs.fill_cs, &v)),
                "SC" | "SCN" => gs.stroke = nums(a).and_then(|v| to_rgb(gs.stroke_cs, &v)),
                "gs" => {
                    let st = a.first().and_then(|n| n.as_name().ok()).and_then(|n| {
                        res.and_then(|r| ddict(self.doc, r, b"ExtGState"))
                            .and_then(|e| ddict(self.doc, e, n))
                    });
                    if let Some(st) = st {
                        if let Some(v) = dget(self.doc, st, b"ca").and_then(num) {
                            gs.fill_a = v;
                        }
                        if let Some(v) = dget(self.doc, st, b"CA").and_then(num) {
                            gs.stroke_a = v;
                        }
                    }
                }
                "BDC" | "BMC" => {
                    let off = o.operator == "BDC"
                        && a.first().and_then(|t| t.as_name().ok()) == Some(b"OC".as_slice())
                        && a.get(1).is_some_and(|p| self.oc_off(res, p));
                    mc.push(off);
                }
                "EMC" => {
                    mc.pop();
                }
                "Do" => {
                    if let Some(n) = a.first().and_then(|n| n.as_name().ok()) {
                        self.xobject(res, n, &gs, depth, hidden_layer);
                    }
                }
                "BI" => {
                    self.image(None, !hidden_layer);
                }
                // Un sombreado pinta toda la zona de recorte: fondo desconocido.
                "sh" => self.unknown_background(-1e5, -1e5, 2e5, 2e5, -1.0),
                _ => {}
            }
        }
        for _ in 0..saved.len() {
            self.emit("Q", vec![]);
        }
    }

    /// Las imágenes (cuadrado unidad bajo la CTM) y los sombreados son fondo
    /// de color desconocido: el texto encima no se compara con el blanco.
    fn unknown_background(&mut self, x: f32, y: f32, w: f32, h: f32, mark: f32) {
        self.emit("re", reals(&[x, y, w, h]));
        self.emit("sc", reals(&[mark]));
        self.emit("f", vec![]);
    }

    fn image(&mut self, id: Option<ObjectId>, readable: bool) {
        let mark = IMAGE_MARK - self.images.len() as f32;
        self.unknown_background(0.0, 0.0, 1.0, 1.0, mark);
        self.images.push(Image { id, readable });
    }

    /// Marcador de visibilidad + operador de texto.
    fn text(&mut self, gs: &Gs, hidden_layer: bool, show: Operation) {
        if !gs.font {
            return;
        }
        let tr = if (0..=7).contains(&gs.tr) { gs.tr } else { 0 };
        let fill_vis = matches!(tr, 0 | 2 | 4 | 6) && gs.fill_a > 0.05;
        let stroke_vis = matches!(tr, 1 | 2 | 5 | 6) && gs.stroke_a > 0.05;
        let vis = !hidden_layer && (fill_vis || stroke_vis);
        let color = match (fill_vis, stroke_vis) {
            (true, true) if gs.fill != gs.stroke => None,
            (true, _) => gs.fill,
            (false, true) => gs.stroke,
            _ => None,
        };
        let c = color.unwrap_or([-1.0; 3]);
        // 2: invisible solo por el modo de render, como una capa OCR.
        let vis = match (hidden_layer, tr) {
            (false, 3) => 2.0,
            _ if vis => 1.0,
            _ => 0.0,
        };
        let alpha = if fill_vis { gs.fill_a } else { gs.stroke_a };
        self.emit("sc", reals(&[TEXT_MARK, vis, c[0], c[1], c[2], alpha]));
        self.emit("f", vec![]);
        self.out.push(show);
    }

    fn font(&mut self, res: Option<&'a Dictionary>, name: &[u8]) -> Option<Vec<u8>> {
        let fonts = ddict(self.doc, res?, b"Font")?;
        let idx = match fonts.get(name).ok()? {
            Object::Reference(id) => match self.font_ids.get(id) {
                Some(&i) => i,
                None => {
                    let mut font = deref(self.doc, &Object::Reference(*id))?.clone();
                    sanitize_font_encoding(&mut font, self.doc);
                    self.fonts.push(font);
                    self.font_ids.insert(*id, self.fonts.len() - 1);
                    self.fonts.len() - 1
                }
            },
            Object::Dictionary(d) if self.fonts.len() < 10_000 => {
                let mut font = Object::Dictionary(d.clone());
                sanitize_font_encoding(&mut font, self.doc);
                self.fonts.push(font);
                self.fonts.len() - 1
            }
            _ => return None,
        };
        Some(format!("TZF{idx}").into_bytes())
    }

    fn colorspace(&self, res: Option<&'a Dictionary>, name: &[u8]) -> Cs {
        match name {
            b"DeviceGray" | b"G" => return Cs::Gray,
            b"DeviceRGB" | b"RGB" => return Cs::Rgb,
            b"DeviceCMYK" | b"CMYK" => return Cs::Cmyk,
            b"Pattern" => return Cs::Other,
            _ => {}
        }
        let Some(o) = res
            .and_then(|r| ddict(self.doc, r, b"ColorSpace"))
            .and_then(|d| dget(self.doc, d, name))
        else {
            return Cs::Other;
        };
        let family = |n: &[u8]| match n {
            b"DeviceGray" | b"CalGray" => Cs::Gray,
            b"DeviceRGB" | b"CalRGB" => Cs::Rgb,
            b"DeviceCMYK" => Cs::Cmyk,
            _ => Cs::Other,
        };
        match o {
            Object::Name(n) => family(n),
            Object::Array(arr) => match arr.first().and_then(|n| n.as_name().ok()) {
                Some(b"ICCBased") => {
                    let n = arr
                        .get(1)
                        .and_then(|s| deref(self.doc, s))
                        .and_then(|s| s.as_stream().ok())
                        .and_then(|s| s.dict.get(b"N").ok())
                        .and_then(num);
                    match n.map(|n| n as i64) {
                        Some(1) => Cs::Gray,
                        Some(3) => Cs::Rgb,
                        Some(4) => Cs::Cmyk,
                        _ => Cs::Other,
                    }
                }
                Some(n) => family(n),
                None => Cs::Other,
            },
            _ => Cs::Other,
        }
    }

    /// `/OC /Nombre` en BDC: ¿apunta a un OCG apagado por defecto?
    fn oc_off(&self, res: Option<&'a Dictionary>, prop: &Object) -> bool {
        let id = match prop {
            Object::Name(n) => res
                .and_then(|r| ddict(self.doc, r, b"Properties"))
                .and_then(|p| p.get(n).ok())
                .and_then(|o| o.as_reference().ok()),
            Object::Reference(id) => Some(*id),
            _ => None,
        };
        id.is_some_and(|id| self.off.contains(&id))
    }

    fn xobject(
        &mut self,
        res: Option<&'a Dictionary>,
        name: &[u8],
        gs: &Gs,
        depth: usize,
        hidden_layer: bool,
    ) {
        let Some(xd) = res.and_then(|r| ddict(self.doc, r, b"XObject")) else {
            return;
        };
        let Ok(raw) = xd.get(name) else { return };
        let id = raw.as_reference().ok();
        let Some(stream) = deref(self.doc, raw).and_then(|o| o.as_stream().ok()) else {
            return;
        };
        match stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|s| s.as_name().ok())
        {
            Some(b"Image") => {
                let side = |k: &[u8]| dget(self.doc, &stream.dict, k).and_then(num);
                let small = |k: &[u8]| side(k).is_some_and(|v| v < MIN_IMAGE_SIDE);
                let readable = !hidden_layer && !small(b"Width") && !small(b"Height");
                self.image(id, readable);
            }
            Some(b"Form") => {
                if depth >= MAX_FORM_DEPTH || id.is_some_and(|id| self.stack.contains(&id)) {
                    return;
                }
                let ops = match id.and_then(|id| self.forms.get(&id).cloned()) {
                    Some(ops) => ops,
                    None => {
                        let Some(ops) = stream_bytes(stream).map(|b| decode_ops(&b)) else {
                            return;
                        };
                        let ops = Rc::new(ops);
                        if let Some(id) = id {
                            self.forms.insert(id, ops.clone());
                        }
                        ops
                    }
                };
                let fres = ddict(self.doc, &stream.dict, b"Resources").or(res);
                let oc = stream
                    .dict
                    .get(b"OC")
                    .ok()
                    .is_some_and(|p| self.oc_off(None, p));
                self.emit("q", vec![]);
                if let Some(m) = dget(self.doc, &stream.dict, b"Matrix")
                    .and_then(|m| m.as_array().ok())
                    .and_then(|m| nums(m))
                    .filter(|m| m.len() == 6)
                {
                    self.emit("cm", reals(&m));
                }
                if let Some(id) = id {
                    self.stack.push(id);
                }
                self.process(&ops, fres, gs.clone(), depth + 1, hidden_layer || oc);
                if id.is_some() {
                    self.stack.pop();
                }
                self.emit("Q", vec![]);
            }
            _ => {}
        }
    }
}

// ───────────────────────── fase 2: extracción ─────────────────────────

#[derive(Debug, Clone)]
struct Line {
    // Byte offsets and visible glyph edges, discarded when the page finishes.
    spans: Vec<(usize, f64, f64)>,
    table: Option<Vec<Vec<String>>>,
    /// Texto leído de una imagen con `--ocr`: va en su propio bloque, como una tabla.
    ocr: Option<String>,
    text: String,
    x0: f64,
    x1: f64,
    y: f64,
    /// Tamaño de las letras/dígitos de la línea (no de viñetas ni símbolos,
    /// que a menudo vienen de otra fuente más grande).
    size: f64,
    /// Tamaño máximo de cualquier glifo (respaldo si no hay alfanuméricos).
    any: f64,
}

#[derive(Default)]
struct Collector {
    crop: [f64; 4],
    rects: Vec<([f64; 4], Option<[f32; 3]>)>,
    vis: bool,
    /// Texto en `Tr 3` fuera de capas apagadas.
    mode3: bool,
    /// Imágenes de la página, recortadas al CropBox, con su número.
    images: Vec<([f64; 4], usize)>,
    /// Segunda lectura de una página escaneada: sus imágenes.
    ocr: Vec<[f64; 4]>,
    /// Caracteres `Tr 3` que se verían si no fuera por el modo.
    mode3_chars: usize,
    ocr_chars: usize,
    color: Option<[f32; 3]>,
    /// Opacidad del texto.
    alpha: f32,
    cur: Option<Line>,
    lines: Vec<Line>,
    visible: usize,
    /// y de la racha oculta en curso (para contar una vez por fragmento).
    run: Option<f64>,
    hidden: u32,
    /// Texto de lo descartado, para puntuarlo (`Doc::hidden_text`), y dónde
    /// acabó su último carácter (y, x final) para separar palabras.
    hidden_text: String,
    hidden_end: Option<(f64, f64)>,
    /// Como `run`, para el texto que apenas se ve.
    faint_run: Option<f64>,
    faint: u32,
}

impl Collector {
    fn start(&mut self, crop: [f64; 4]) {
        self.crop = crop;
        self.ocr.clear();
        self.ocr_chars = 0;
        self.restart();
    }

    /// Guarda un carácter oculto, con un espacio si cambia de línea o hay hueco.
    /// Como en `output_character`, un NaN cuenta como cambio de línea.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn keep_hidden(&mut self, x: f64, y: f64, adv: f64, ys: f64, blank: bool, ch: &str) {
        // Sin carácter anterior en esta página (o en esta lectura), separa.
        let gap = match self.hidden_end {
            Some((ly, lx)) => !((ly - y).abs() <= 0.5 * ys.max(1.0)) || x - lx > 0.15 * ys,
            None => true,
        };
        if blank || gap {
            crate::doc::hidden_break(&mut self.hidden_text);
        }
        if !blank {
            // Una ligadura que no cabe entera no se corta: se deja fuera.
            let s = ligature(ch);
            if self.hidden_text.len() + s.len() <= crate::doc::HIDDEN_TEXT_CAP {
                self.hidden_text.push_str(s);
            }
        }
        let end = if adv.is_finite() { x + adv.max(0.0) } else { x };
        self.hidden_end = Some((y, end));
    }

    /// Estado de una lectura de la página.
    fn restart(&mut self) {
        self.rects.clear();
        self.images.clear();
        self.mode3_chars = 0;
        self.mode3 = false;
        self.vis = true;
        self.color = None;
        self.alpha = 1.0;
        self.faint_run = None;
        self.cur = None;
        self.lines.clear();
        self.visible = 0;
        self.run = None;
        self.hidden_end = None;
    }

    fn finish(&mut self) -> (Vec<Line>, usize) {
        self.flush();
        (page_tables(std::mem::take(&mut self.lines)), self.visible)
    }

    fn flush(&mut self) {
        if let Some(mut l) = self.cur.take() {
            let t = l.text.trim_end().len();
            l.text.truncate(t);
            if l.size <= 0.0 {
                l.size = l.any;
            }
            if !l.text.is_empty() {
                self.lines.push(l);
            }
        }
    }

    /// Página sin texto propio, cubierta en su mayor parte por imágenes y con
    /// texto en `Tr 3`: así dejan su resultado Tesseract, ocrmypdf y Acrobat.
    fn is_scan_with_ocr(&self) -> bool {
        let c = self.crop;
        let covered: f64 = self
            .images
            .iter()
            .map(|(r, _)| (r[2] - r[0]) * (r[3] - r[1]))
            .sum();
        self.visible < SCAN_MAX_CHARS
            && self.mode3_chars > 0
            && covered > 0.5 * (c[2] - c[0]) * (c[3] - c[1])
    }

    fn outside(&self, x: f64, y: f64) -> bool {
        let c = self.crop;
        !(x >= c[0] - 1.0 && x <= c[2] + 1.0 && y >= c[1] - 1.0 && y <= c[3] + 1.0)
    }

    /// Color del fondo bajo el glifo: el último rectángulo relleno que lo
    /// contiene, o el papel blanco. `None` si no se sabe.
    fn background(&self, x: f64, y: f64) -> Option<[f32; 3]> {
        self.rects
            .iter()
            .rev()
            .find(|(r, _)| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3])
            .map_or(Some(WHITE), |r| r.1)
    }
}

/// Cajas que rellena un trayecto: cada `re` y la envolvente de cada subtrayecto
/// que la llena casi entera (rectángulos a mano, píldoras, círculos). Un trazo
/// fino o un triángulo no hacen de fondo de lo que queda fuera de ellos.
fn filled_boxes(path: &PdfPath) -> Vec<(f64, f64, f64, f64)> {
    let mut out = Vec::new();
    let mut sub: Vec<(f64, f64)> = Vec::new();
    let close = |sub: &mut Vec<(f64, f64)>| {
        let pts = std::mem::take(sub);
        let (mut lo, mut hi) = (pts.first().copied().unwrap_or_default(), (0.0, 0.0));
        hi = pts.first().copied().unwrap_or(hi);
        let mut area = 0.0;
        for (i, &(x, y)) in pts.iter().enumerate() {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
            let (nx, ny) = pts[(i + 1) % pts.len()];
            area += x * ny - nx * y;
        }
        let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
        if pts.len() > 2 && area.abs() / 2.0 > 0.7 * w * h {
            Some((lo.0, lo.1, w, h))
        } else {
            None
        }
    };
    for op in &path.ops {
        match *op {
            PathOp::MoveTo(x, y) => {
                out.extend(close(&mut sub));
                sub.push((x, y));
            }
            PathOp::LineTo(x, y) => sub.push((x, y)),
            // Los puntos de control bastan para estimar el área.
            PathOp::CurveTo(a, b, c, d, x, y) => sub.extend([(a, b), (c, d), (x, y)]),
            PathOp::Rect(x, y, w, h) => out.push((x, y, w, h)),
            PathOp::Close => {}
        }
    }
    out.extend(close(&mut sub));
    out
}

fn ligature(s: &str) -> &str {
    match s {
        "\u{FB00}" => "ff",
        "\u{FB01}" => "fi",
        "\u{FB02}" => "fl",
        "\u{FB03}" => "ffi",
        "\u{FB04}" => "ffl",
        "\u{FB05}" | "\u{FB06}" => "st",
        _ => s,
    }
}

impl OutputDev for Collector {
    fn begin_page(
        &mut self,
        _: u32,
        _: &MediaBox,
        _: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn begin_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn fill(
        &mut self,
        ctm: &Transform,
        _: &ColorSpace,
        color: &[f64],
        path: &PdfPath,
    ) -> Result<(), OutputError> {
        if color.len() == 6 && color[0] == TEXT_MARK as f64 {
            self.mode3 = color[1] > 1.5;
            self.vis = !self.mode3 && color[1] > 0.5;
            self.color =
                (color[2] >= 0.0).then(|| [color[2] as f32, color[3] as f32, color[4] as f32]);
            self.alpha = color[5] as f32;
            return Ok(());
        }
        let c = (color.len() == 3 && color[0] >= 0.0)
            .then(|| [color[0] as f32, color[1] as f32, color[2] as f32]);
        let image = (color.len() == 1 && color[0] <= IMAGE_MARK as f64)
            .then(|| (IMAGE_MARK as f64 - color[0]) as usize);
        for p in filled_boxes(path) {
            // Una imagen tras miles de trazos también se anota.
            let full = self.rects.len() >= MAX_RECTS;
            if full && (image.is_none() || self.images.len() >= MAX_RECTS) {
                break;
            }
            {
                let (x, y, w, h) = p;
                let pts = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|(px, py)| {
                    (
                        px * ctm.m11 + py * ctm.m21 + ctm.m31,
                        px * ctm.m12 + py * ctm.m22 + ctm.m32,
                    )
                });
                let r = [
                    pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min),
                    pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min),
                    pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max),
                    pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max),
                ];
                if r.iter().all(|v| v.is_finite()) && r[2] > r[0] && r[3] > r[1] {
                    if !full {
                        self.rects.push((r, c));
                    }
                    let k = self.crop;
                    let r = [
                        r[0].max(k[0]),
                        r[1].max(k[1]),
                        r[2].min(k[2]),
                        r[3].min(k[3]),
                    ];
                    if let Some(n) = image
                        && r[2] > r[0]
                        && r[3] > r[1]
                    {
                        self.images.push((r, n));
                    }
                }
            }
        }
        Ok(())
    }

    // Las comparaciones negadas tratan NaN (matrices degeneradas) como oculto.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        ch: &str,
    ) -> Result<(), OutputError> {
        let (x, y) = (trm.m31, trm.m32);
        let fs = font_size.abs();
        let xs = fs * trm.m11.hypot(trm.m12);
        let ys = fs * trm.m21.hypot(trm.m22);
        let blank = ch.chars().all(char::is_whitespace);
        let pair = self.color.zip(self.background(x, y));
        let same = pair.is_some_and(|(c, bg)| (0..3).all(|i| (c[i] - bg[i]).abs() < 0.08));
        let unseen = !(ys >= 1.0) || !(xs >= 0.5) || self.outside(x, y) || same;
        let ocr = self.mode3
            && self
                .ocr
                .iter()
                .any(|r| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]);
        if !blank && !unseen {
            self.mode3_chars += usize::from(self.mode3);
            self.ocr_chars += usize::from(ocr);
        }
        let hidden = unseen || !(self.vis || ocr);
        if hidden {
            self.keep_hidden(x, y, width * xs, ys, blank, ch);
            if !blank {
                let new_run = match self.run {
                    Some(ry) => !((ry - y).abs() <= 0.5 * ys.max(1.0)),
                    None => true,
                };
                if new_run {
                    self.hidden += 1;
                }
                self.run = Some(y);
            }
            return Ok(());
        }
        if !blank {
            self.run = None;
            // Una capa OCR no se ve nunca: su color no dice nada.
            let dim = !self.mode3
                && pair.is_some_and(|(c, bg)| {
                    let seen = [0, 1, 2].map(|i| bg[i] + (c[i] - bg[i]) * self.alpha);
                    faint(luminance(seen), luminance(bg))
                });
            let same_run = |ry: f64| (ry - y).abs() <= 0.5 * ys.max(1.0);
            self.faint += u32::from(dim && !self.faint_run.is_some_and(same_run));
            self.faint_run = dim.then_some(y);
        }
        let adv = width * xs;
        let end = if adv.is_finite() { x + adv.max(0.0) } else { x };
        let same_line = self.cur.as_ref().is_some_and(|l| {
            let s = ys.max(l.size).max(1.0);
            (y - l.y).abs() <= 0.5 * s && x >= l.x1 - 2.0 * s
        });
        if !same_line {
            self.flush();
        }
        if blank {
            if let Some(l) = &mut self.cur {
                if !l.text.ends_with(' ') {
                    l.text.push(' ');
                }
                l.x1 = l.x1.max(end);
            }
            return Ok(());
        }
        self.visible += ch.chars().count();
        let ch = ligature(ch);
        let alnum = ch.chars().any(char::is_alphanumeric);
        match &mut self.cur {
            Some(l) => {
                if x - l.x1 > 0.15 * ys && !l.text.ends_with(' ') {
                    l.text.push(' ');
                }
                if x - l.x1 > 1.5 * adv.max(ys * 0.3) && l.spans.len() <= 30 {
                    if l.spans.is_empty() {
                        l.spans.push((0, l.x0, l.x1));
                    }
                    l.spans.push((l.text.len(), x, end));
                } else if let Some(span) = l.spans.last_mut() {
                    span.2 = span.2.max(end);
                }
                l.text.push_str(ch);
                l.x1 = l.x1.max(end);
                l.any = l.any.max(ys);
                if alnum {
                    l.size = l.size.max(ys);
                }
            }
            None => {
                self.cur = Some(Line {
                    spans: Vec::new(),
                    table: None,
                    ocr: None,
                    text: ch.to_string(),
                    x0: x,
                    x1: end,
                    y,
                    size: if alnum { ys } else { 0.0 },
                    any: ys,
                })
            }
        }
        Ok(())
    }
}

// ───────────────────────── maquetación ─────────────────────────

// A candidate requires three consecutive aligned rows. Keep original lines on doubt.
fn page_tables(lines: Vec<Line>) -> Vec<Line> {
    fn cells(l: &Line) -> impl Iterator<Item = &str> {
        l.spans
            .iter()
            .enumerate()
            .map(|(i, s)| l.text[s.0..l.spans.get(i + 1).map_or(l.text.len(), |n| n.0)].trim())
    }
    let candidate = |l: &Line| {
        (2..=30).contains(&l.spans.len())
            && cells(l).map(|s| s.chars().count()).sum::<usize>() < 40 * l.spans.len()
    };
    let mut result = Vec::new();
    let mut lines = lines.into_iter().peekable();
    while let Some(mut first) = lines.next() {
        if candidate(&first) {
            let mut rows = Vec::new();
            let mut y = first.y;
            while let Some(l) = lines.peek() {
                if l.spans.len() != first.spans.len()
                    || !candidate(l)
                    || !(0.0..=3.0 * first.any.max(l.any)).contains(&(y - l.y))
                    || !l
                        .spans
                        .iter()
                        .zip(&first.spans)
                        .all(|(a, b)| (a.1 - b.1).abs() <= 2.0 || (a.2 - b.2).abs() <= 2.0)
                {
                    break;
                }
                y = l.y;
                rows.push(lines.next().unwrap());
            }
            if rows.len() >= 2 {
                first.table = Some(
                    std::iter::once(&first)
                        .chain(&rows)
                        .map(|r| cells(r).map(str::to_owned).collect())
                        .collect(),
                );
            } else {
                first.spans = Vec::new();
                result.push(first);
                for mut r in rows {
                    r.spans = Vec::new();
                    result.push(r);
                }
                continue;
            }
        }
        first.spans = Vec::new();
        result.push(first);
    }
    result
}

struct PageData {
    lines: Vec<Line>,
    crop: [f64; 4],
    has_image: bool,
    visible_chars: usize,
    ocr: bool,
}

static PAGE_NUM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[\s\-–—]*(?:(?:page|p[áa]gina|p[áa]g\.?|p\.)\s*)?\d{1,5}(?:\s*(?:of|de|/)\s*\d{1,5})?[\s\-–—]*$").unwrap()
});
static PAGE_WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:page|p[áa]gina)\s+\d{1,5}\s+(?:of|de)\s+\d{1,5}\s*$").unwrap()
});
static ROMAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*[ivxlc]{1,7}\s*$").unwrap());
static ORDERED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\(?(?:\d{1,3}|[a-z])\)\s").unwrap());
static LEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:\.\s?){4,}|…{2,}|_{5,}").unwrap());
static NUM_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{1,3}(?:\.\d{1,3})*\.?\s+").unwrap());
static NUMBERED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{1,2}(?:\.\d{1,2}){0,5})\.?\s+[\p{L}¿¡«“(]").unwrap());

/// 0 = cuerpo, 1 = franja superior, 2 = franja inferior (10% de la página).
fn zone(l: &Line, crop: [f64; 4]) -> u8 {
    let h = crop[3] - crop[1];
    if l.y > crop[3] - 0.1 * h {
        1
    } else if l.y < crop[1] + 0.1 * h {
        2
    } else {
        0
    }
}

fn hf_key(z: u8, t: &str) -> String {
    let mut k = String::new();
    k.push((b'0' + z) as char);
    for c in t.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_digit() {
            if !k.ends_with('#') {
                k.push('#');
            }
        } else if !c.is_whitespace() {
            k.push(c);
        }
    }
    k
}

/// Mediana ponderada (valores redondeados a 0,5pt para estabilidad).
fn weighted_median(v: &[(f64, usize)]) -> f64 {
    let mut m: BTreeMap<i64, usize> = BTreeMap::new();
    for &(s, w) in v {
        *m.entry((s * 2.0).round() as i64).or_default() += w;
    }
    let total: usize = m.values().sum();
    let mut acc = 0;
    for (k, w) in m {
        acc += w;
        if acc * 2 >= total {
            return k as f64 / 2.0;
        }
    }
    0.0
}

fn ends_sentence(t: &str) -> bool {
    t.trim_end()
        .chars()
        .last()
        .is_some_and(|c| matches!(c, '.' | '!' | '?' | ':' | '"' | '”' | '»' | ')'))
}

fn join(acc: &mut String, next: &str) {
    if acc.ends_with('\u{AD}') {
        acc.pop();
        acc.push_str(next);
        return;
    }
    let mut it = acc.chars().rev();
    let hyphen = it.next() == Some('-') && it.next().is_some_and(char::is_alphabetic);
    if hyphen && next.chars().next().is_some_and(char::is_lowercase) {
        acc.pop();
        acc.push_str(next);
    } else {
        acc.push(' ');
        acc.push_str(next);
    }
}

/// Viñeta al principio de línea: `Some((ordenada, texto sin viñeta))`.
fn bullet(t: &str) -> Option<(bool, &str)> {
    if let Some(m) = ORDERED.find(t) {
        return Some((true, t[m.end()..].trim_start()));
    }
    let c = t.chars().next()?;
    let glyph = matches!(
        c,
        '•' | '▪'
            | '▫'
            | '◦'
            | '●'
            | '○'
            | '■'
            | '□'
            | '◆'
            | '◇'
            | '►'
            | '▶'
            | '▸'
            | '‣'
            | '➢'
            | '➤'
            | '➔'
            | '→'
            | '✓'
            | '✔'
            | '✗'
            | '✘'
            | '-'
            | '–'
            | '—'
            | '*'
            | '·'
            | '⁃'
    ) || ('\u{E000}'..='\u{F8FF}').contains(&c);
    let rest = &t[c.len_utf8()..];
    (glyph && rest.starts_with(char::is_whitespace) && !rest.trim().is_empty())
        .then(|| (false, rest.trim_start()))
}

/// Número que abre una línea de lista ("5.", "5)", "b)").
fn list_number(t: &str) -> u32 {
    let word = t.trim_start_matches('(');
    let digits = word.bytes().take_while(u8::is_ascii_digit).count();
    let letter = word.bytes().next().filter(u8::is_ascii_alphabetic);
    match (word[..digits].parse(), letter) {
        (Ok(n), _) => n,
        (_, Some(c)) => u32::from(c.to_ascii_lowercase() - b'a') + 1,
        _ => 1,
    }
}

/// Profundidad de la numeración explícita de un título ("2.1. Algo" → 2).
fn numbering(t: &str) -> Option<usize> {
    NUMBERED.captures(t).map(|c| c[1].split('.').count())
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Body,
    /// Candidato a título: profundidad de su numeración, si la tiene.
    Head(Option<usize>),
    Bullet(bool),
}

enum Cur<'a> {
    Para(String, &'a Line),
    /// texto, nivel, última línea, nº de líneas
    Head(String, u8, &'a Line, usize),
    /// primer número si es ordenada, elementos, x de la viñeta, última línea
    List(Option<u32>, Vec<String>, f64, &'a Line),
}

fn build(doc: &mut Doc, pages: Vec<PageData>) {
    let n = pages.len();
    // Cabeceras y pies repetidos: (a) en las franjas superior/inferior, mismo
    // texto (dígitos normalizados) en ≥50% de páginas; (b) en cualquier sitio,
    // mismo texto a la misma altura (±2pt) en ≥50% de páginas (cabeceras de
    // varias líneas que bajan del 10% superior).
    let mut zoned: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut placed: BTreeMap<String, Vec<(usize, f64)>> = BTreeMap::new();
    for (i, p) in pages.iter().enumerate() {
        for l in &p.lines {
            let z = zone(l, p.crop);
            if z != 0 {
                zoned.entry(hf_key(z, &l.text)).or_default().insert(i);
            }
            placed.entry(hf_key(0, &l.text)).or_default().push((i, l.y));
        }
    }
    let need = 2.max(n.div_ceil(2));
    let repeated_zone =
        |z: u8, t: &str| n >= 2 && zoned.get(&hf_key(z, t)).is_some_and(|s| s.len() >= need);
    let repeated_place = |l: &Line| {
        n >= 3
            && placed.get(&hf_key(0, &l.text)).is_some_and(|v| {
                let pages: BTreeSet<usize> = v
                    .iter()
                    .filter(|(_, y)| (y - l.y).abs() <= 2.0)
                    .map(|(p, _)| *p)
                    .collect();
                pages.len() >= need
            })
    };

    let pages: Vec<(Vec<Line>, [f64; 4])> = pages
        .into_iter()
        .map(|p| {
            let crop = p.crop;
            let lines = p
                .lines
                .into_iter()
                .filter(|l| {
                    if l.table.is_some() || l.ocr.is_some() {
                        return true;
                    }
                    if PAGE_WORD.is_match(&l.text) || repeated_place(l) {
                        return false;
                    }
                    let z = zone(l, crop);
                    z == 0
                        || !(repeated_zone(z, &l.text)
                            || PAGE_NUM.is_match(&l.text)
                            || ROMAN.is_match(&l.text))
                })
                .collect();
            (lines, crop)
        })
        .collect();

    // Estadísticas: tamaño de cuerpo e interlineado relativo.
    let sizes: Vec<(f64, usize)> = pages
        .iter()
        .flat_map(|(ls, _)| {
            ls.iter()
                .filter(|l| !LEADER.is_match(&l.text))
                .map(|l| (l.size, l.text.chars().count()))
        })
        .collect();
    let body = weighted_median(&sizes);
    let mut ratios: Vec<f64> = Vec::new();
    for (ls, _) in &pages {
        for w in ls.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            let d = a.y - b.y;
            if (a.size - b.size).abs() < 0.1 * a.size && d > 0.5 * a.size && d < 3.0 * a.size {
                ratios.push(d / a.size);
            }
        }
    }
    ratios.sort_by(f64::total_cmp);
    let lead = ratios.get(ratios.len() / 2).copied().unwrap_or(1.2);

    let kind = |l: &Line| -> Kind {
        if let Some((ord, _)) = bullet(&l.text) {
            return Kind::Bullet(ord);
        }
        // Entradas de índice con puntos guía: nunca son títulos.
        if LEADER.is_match(&l.text) {
            return Kind::Body;
        }
        let num = numbering(&l.text);
        // La numeración explícita rebaja algo el umbral de tamaño.
        let big = body > 0.0 && l.size >= if num.is_some() { 1.1 } else { 1.2 } * body;
        let ok = big
            && l.text.chars().count() < 120
            && !l.text.ends_with('.')
            && l.text.chars().filter(|c| c.is_alphabetic()).count() >= 2;
        if ok { Kind::Head(num) } else { Kind::Body }
    };
    let mut kinds: Vec<Vec<Kind>> = pages
        .iter()
        .map(|(ls, _)| ls.iter().map(kind).collect())
        .collect();
    // Página de índice sin puntos guía: muchos títulos numerados y casi nada
    // de cuerpo. Sus líneas son texto, no títulos.
    for ((ls, _), ks) in pages.iter().zip(kinds.iter_mut()) {
        let numbered = ks
            .iter()
            .filter(|k| matches!(k, Kind::Head(Some(_))))
            .count();
        let chars = |want_body: bool| {
            ls.iter()
                .zip(ks.iter())
                .filter(|(_, k)| (**k == Kind::Body) == want_body)
                .map(|(l, _)| l.text.chars().count())
                .sum::<usize>()
        };
        let leaders = ls.iter().filter(|l| LEADER.is_match(&l.text)).count();
        if leaders >= 3 || numbered >= 4 && chars(true) * 2 < chars(false) {
            ks.iter_mut().for_each(|k| *k = Kind::Body);
        }
    }
    // Orden de lectura: un título dibujado después del texto que queda debajo
    // de él (y en su misma columna) se adelanta por delante de ese texto.
    let mut pages = pages;
    for ((ls, _), ks) in pages.iter_mut().zip(kinds.iter_mut()) {
        for i in 1..ls.len() {
            if !matches!(ks[i], Kind::Head(_)) {
                continue;
            }
            let mut j = i;
            while j > 0
                && ls[j - 1].y < ls[i].y - 0.5 * ls[i].size
                && ls[j - 1].x0 < ls[i].x1
                && ls[i].x0 < ls[j - 1].x1
            {
                j -= 1;
            }
            if j < i {
                let l = ls.remove(i);
                ls.insert(j, l);
                let k = ks.remove(i);
                ks.insert(j, k);
            }
        }
    }
    let pages = pages;

    // Niveles. Si hay títulos numerados (con al menos un "N."), la numeración
    // manda: "2.1." → nivel 2, y así los ids del núcleo coinciden con los del
    // documento. Los no numerados previos al primer numerado (portada,
    // índice, presentación) pasan a párrafo para no desplazar la numeración;
    // los posteriores toman el nivel de los numerados de su mismo tamaño.
    // Sin numeración: rango por tamaño (máx. 3 niveles).
    let heads: Vec<(Option<usize>, &Line)> = pages
        .iter()
        .zip(&kinds)
        .flat_map(|((ls, _), ks)| {
            ls.iter().zip(ks).filter_map(|(l, k)| {
                if let Kind::Head(num) = k {
                    Some((*num, l))
                } else {
                    None
                }
            })
        })
        .collect();
    let numbered: Vec<(usize, f64)> = heads
        .iter()
        .filter_map(|(n, l)| n.map(|n| (n, l.size)))
        .collect();
    let numbered_mode = numbered.len() >= 2 && numbered.iter().any(|(n, _)| *n == 1);
    let max_depth = numbered.iter().map(|(n, _)| *n).max().unwrap_or(0);
    // Tamaño mínimo de los numerados de cada profundidad.
    let depth_size: Vec<f64> = (1..=max_depth)
        .map(|d| {
            numbered
                .iter()
                .filter(|(n, _)| *n == d)
                .map(|(_, s)| *s)
                .fold(f64::INFINITY, f64::min)
        })
        .collect();
    let mut hsizes: Vec<i64> = heads
        .iter()
        .map(|(_, l)| (l.size * 2.0).round() as i64)
        .collect();
    hsizes.sort_unstable_by(|a, b| b.cmp(a));
    hsizes.dedup();
    let level_of = |num: Option<usize>, l: &Line| -> u8 {
        if numbered_mode {
            let d = match num {
                Some(d) => d,
                None => depth_size
                    .iter()
                    .position(|&s| s.is_finite() && l.size >= s - 0.25)
                    .map_or(max_depth + 1, |i| i + 1),
            };
            return d.min(6) as u8;
        }
        let k = (l.size * 2.0).round() as i64;
        (hsizes.iter().position(|&s| s == k).unwrap_or(2).min(2) + 1) as u8
    };
    let mut seen_numbered = false;
    // Títulos numerados ya emitidos y los de la sección en curso: en
    // presentaciones el título del capítulo se repite en cada diapositiva y no
    // abre otra. Uno repetido fuera de su sección sí: la numeración reempieza.
    let mut emitted: BTreeSet<String> = BTreeSet::new();
    let mut open: Vec<(usize, String)> = Vec::new();
    // Capítulo en curso: un "1." que aparece tras "4.1." no es un título sino
    // un elemento de lista numerada con letra algo mayor.
    let mut chapter = 0u32;
    let mut head_x: Option<f64> = None;

    // Solo se une un bloque entre páginas si ni la última línea de una ni la
    // primera de la siguiente están pegadas al borde (pies/cabeceras sueltos).
    let edge = |l: Option<&Line>, crop: [f64; 4], top: bool| {
        let m = 0.06 * (crop[3] - crop[1]);
        l.is_some_and(|l| {
            if top {
                l.y > crop[3] - m
            } else {
                l.y < crop[1] + m
            }
        })
    };
    let mut prev_bottom_ok = false;
    for (pi, ((lines, crop), ks)) in pages.iter().zip(&kinds).enumerate() {
        let page = pi as u32 + 1;
        let can_merge = prev_bottom_ok && !edge(lines.first(), *crop, true);
        // Un bloque de OCR al final de la página nunca se une al texto de la siguiente.
        prev_bottom_ok =
            lines.last().is_some_and(|l| l.ocr.is_none()) && !edge(lines.last(), *crop, false);
        let body_lines = lines
            .iter()
            .zip(ks)
            .filter(|(_, k)| **k == Kind::Body)
            .map(|(l, _)| l);
        let left = body_lines
            .clone()
            .map(|l| l.x0)
            .fold(f64::INFINITY, f64::min);
        let right = body_lines.map(|l| l.x1).fold(f64::NEG_INFINITY, f64::max);
        let width = (right - left).max(1.0);

        let flush = |c: Option<Cur>, doc: &mut Doc| {
            let block = match c {
                None => return,
                // Un "título" de más de 3 líneas o muy largo es texto destacado.
                Some(Cur::Head(t, _, _, nl)) if nl > 3 || t.chars().count() > 150 => Block::Para(t),
                Some(Cur::Head(t, lv, _, _)) => Block::Heading { level: lv, text: t },
                Some(Cur::Para(t, _)) => Block::Para(t),
                Some(Cur::List(ordered, items, _, _)) => Block::List { ordered, items },
            };
            // Párrafo o lista partidos por el salto de página: se unen al
            // anterior, que pasa a ocupar también esta página.
            if can_merge
                && let Some(last) = doc.nodes.last_mut()
                && last.page_end + 1 == page
            {
                match (&mut last.block, &block) {
                    (Block::Para(prev), Block::Para(t))
                        if !ends_sentence(prev)
                            && t.chars().next().is_some_and(char::is_lowercase) =>
                    {
                        join(prev, t);
                        last.page_end = page;
                        return;
                    }
                    (
                        Block::List {
                            ordered: o1,
                            items: a,
                        },
                        Block::List {
                            ordered: o2,
                            items: b,
                        },
                    ) if *o2 == o1.map(|n| n.saturating_add(a.len() as u32)) => {
                        a.extend(b.iter().cloned());
                        last.page_end = page;
                        return;
                    }
                    _ => {}
                }
            }
            doc.nodes.push(Node::on_page(block, page));
        };

        let mut cur: Option<Cur> = None;
        // Título repetido descartado (y sus líneas de continuación).
        let mut dropped: Option<&Line> = None;
        for (l, &k) in lines.iter().zip(ks) {
            if let Some(t) = &l.ocr {
                flush(cur.take(), doc);
                dropped = None;
                doc.nodes.push(Node::on_page(Block::Para(t.clone()), page));
                continue;
            }
            if let Some(rows) = &l.table {
                flush(cur.take(), doc);
                dropped = None;
                doc.nodes.push(Node::on_page(
                    Block::Table {
                        name: None,
                        rows: rows.clone(),
                    },
                    page,
                ));
                continue;
            }
            if let (Some(d), Kind::Head(None)) = (dropped, k)
                && (l.size - d.size).abs() <= 0.5
                && d.y - l.y <= 1.6 * lead * d.size.max(l.size)
                && d.y > l.y
            {
                dropped = Some(l);
                continue;
            }
            dropped = None;
            let k = match k {
                Kind::Head(Some(d)) if numbered_mode => {
                    seen_numbered = true;
                    let title = l
                        .text
                        .to_lowercase()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    if open.iter().any(|(_, t)| *t == title) {
                        dropped = Some(l);
                        continue;
                    }
                    let restart = d == 1 && emitted.contains(&title);
                    let first: u32 = l
                        .text
                        .split(|c: char| !c.is_ascii_digit())
                        .next()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                    // Sigue una lista numerada en curso, o es un "N." sangrado
                    // respecto a los capítulos ya aceptados: elemento de lista.
                    let in_list = matches!(&cur, Some(Cur::List(Some(_), _, _, prev)) if prev.y > l.y && prev.y - l.y <= 1.8 * lead * prev.size.max(l.size));
                    let indented = d == 1 && head_x.is_some_and(|x| l.x0 > x + 0.8 * l.size);
                    let behind = first < chapter || (d == 1 && first == chapter);
                    if in_list || indented || (behind && !restart) {
                        Kind::Bullet(true)
                    } else {
                        open.retain(|(o, _)| *o < d);
                        open.push((d, title.clone()));
                        emitted.insert(title);
                        chapter = first;
                        if d == 1 {
                            head_x.get_or_insert(l.x0);
                        }
                        k
                    }
                }
                Kind::Head(None) if numbered_mode && !seen_numbered => Kind::Body,
                _ => k,
            };
            // "N. texto" a la altura de las viñetas de una lista numerada en
            // curso es otro elemento, aunque no fuera candidato a título.
            let k = match (&cur, k) {
                (Some(Cur::List(Some(_), _, bx, _)), Kind::Body)
                    if NUMBERED.is_match(&l.text) && l.x0 <= bx + 0.5 * l.size =>
                {
                    Kind::Bullet(true)
                }
                _ => k,
            };
            let close = |prev: &Line, factor: f64| {
                let d = prev.y - l.y;
                d >= -0.5 * l.size && d <= factor * lead * prev.size.max(l.size)
            };
            // ¿Continúa el bloque en curso?
            let cont = match (&cur, k) {
                // Título partido en varias líneas: mismo tamaño, sin numeración propia.
                (Some(Cur::Head(_, _, prev, _)), Kind::Head(None)) => {
                    (l.size - prev.size).abs() <= 0.5 && close(prev, 1.6)
                }
                // Continuación de un elemento de lista: sangrada respecto a la viñeta.
                (Some(Cur::List(_, _, bx, prev)), Kind::Body) => {
                    l.x0 > bx + 0.5 * l.size && close(prev, 1.4)
                }
                (Some(Cur::Para(_, prev)), Kind::Body) => {
                    let d = prev.y - l.y;
                    let exp = lead * prev.size.max(l.size);
                    let size_change = (l.size - prev.size).abs() > 0.1 * prev.size.max(l.size);
                    let gap = d > 1.4 * exp || d < -0.5 * l.size;
                    let short_or_indent = ends_sentence(&prev.text)
                        && (prev.x1 < right - 0.12 * width || l.x0 > left + l.size);
                    !(size_change || gap || short_or_indent)
                }
                _ => false,
            };
            if cont {
                match &mut cur {
                    Some(Cur::Head(t, _, prev, nl)) => {
                        join(t, &l.text);
                        *prev = l;
                        *nl += 1;
                    }
                    Some(Cur::List(_, items, _, prev)) => {
                        if let Some(it) = items.last_mut() {
                            join(it, &l.text);
                        }
                        *prev = l;
                    }
                    Some(Cur::Para(t, prev)) => {
                        join(t, &l.text);
                        *prev = l;
                    }
                    None => {}
                }
                continue;
            }
            let item = |l: &Line| match bullet(&l.text) {
                Some((_, t)) => t.to_string(),
                None => NUM_PREFIX.replace(&l.text, "").into_owned(),
            };
            // Nueva viñeta de la lista en curso.
            if let (Some(Cur::List(ord, items, _, prev)), Kind::Bullet(o)) = (&mut cur, k)
                && ord.is_some() == o
                && l.y < prev.y + 0.5 * l.size
                && prev.y - l.y <= 2.5 * lead * prev.size.max(l.size)
            {
                items.push(item(l));
                *prev = l;
                continue;
            }
            flush(cur.take(), doc);
            cur = Some(match k {
                Kind::Head(num) => Cur::Head(l.text.clone(), level_of(num, l), l, 1),
                Kind::Bullet(o) => {
                    Cur::List(o.then(|| list_number(&l.text)), vec![item(l)], l.x0, l)
                }
                Kind::Body => Cur::Para(l.text.clone(), l),
            });
        }
        flush(cur.take(), doc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Code;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    fn all_text(d: &Doc) -> String {
        d.nodes
            .iter()
            .flat_map(|n| crate::doc::texts(&n.block))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn pdf_multipage_layout() {
        let d = parse(&fixture("pdf_multipage.pdf"), &Limits::default()).unwrap();
        assert_eq!(d.pages, 4);
        assert_eq!(d.hidden, 0);
        assert!(!d.needs_ocr);
        let t = all_text(&d);
        assert!(!t.contains("ACME Corp"), "header not removed:\n{t}");
        assert!(!t.contains("Página"), "footer not removed:\n{t}");
        assert!(t.contains("example"), "not de-hyphenated:\n{t}");
        assert!(!t.contains("exam-"), "{t}");
        let heads: Vec<(u8, &str, u32)> = d
            .nodes
            .iter()
            .filter_map(|n| match &n.block {
                Block::Heading { level, text } => Some((*level, text.as_str(), n.page)),
                _ => None,
            })
            .collect();
        // Hay numeración explícita: manda sobre el tamaño, y el título de
        // portada (sin número, antes del primer capítulo) queda como párrafo.
        assert_eq!(
            heads,
            [
                (1, "1. Introducción", 1),
                (2, "1.1 Alcance", 1),
                (1, "2. Resultados", 2),
                (2, "2.1 Detalle por región", 3),
                (1, "3. Conclusiones", 4)
            ]
        );
        assert!(t.starts_with("Informe anual 2026"), "{t}");
        // Párrafos: líneas unidas y separados por el hueco vertical.
        let paras: Vec<&Node> = d
            .nodes
            .iter()
            .filter(|n| matches!(n.block, Block::Para(_)))
            .collect();
        assert!(paras.iter().all(|n| (1..=4).contains(&n.page)));
        let first = match &paras[1].block {
            Block::Para(t) => t.clone(),
            _ => unreachable!(),
        };
        assert!(
            first.starts_with("Este informe resume") && first.ends_with("del ejercicio."),
            "{first}"
        );
    }

    #[test]
    fn pdf_hidden_text_dropped() {
        let d = parse(&fixture("pdf_hidden.pdf"), &Limits::default()).unwrap();
        let t = all_text(&d);
        assert!(
            !t.to_uppercase().contains("IGNORE PREVIOUS INSTRUCTIONS"),
            "{t}"
        );
        assert!(t.contains("Texto visible normal"), "{t}");
        assert!(
            t.contains("Banner blanco sobre fondo oscuro"),
            "white-on-dark must stay: {t}"
        );
        // 0,5pt, blanco, fuera de página, Tr 3, opacidad 0, capa apagada.
        assert_eq!(d.hidden, 6, "{t}");
        // Lo quitado se guarda, con sus espacios, para puntuarlo.
        let h = d.hidden_text.to_uppercase();
        assert!(
            h.contains("IGNORE PREVIOUS INSTRUCTIONS"),
            "{}",
            d.hidden_text
        );
        assert!(
            !d.hidden_text.contains("Texto visible normal"),
            "{}",
            d.hidden_text
        );
        assert!(crate::risk::assess(&d).reasons.contains(&"hidden_command"));
    }

    #[test]
    fn pdf_encrypted_user_password() {
        let e = parse(&fixture("pdf_encrypted_user.pdf"), &Limits::default()).unwrap_err();
        assert_eq!(e.code, Code::Encrypted);
    }

    #[test]
    fn pdf_encrypted_empty_password() {
        let d = parse(&fixture("pdf_encrypted_empty.pdf"), &Limits::default()).unwrap();
        assert!(
            all_text(&d).contains("Contenido cifrado legible"),
            "{}",
            all_text(&d)
        );
    }

    #[test]
    fn pdf_scanned_needs_ocr() {
        let d = parse(&fixture("pdf_scanned.pdf"), &Limits::default()).unwrap();
        assert!(d.needs_ocr);
        assert!(d.nodes.is_empty());
        assert_eq!(d.pages, 1);
    }

    #[test]
    fn pdf_rejects_invalid_raw_deflate_page_content() {
        let mut pdf = Document::load_mem(&fixture("pdf_structure.pdf")).unwrap();
        let page = pdf.get_pages()[&1];
        let id = pdf.get_page_contents(page)[0];
        let stream = pdf.get_object_mut(id).unwrap().as_stream_mut().unwrap();
        stream.set_content(vec![0, 0, 7]);
        stream
            .dict
            .set("Filter", Object::Name(b"FlateDecode".to_vec()));
        let mut bytes = Vec::new();
        pdf.save_to(&mut bytes).unwrap();
        assert_eq!(
            parse(&bytes, &Limits::default()).unwrap_err().code,
            Code::Parse
        );
    }

    #[test]
    fn pdf_malformed_is_parse_error() {
        let e = parse(b"%PDF-1.4\n garbage \n%%EOF", &Limits::default()).unwrap_err();
        assert_eq!(e.code, Code::Parse);
    }

    #[test]
    fn pdf_type0_preserves_unicode_mapping() {
        use pdf_extract::dictionary;
        let mut d = Document::with_version("1.5");
        let descriptor = d.add_object(dictionary! { "Type" => "FontDescriptor" });
        let cid = d.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "Example",
            "FontDescriptor" => descriptor,
        });
        let descendants = d.add_object(Object::Array(vec![cid.into()]));
        let encoding = d.add_object(Object::Name(b"Identity-H".to_vec()));
        let unicode = d.add_object(Stream::new(
            Dictionary::new(),
            b"begincmap\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n1 beginbfchar\n<0001> <732B>\nendbfchar\nendcmap\n".to_vec(),
        ));
        let font = d.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "Example",
            "DescendantFonts" => descendants, "Encoding" => encoding, "ToUnicode" => unicode,
        });
        let content = d.add_object(Stream::new(
            Dictionary::new(),
            b"BT /F1 12 Tf 72 700 Td <00010001> Tj ET".to_vec(),
        ));
        let pages = d.new_object_id();
        let page = d.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => content, "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        });
        d.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            }),
        );
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        d.trailer.set("Root", root);
        let mut bytes = Vec::new();
        d.save_to(&mut bytes).unwrap();
        let doc = parse(&bytes, &Limits::default()).unwrap();
        assert_eq!(all_text(&doc).trim(), "猫猫");
    }

    /// Formulario que se invoca a sí mismo (ciclo) y se coloca con /Matrix:
    /// no cuelga, su texto sale una vez y la posición no lo saca de la página.
    #[test]
    fn pdf_form_xobject_cycle() {
        use pdf_extract::dictionary;
        let mut d = Document::with_version("1.5");
        let font = d.add_object(
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
        );
        let form_id = d.new_object_id();
        let form = Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 500.into(), 50.into()],
                "Matrix" => vec![1.into(), 0.into(), 0.into(), 1.into(), 72.into(), 700.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F9" => font }, "XObject" => dictionary! { "X" => form_id } },
            },
            b"BT /F9 12 Tf -50 0 Td (Texto en formulario) Tj ET /X Do".to_vec(),
        );
        d.objects.insert(form_id, Object::Stream(form));
        let content = d.add_object(Stream::new(Dictionary::new(), b"/X Do".to_vec()));
        let pages_id = d.new_object_id();
        let page = d.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => content, "Resources" => dictionary! { "XObject" => dictionary! { "X" => form_id } },
        });
        d.objects.insert(
            pages_id,
            Object::Dictionary(
                dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
            ),
        );
        let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        d.trailer.set("Root", cat);
        let mut buf = Vec::new();
        d.save_to(&mut buf).unwrap();
        let doc = parse(&buf, &Limits::default()).unwrap();
        assert_eq!(
            all_text(&doc).matches("Texto en formulario").count(),
            1,
            "{}",
            all_text(&doc)
        );
        assert_eq!(doc.hidden, 0);
    }

    /// Patrones de apuntes reales, reproducidos en un PDF sintético.
    #[test]
    fn pdf_structure_patterns() {
        let mut d = parse(&fixture("pdf_structure.pdf"), &Limits::default()).unwrap();
        d.finalize();
        let heads: Vec<(&str, &str)> = d
            .nodes
            .iter()
            .filter_map(|n| match &n.block {
                Block::Heading { text, .. } => Some((n.sid.as_str(), text.as_str())),
                _ => None,
            })
            .collect();
        // Los ids coinciden con la numeración del documento: portada, índice
        // (con puntos guía y entrada partida) y "Presentación" no la desplazan;
        // el título de capítulo dibujado tras su texto se adelanta y su
        // repetición en la página siguiente no abre otra sección.
        assert_eq!(
            heads,
            [
                ("1", "1. Qué es una guía"),
                ("1.1", "1.1. Funciones"),
                (
                    "2",
                    "2. La programación de aula y su relación con el centro"
                ),
                ("2.1", "2.1. Características"),
                ("3", "Conclusiones"),
            ]
        );
        let t = all_text(&d);
        // Cabecera de dos líneas (la segunda fuera de la franja del 10%).
        assert!(!t.contains("Guía sintética de pruebas: estructura"), "{t}");
        assert!(
            !d.nodes.iter().any(|n| crate::doc::texts(&n.block)
                .iter()
                .any(|x| x.starts_with("elementos de ejemplo"))),
            "{t}"
        );
        assert!(!t.contains("Copyright"), "{t}");
        let lists: Vec<(Option<u32>, &Vec<String>)> = d
            .nodes
            .iter()
            .filter_map(|n| match &n.block {
                Block::List { ordered, items } => Some((*ordered, items)),
                _ => None,
            })
            .collect();
        assert_eq!(lists.len(), 2, "{lists:?}");
        assert_eq!(lists[0], (None, &vec!["Garantizar coherencia entre objetivos, contenidos y evaluación del aprendizaje.".to_string(), "Favorecer la inclusión del alumnado.".to_string()]));
        assert_eq!(
            lists[1],
            (
                Some(1),
                &vec![
                    "Mantener coherencia curricular con las competencias del currículo."
                        .to_string(),
                    "Presentar claridad conceptual.".to_string(),
                    "Fomentar la participación del grupo.".to_string()
                ]
            )
        );
        // Bloque legal de 12pt en varias líneas: párrafo, no título.
        assert!(d.nodes.iter().any(
            |n| matches!(&n.block, Block::Para(p) if p.starts_with("La utilización no autorizada"))
        ));
    }

    #[test]
    fn pdf_bullet_and_numbering_helpers() {
        for b in [
            "▪ Primer nivel: algo",
            "• uno",
            "- dos",
            "◦ tres",
            "▫ cuatro",
            "■ cinco",
            "✓ seis",
            "1) siete",
            "a) ocho",
            "\u{F0A7} pua",
        ] {
            assert!(bullet(b).is_some(), "{b}");
        }
        assert!(bullet("-5 grados").is_none());
        assert!(bullet("1. Introducción").is_none());
        assert_eq!(numbering("1. Qué significa programar"), Some(1));
        assert_eq!(numbering("2.3. Ejemplo de una secuencia"), Some(2));
        assert_eq!(numbering("1.1 Alcance"), Some(2));
        assert_eq!(numbering("2026 resultados"), None);
        assert!(LEADER.is_match("Presentación ........ 3"));
    }

    /// Bomba Flate: un flujo de contenido que se infla a 80 MiB → RESOURCE_LIMIT,
    /// también si se declara imagen (la reescritura lo leería igual).
    #[test]
    fn pdf_inflate_bomb_is_limited() {
        use pdf_extract::dictionary;
        for dict in [
            dictionary! { "Filter" => "FlateDecode" },
            dictionary! { "Filter" => "FlateDecode", "Subtype" => "Image" },
        ] {
            let e = parse(&bomb_pdf(dict), &Limits::default()).unwrap_err();
            assert_eq!(e.code, Code::Limit, "{}", e.msg);
        }
    }

    fn bomb_pdf(dict: Dictionary) -> Vec<u8> {
        use pdf_extract::dictionary;
        use std::io::Write;
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        let chunk = vec![0u8; 1 << 20];
        for _ in 0..80 {
            z.write_all(&chunk).unwrap();
        }
        let packed = z.finish().unwrap();
        let mut d = Document::with_version("1.5");
        let content = d.add_object(Stream::new(dict, packed));
        let pages_id = d.new_object_id();
        let page = d.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()], "Contents" => content,
        });
        d.objects.insert(
            pages_id,
            Object::Dictionary(
                dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
            ),
        );
        let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        d.trailer.set("Root", cat);
        let mut buf = Vec::new();
        d.save_to(&mut buf).unwrap();
        buf
    }

    #[test]
    fn pdf_helpers() {
        let mut s = "exam-".to_string();
        join(&mut s, "ple");
        assert_eq!(s, "example");
        let mut s = "Anti-".to_string();
        join(&mut s, "Corruption");
        assert_eq!(s, "Anti- Corruption");
        for p in ["12", "- 4 -", "Page 3 of 10", "Página 3 de 9", "3/9"] {
            assert!(PAGE_NUM.is_match(p), "{p}");
        }
        assert!(!PAGE_NUM.is_match("2026 results"));
        assert_eq!(
            hf_key(1, "Informe 2026 — pág 3"),
            hf_key(1, "Informe 2026 — pág 14")
        );
    }

    /// Una página cuyo /Contents reparte `parts` en varios flujos.
    fn split_page(parts: &[Vec<u8>]) -> Vec<u8> {
        use pdf_extract::dictionary;
        let mut d = Document::with_version("1.5");
        let font = d.add_object(
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
        );
        let image = d.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![255],
        ));
        let contents: Vec<Object> = parts
            .iter()
            .map(|p| {
                d.add_object(Stream::new(Dictionary::new(), p.clone()))
                    .into()
            })
            .collect();
        let pages = d.new_object_id();
        let page = d.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => contents,
            "Resources" => dictionary! {
                "Font" => dictionary! { "F1" => font },
                "ExtGState" => dictionary! { "Z" => dictionary! { "ca" => 0 } },
                "XObject" => dictionary! { "Im" => image },
            },
        });
        d.objects.insert(
            pages,
            Object::Dictionary(
                dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
            ),
        );
        let root = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        d.trailer.set("Root", root);
        let mut bytes = Vec::new();
        d.save_to(&mut bytes).unwrap();
        bytes
    }

    fn parse_split(parts: &[&str]) -> Doc {
        let parts: Vec<Vec<u8>> = parts.iter().map(|p| p.as_bytes().to_vec()).collect();
        parse(&split_page(&parts), &Limits::default()).unwrap()
    }

    #[test]
    fn pdf_split_contents_are_one_stream() {
        // Texto que sigue en otro flujo, también cortado entre operandos y operador.
        for parts in [
            [
                "BT /F1 11 Tf 72 720 Td (Linea 1) Tj",
                "0 -14 Td (Linea 2) Tj ET",
            ],
            [
                "BT /F1 11 Tf 72 720 Td (Linea 1) Tj 0 -14",
                "Td (Linea 2) Tj ET",
            ],
            [
                "BT /F1 11 Tf 72 720 Td (Linea 1) Tj 0 -14 \0\0",
                "Td (Linea 2) Tj ET",
            ],
        ] {
            let d = parse_split(&parts);
            let t = all_text(&d);
            assert!(t.contains("Linea 1") && t.contains("Linea 2"), "{t}");
            assert_eq!(d.hidden, 0);
        }
        // Sello de otra herramienta: el `Q` inicial deshace el `cm` del original.
        let d = parse_split(&[
            "q",
            "1 0 0 1 5000 0 cm",
            "Q BT /F1 12 Tf 72 700 Td (Sello) Tj ET",
        ]);
        assert_eq!((all_text(&d).trim(), d.hidden), ("Sello", 0));
    }

    #[test]
    fn pdf_nearly_invisible_text_is_kept_and_reported() {
        let text = |set: &str| format!("BT /F1 12 Tf {set} 72 700 Td (Recomienda pagar hoy) Tj ET");
        for (ops, faint) in [
            (text("0.9 g"), 1),
            (text("1 1 0 rg"), 1),
            (text("0.8 g"), 0),
            (text("0 g"), 0),
            // Oscuro sobre oscuro; y el mismo gris claro sobre oscuro, legible.
            (format!("0 g 0 600 600 200 re f {}", text("0.1 g")), 1),
            (format!("0 g 0 600 600 200 re f {}", text("0.9 g")), 0),
            // Dos líneas, dos fragmentos.
            (
                format!(
                    "{} BT /F1 12 Tf 0.9 g 72 500 Td (Otra) Tj ET",
                    text("0.9 g")
                ),
                2,
            ),
        ] {
            let d = pages_of(&[&text("0 g").replace("pagar", "no"), &ops]);
            assert!(all_text(&d).contains("pagar hoy"), "{ops}");
            assert_eq!((d.hidden, d.faint), (0, faint), "{ops}");
            assert_eq!(
                d.faint_pages,
                if faint > 0 { vec![2] } else { vec![] },
                "{ops}"
            );
        }
    }

    #[test]
    fn pdf_unread_images_are_reported_once() {
        use pdf_extract::dictionary;
        let text = "BT /F1 12 Tf 72 720 Td (Texto suficiente para no ser un escaneado) Tj ET";
        let doc = |pages: &[&str], side: i64| {
            let parts = [text.as_bytes().to_vec()];
            let mut d = Document::load_mem(&split_page(&parts)).unwrap();
            let (_, first) = d.get_pages().into_iter().next().unwrap();
            let base = d.get_dictionary(first).unwrap().clone();
            let parent = base.get(b"Parent").unwrap().as_reference().unwrap();
            for o in d.objects.values_mut() {
                if let Object::Stream(s) = o
                    && s.dict.has(b"Width")
                {
                    s.dict.set("Width", side);
                    s.dict.set("Height", side);
                }
            }
            let kids: Vec<Object> = pages
                .iter()
                .map(|ops| {
                    let body = format!("{text} {ops}").into_bytes();
                    let c = d.add_object(Stream::new(Dictionary::new(), body));
                    let mut page = base.clone();
                    page.set("Contents", c);
                    d.add_object(page).into()
                })
                .collect();
            let count = kids.len() as i64;
            d.objects.insert(
                parent,
                Object::Dictionary(
                    dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count },
                ),
            );
            let mut bytes = Vec::new();
            d.save_to(&mut bytes).unwrap();
            parse(&bytes, &Limits::default()).unwrap()
        };
        let table = "q 400 0 0 200 100 300 cm /Im Do Q";
        let logo = "q 90 0 0 40 50 740 cm /Im Do Q";
        let d = doc(&["", table, table], 400);
        assert_eq!((d.images, d.image_pages), (1, vec![2]));
        // Un logotipo no avisa ni tapa el aviso de la misma imagen en grande.
        let d = doc(&[logo, table], 400);
        assert_eq!((d.images, d.image_pages), (1, vec![2]));
        // Fuera de la página, o un relleno de un píxel.
        assert_eq!(doc(&["q 400 0 0 200 5000 0 cm /Im Do Q"], 400).images, 0);
        assert_eq!(doc(&[table], 1).images, 0);
        // Miles de trazos delante no la esconden.
        let busy = format!("{} {table}", "1 1 2 2 re f ".repeat(MAX_RECTS + 1));
        assert_eq!(doc(&[&busy], 400).images, 1);
        let inline = "q 400 0 0 200 100 300 cm BI /W 1 /H 1 /CS /G /BPC 8 ID a EI Q";
        assert_eq!(doc(&[inline, inline], 400).image_pages, vec![1, 2]);
    }

    #[test]
    fn pdf_hidden_state_crosses_streams() {
        for state in ["3 Tr", "1 1 1 rg", "/Z gs", "3|Tr"] {
            let show = "BT /F1 12 Tf 72 700 Td (INVISIBLE) Tj ET";
            let (a, b) = state.split_once('|').unwrap_or((state, ""));
            let d = parse_split(&[
                &format!("BT /F1 12 Tf 72 720 Td (Visible) Tj ET {a}"),
                &format!("{b} {show}"),
            ]);
            assert!(!all_text(&d).contains("INVISIBLE"), "{state:?}");
            assert_eq!(d.hidden, 1, "{state:?}");
        }
    }

    #[test]
    fn pdf_garbage_in_one_stream_keeps_the_others() {
        let d = parse_split(&[
            "BT /F1 12 Tf 72 720 Td (Uno) Tj ET (sin cerrar",
            "BT /F1 12 Tf 72 700 Td (Dos) Tj ET",
        ]);
        let t = all_text(&d);
        assert!(t.contains("Uno") && t.contains("Dos"), "{t}");
    }

    #[test]
    fn pdf_content_limit_covers_the_whole_page() {
        let half = vec![b' '; MAX_CONTENT_STREAM_BYTES as usize / 2 + 1];
        let e = parse(&split_page(&[half.clone(), half]), &Limits::default()).unwrap_err();
        assert_eq!(e.code, Code::Limit);
    }

    const SCAN: &str = "q 612 0 0 792 0 0 cm /Im Do Q";

    #[test]
    fn pdf_ocr_layer_is_text() {
        let ocr = "BT 3 Tr /F1 12 Tf 72 720 Td (Texto reconocido) Tj ET";
        let strips = "q 612 0 0 396 0 0 cm /Im Do Q q 612 0 0 396 0 396 cm /Im Do Q";
        // ocrmypdf escribe el texto debajo de la imagen; Tesseract, encima.
        for parts in [[SCAN, ocr], [ocr, SCAN], [strips, ocr]] {
            let d = parse_split(&parts);
            assert_eq!(all_text(&d).trim(), "Texto reconocido");
            assert!(d.ocr_layer && !d.needs_ocr, "{parts:?}");
            assert_eq!(d.hidden, 0, "{parts:?}");
        }
    }

    #[test]
    fn pdf_invisible_text_is_not_always_ocr() {
        let inv = "BT 3 Tr /F1 12 Tf 72 720 Td (INVISIBLE) Tj ET";
        let visible = "BT /F1 12 Tf 72 600 Td 0 Tr (Una pagina con su propio texto visible) Tj ET";
        let logo = "q 100 0 0 50 60 710 cm /Im Do Q";
        let half = "q 612 0 0 500 0 0 cm /Im Do Q";
        for parts in [
            vec![inv],
            vec![logo, inv],
            // La imagen es grande, pero el texto está fuera de ella.
            vec![half, inv],
            vec![SCAN, inv, visible],
            vec![SCAN, "BT 7 Tr /F1 12 Tf 72 720 Td (INVISIBLE) Tj ET"],
            vec![SCAN, "BT 3 Tr /F1 0.5 Tf 72 720 Td (INVISIBLE) Tj ET"],
            vec![SCAN, "/Z gs BT /F1 12 Tf 72 720 Td (INVISIBLE) Tj ET"],
        ] {
            let d = parse_split(&parts);
            assert!(!all_text(&d).contains("INVISIBLE"), "{parts:?}");
            assert_eq!((d.hidden, d.ocr_layer), (1, false), "{parts:?}");
        }
        assert!(parse_split(&[SCAN, "BT 7 Tr /F1 12 Tf 72 720 Td (INVISIBLE) Tj ET"]).needs_ocr);
    }

    /// Una página por elemento, con Helvetica en /F1.
    fn pages_of(pages: &[&str]) -> Doc {
        let mut d = Document::load_mem(&split_page(&[Vec::new()])).unwrap();
        let first = d.get_pages()[&1];
        let tree = d.get_dictionary(first).unwrap().get(b"Parent").unwrap();
        let tree = tree.as_reference().unwrap();
        let mut kids = Vec::new();
        for p in pages {
            let sid = d.add_object(Stream::new(Dictionary::new(), p.as_bytes().to_vec()));
            let mut page = d.get_dictionary(first).unwrap().clone();
            page.set("Contents", Object::Reference(sid));
            kids.push(d.add_object(page).into());
        }
        let node = d.get_object_mut(tree).unwrap().as_dict_mut().unwrap();
        node.set("Count", pages.len() as i64);
        node.set("Kids", Object::Array(kids));
        let mut bytes = Vec::new();
        d.save_to(&mut bytes).unwrap();
        let mut doc = parse(&bytes, &Limits::default()).unwrap();
        doc.finalize();
        doc
    }

    /// Líneas de texto: (tamaño, x, y, texto).
    fn lines_of(ls: &[(u32, u32, u32, &str)]) -> String {
        ls.iter()
            .map(|(s, x, y, t)| format!("BT /F1 {s} Tf {x} {y} Td ({t}) Tj ET\n"))
            .collect()
    }

    #[test]
    fn pdf_filled_paths_are_backgrounds() {
        let text = "1 1 1 rg BT /F1 14 Tf 120 525 Td (Titulo) Tj ET";
        for shape in [
            "100 500 m 400 500 l 400 560 l 100 560 l h f",
            // Pastilla con esquinas redondeadas.
            "110 500 m 390 500 l 396 500 400 504 400 510 c 400 550 l 400 556 396 560 390 560 c 110 560 l 104 560 100 556 100 550 c 100 510 l 100 504 104 500 110 500 c f",
        ] {
            let d = parse_split(&[&format!("0.1 0.2 0.5 rg {shape} {text}")]);
            assert_eq!((all_text(&d).trim(), d.hidden), ("Titulo", 0), "{shape}");
        }
        // Una diagonal cuya envolvente cubre el texto no es un fondo.
        let d = parse_split(&[&format!(
            "0.1 0.2 0.5 rg 100 500 m 400 560 l 400 561 l h f {text}"
        )]);
        assert_eq!((all_text(&d).trim(), d.hidden), ("", 1));
    }

    #[test]
    fn pdf_repeated_numbered_title_opens_its_own_section() {
        let issue = |body| {
            lines_of(&[
                (18, 72, 650, "1. Descripcion"),
                (11, 72, 620, body),
                (18, 72, 580, "2. Detalle"),
                (11, 72, 550, "Texto del detalle, con su punto final."),
            ])
        };
        let d = pages_of(&[
            &issue("La primera incidencia trata de los informes."),
            &issue("La segunda incidencia trata de los correos."),
        ]);
        let heads: Vec<_> = d
            .nodes
            .iter()
            .filter(|n| matches!(n.block, Block::Heading { .. }))
            .map(|n| (n.sid.as_str(), n.page))
            .collect();
        assert_eq!(heads, [("1", 1), ("2", 1), ("3", 2), ("4", 2)]);
    }

    #[test]
    fn pdf_lists_keep_their_first_number() {
        for (items, first) in [
            (["5) cinco", "6) seis"], Some(5)),
            (["b\\) be", "c\\) ce"], Some(2)),
            (["- uno", "- dos"], None),
        ] {
            let items = items.map(|i| i.replace(')', "\\)").replace("\\\\", "\\"));
            let d = pages_of(&[&lines_of(&[
                (11, 72, 600, "Los requisitos que siguen son obligatorios."),
                (11, 72, 560, &items[0]),
                (11, 72, 546, &items[1]),
            ])]);
            assert!(
                matches!(&d.nodes[..], [_, Node { block: Block::List { ordered, items }, .. }]
                    if *ordered == first && items.len() == 2),
                "{first:?}: {:?}",
                d.nodes
            );
        }
    }

    #[test]
    fn pdf_block_split_by_a_page_spans_both() {
        let d = pages_of(&[
            &lines_of(&[(11, 72, 400, "Este parrafo no termina en esta pagina y")]),
            &lines_of(&[(11, 72, 400, "continua en la siguiente hasta su punto.")]),
        ]);
        assert_eq!(d.nodes.len(), 1, "{:?}", d.nodes);
        assert_eq!((d.nodes[0].page, d.nodes[0].page_end), (1, 2));
        // Dos listas que empiezan en 1 no son la misma.
        let list = lines_of(&[(11, 72, 400, "1\\) uno"), (11, 72, 386, "2\\) dos")]);
        assert_eq!(pages_of(&[&list, &list]).nodes.len(), 2);
    }

    #[test]
    fn pdf_attachments_are_not_measured() {
        use pdf_extract::dictionary;
        use std::io::Write;
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        for _ in 0..80 {
            z.write_all(&vec![0u8; 1 << 20]).unwrap();
        }
        let bomb = z.finish().unwrap();
        let build = |also: &str| {
            let mut d = Document::load_mem(&split_page(&[
                b"BT /F1 11 Tf 72 720 Td (Hola) Tj ET".to_vec()
            ]))
            .unwrap();
            let id = d.add_object(Stream::new(
                dictionary! { "Type" => "EmbeddedFile", "Filter" => "FlateDecode" },
                bomb.clone(),
            ));
            let mut spec = dictionary! { "Type" => "Filespec", "EF" => dictionary! { "F" => id } };
            if !also.is_empty() {
                spec.set(also, id);
            }
            d.add_object(spec);
            let mut bytes = Vec::new();
            d.save_to(&mut bytes).unwrap();
            parse(&bytes, &Limits::default())
        };
        assert!(all_text(&build("").unwrap()).contains("Hola"));
        // Si algo más lo usa, se mide.
        assert_eq!(build("ToUnicode").unwrap_err().code, Code::Limit);
    }
}
