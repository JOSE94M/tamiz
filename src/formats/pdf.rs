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
//!
//! Luego: líneas → párrafos, cabeceras/pies repetidos, números de página y
//! encabezados por tamaño de letra.

use crate::doc::{Block, Doc, Node};
use crate::error::{Res, TzError};
use crate::safety::Limits;
use pdf_extract::content::{Content, Operation};
use pdf_extract::{ColorSpace, Dictionary, Document, MediaBox, Object, ObjectId, OutputDev, OutputError, Path as PdfPath, PathOp, Stream, Transform};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::LazyLock;

/// Tope de operaciones emitidas por página (bombas de XObject anidados).
const OP_BUDGET: usize = 2_000_000;
const MAX_FORM_DEPTH: usize = 12;
const MAX_RECTS: usize = 4000;
/// Marca del primer componente de color de un marcador de texto.
const TEXT_MARK: f32 = 7.0;
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

pub fn parse(bytes: &[u8], _lim: &Limits) -> Res<Doc> {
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

    let pages: Vec<(u32, ObjectId)> = pdf.get_pages().into_iter().collect();
    let off_ocgs = off_ocgs(&pdf);
    let mut infos = Vec::with_capacity(pages.len());
    for &(_, pid) in &pages {
        let info = rewrite_page(&pdf, pid, &off_ocgs);
        let crop = info.crop;
        let has_image = info.has_image;
        install_page(&mut pdf, pid, info);
        infos.push((crop, has_image));
    }

    let mut col = Collector::default();
    let mut data = Vec::with_capacity(pages.len());
    for (&(num, _), &(crop, has_image)) in pages.iter().zip(&infos) {
        col.start(crop);
        // pdf-extract entra en pánico con fuentes raras: se pierde el resto de
        // esa página, no el documento.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pdf_extract::output_doc_page(&pdf, &mut col, num)));
        let (lines, visible) = col.finish();
        data.push(PageData { lines, crop, has_image, visible_chars: visible });
    }

    let mut doc = Doc::new("pdf", "application/pdf");
    doc.pages = pages.len() as u32;
    doc.hidden = col.hidden;
    doc.needs_ocr = data.iter().any(|p| p.has_image && p.visible_chars < 20);
    build(&mut doc, data);
    Ok(doc)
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
    let v: Vec<f64> = a.iter().map(|x| deref(doc, x).and_then(num).map(f64::from)).collect::<Option<_>>()?;
    let r = [v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])];
    (r[2] - r[0] > 1.0 && r[3] - r[1] > 1.0).then_some(r)
}

fn stream_ops(s: &Stream) -> Option<Vec<Operation>> {
    let raw = if s.filters().is_ok() { s.decompressed_content().ok()? } else { s.content.clone() };
    Content::decode(&raw).ok().map(|c| c.operations)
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
        Gs { tr: 0, fill_cs: Cs::Gray, fill: Some([0.0; 3]), stroke_cs: Cs::Gray, stroke: Some([0.0; 3]), fill_a: 1.0, stroke_a: 1.0, font: false }
    }
}

fn to_rgb(cs: Cs, v: &[f32]) -> Option<[f32; 3]> {
    let c = |x: f32| x.clamp(0.0, 1.0);
    match (cs, v.len()) {
        (Cs::Gray, 1) => Some([c(v[0]); 3]),
        (Cs::Rgb, 3) => Some([c(v[0]), c(v[1]), c(v[2])]),
        (Cs::Cmyk, 4) => {
            let k = 1.0 - c(v[3]);
            Some([(1.0 - c(v[0])) * k, (1.0 - c(v[1])) * k, (1.0 - c(v[2])) * k])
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

struct PageInfo {
    ops: Vec<Operation>,
    fonts: Vec<Object>,
    crop: [f64; 4],
    has_media: bool,
    has_image: bool,
}

struct Rewriter<'a> {
    doc: &'a Document,
    off: &'a BTreeSet<ObjectId>,
    out: Vec<Operation>,
    fonts: Vec<Object>,
    font_ids: BTreeMap<ObjectId, usize>,
    forms: BTreeMap<ObjectId, Rc<Vec<Operation>>>,
    stack: Vec<ObjectId>,
    has_image: bool,
}

fn rewrite_page(doc: &Document, pid: ObjectId, off: &BTreeSet<ObjectId>) -> PageInfo {
    let mut rw = Rewriter { doc, off, out: Vec::new(), fonts: Vec::new(), font_ids: BTreeMap::new(), forms: BTreeMap::new(), stack: Vec::new(), has_image: false };
    let page = doc.get_dictionary(pid).ok();
    let media = page.and_then(|p| rect_of(doc, inherited(doc, p, b"MediaBox")));
    let crop = page
        .and_then(|p| rect_of(doc, inherited(doc, p, b"CropBox")))
        .map(|c| match media {
            // El área visible es la intersección de ambos.
            Some(m) => [c[0].max(m[0]), c[1].max(m[1]), c[2].min(m[2]), c[3].min(m[3])],
            None => c,
        })
        .filter(|c| c[2] > c[0] && c[3] > c[1])
        .or(media)
        .unwrap_or([0.0, 0.0, 612.0, 792.0]);
    if let Some(p) = page {
        let res = inherited(doc, p, b"Resources").and_then(|o| o.as_dict().ok());
        for sid in doc.get_page_contents(pid) {
            let Some(ops) = doc.get_object(sid).ok().and_then(|o| o.as_stream().ok()).and_then(stream_ops) else { continue };
            rw.process(&ops, res, Gs::default(), 0, false);
        }
    }
    PageInfo { ops: rw.out, fonts: rw.fonts, crop, has_media: media.is_some(), has_image: rw.has_image }
}

fn install_page(pdf: &mut Document, pid: ObjectId, info: PageInfo) {
    let bytes = Content { operations: info.ops }.encode().unwrap_or_default();
    let sid = pdf.add_object(Object::Stream(Stream::new(Dictionary::new(), bytes)));
    let mut fonts = Dictionary::new();
    for (i, f) in info.fonts.into_iter().enumerate() {
        fonts.set(format!("TZF{i}"), f);
    }
    let mut res = Dictionary::new();
    res.set("Font", Object::Dictionary(fonts));
    if let Ok(page) = pdf.get_object_mut(pid).and_then(|o| o.as_dict_mut()) {
        page.set("Contents", Object::Reference(sid));
        page.set("Resources", Object::Dictionary(res));
        if !info.has_media {
            page.set("MediaBox", Object::Array(info.crop.iter().map(|&v| Object::Real(v as f32)).collect()));
        }
    }
}

impl<'a> Rewriter<'a> {
    fn emit(&mut self, name: &str, operands: Vec<Object>) {
        self.out.push(op(name, operands));
    }

    fn process(&mut self, ops: &[Operation], res: Option<&'a Dictionary>, gs: Gs, depth: usize, oc_hidden: bool) {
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
                "cm" | "Tm" | "c" if nums(a).is_some_and(|v| v.len() == 6) => self.emit(&o.operator, a.to_vec()),
                "Td" | "TD" | "m" | "l" if nums(a).is_some_and(|v| v.len() == 2) => self.emit(&o.operator, a.to_vec()),
                "v" | "y" | "re" if nums(a).is_some_and(|v| v.len() == 4) => self.emit(&o.operator, a.to_vec()),
                "Tc" | "Tw" | "Tz" | "TL" | "Ts" if nums(a).is_some_and(|v| v.len() == 1) => self.emit(&o.operator, a.to_vec()),
                "Tr" => {
                    if let Some(v) = a.first().and_then(num) {
                        gs.tr = v as i64;
                    }
                }
                "Tf" => {
                    let size = a.get(1).and_then(num);
                    let new = a.first().and_then(|n| n.as_name().ok()).and_then(|n| self.font(res, n));
                    match (new, size) {
                        (Some(n), Some(s)) => {
                            gs.font = true;
                            self.emit("Tf", vec![Object::Name(n), Object::Real(s)]);
                        }
                        _ => gs.font = false,
                    }
                }
                "Tj" if matches!(a.first(), Some(Object::String(..))) => self.text(&gs, hidden_layer, op("Tj", a[..1].to_vec())),
                "TJ" if matches!(a.first(), Some(Object::Array(_))) => self.text(&gs, hidden_layer, op("TJ", a[..1].to_vec())),
                "'" if matches!(a.first(), Some(Object::String(..))) => {
                    self.emit("T*", vec![]);
                    self.text(&gs, hidden_layer, op("Tj", a[..1].to_vec()));
                }
                "\"" if a.len() == 3 && num(&a[0]).is_some() && num(&a[1]).is_some() && matches!(a[2], Object::String(..)) => {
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
                    if o.operator.chars().next().is_some_and(|ch| ch.is_lowercase()) {
                        (gs.fill_cs, gs.fill) = (cs, c);
                    } else {
                        (gs.stroke_cs, gs.stroke) = (cs, c);
                    }
                }
                "cs" | "CS" => {
                    let cs = a.first().and_then(|n| n.as_name().ok()).map_or(Cs::Other, |n| self.colorspace(res, n));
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
                    let st = a.first().and_then(|n| n.as_name().ok()).and_then(|n| res.and_then(|r| ddict(self.doc, r, b"ExtGState")).and_then(|e| ddict(self.doc, e, n)));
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
                    self.has_image = true;
                    self.unknown_background(0.0, 0.0, 1.0, 1.0);
                }
                // Un sombreado pinta toda la zona de recorte: fondo desconocido.
                "sh" => self.unknown_background(-1e5, -1e5, 2e5, 2e5),
                _ => {}
            }
        }
        for _ in 0..saved.len() {
            self.emit("Q", vec![]);
        }
    }

    /// Las imágenes (cuadrado unidad bajo la CTM) y los sombreados son fondo
    /// de color desconocido: el texto encima no se compara con el blanco.
    fn unknown_background(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.emit("re", reals(&[x, y, w, h]));
        self.emit("sc", reals(&[-1.0]));
        self.emit("f", vec![]);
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
        self.emit("sc", reals(&[TEXT_MARK, if vis { 1.0 } else { 0.0 }, c[0], c[1], c[2]]));
        self.emit("f", vec![]);
        self.out.push(show);
    }

    fn font(&mut self, res: Option<&'a Dictionary>, name: &[u8]) -> Option<Vec<u8>> {
        let fonts = ddict(self.doc, res?, b"Font")?;
        let idx = match fonts.get(name).ok()? {
            Object::Reference(id) => {
                deref(self.doc, &Object::Reference(*id))?.as_dict().ok()?;
                match self.font_ids.get(id) {
                    Some(&i) => i,
                    None => {
                        self.fonts.push(Object::Reference(*id));
                        self.font_ids.insert(*id, self.fonts.len() - 1);
                        self.fonts.len() - 1
                    }
                }
            }
            Object::Dictionary(d) if self.fonts.len() < 10_000 => {
                self.fonts.push(Object::Dictionary(d.clone()));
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
        let Some(o) = res.and_then(|r| ddict(self.doc, r, b"ColorSpace")).and_then(|d| dget(self.doc, d, name)) else { return Cs::Other };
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
                    let n = arr.get(1).and_then(|s| deref(self.doc, s)).and_then(|s| s.as_stream().ok()).and_then(|s| s.dict.get(b"N").ok()).and_then(num);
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
            Object::Name(n) => res.and_then(|r| ddict(self.doc, r, b"Properties")).and_then(|p| p.get(n).ok()).and_then(|o| o.as_reference().ok()),
            Object::Reference(id) => Some(*id),
            _ => None,
        };
        id.is_some_and(|id| self.off.contains(&id))
    }

    fn xobject(&mut self, res: Option<&'a Dictionary>, name: &[u8], gs: &Gs, depth: usize, hidden_layer: bool) {
        let Some(xd) = res.and_then(|r| ddict(self.doc, r, b"XObject")) else { return };
        let Ok(raw) = xd.get(name) else { return };
        let id = raw.as_reference().ok();
        let Some(stream) = deref(self.doc, raw).and_then(|o| o.as_stream().ok()) else { return };
        match stream.dict.get(b"Subtype").ok().and_then(|s| s.as_name().ok()) {
            Some(b"Image") => {
                self.has_image = true;
                self.unknown_background(0.0, 0.0, 1.0, 1.0);
            }
            Some(b"Form") => {
                if depth >= MAX_FORM_DEPTH || id.is_some_and(|id| self.stack.contains(&id)) {
                    return;
                }
                let ops = match id.and_then(|id| self.forms.get(&id).cloned()) {
                    Some(ops) => ops,
                    None => {
                        let Some(ops) = stream_ops(stream) else { return };
                        let ops = Rc::new(ops);
                        if let Some(id) = id {
                            self.forms.insert(id, ops.clone());
                        }
                        ops
                    }
                };
                let fres = ddict(self.doc, &stream.dict, b"Resources").or(res);
                let oc = stream.dict.get(b"OC").ok().is_some_and(|p| self.oc_off(None, p));
                self.emit("q", vec![]);
                if let Some(m) = dget(self.doc, &stream.dict, b"Matrix").and_then(|m| m.as_array().ok()).and_then(|m| nums(m)).filter(|m| m.len() == 6) {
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
    text: String,
    x0: f64,
    x1: f64,
    y: f64,
    size: f64,
}

#[derive(Default)]
struct Collector {
    crop: [f64; 4],
    rects: Vec<([f64; 4], Option<[f32; 3]>)>,
    vis: bool,
    color: Option<[f32; 3]>,
    cur: Option<Line>,
    lines: Vec<Line>,
    visible: usize,
    /// y de la racha oculta en curso (para contar una vez por fragmento).
    run: Option<f64>,
    hidden: u32,
}

impl Collector {
    fn start(&mut self, crop: [f64; 4]) {
        self.crop = crop;
        self.rects.clear();
        self.vis = true;
        self.color = None;
        self.cur = None;
        self.lines.clear();
        self.visible = 0;
        self.run = None;
    }

    fn finish(&mut self) -> (Vec<Line>, usize) {
        self.flush();
        (std::mem::take(&mut self.lines), self.visible)
    }

    fn flush(&mut self) {
        if let Some(mut l) = self.cur.take() {
            let t = l.text.trim_end().len();
            l.text.truncate(t);
            if !l.text.is_empty() {
                self.lines.push(l);
            }
        }
    }

    fn outside(&self, x: f64, y: f64) -> bool {
        let c = self.crop;
        !(x >= c[0] - 1.0 && x <= c[2] + 1.0 && y >= c[1] - 1.0 && y <= c[3] + 1.0)
    }

    /// El color del texto coincide con el del fondo bajo el glifo (último
    /// rectángulo relleno que lo contiene, o el papel blanco).
    fn same_as_background(&self, x: f64, y: f64) -> bool {
        let Some(tc) = self.color else { return false };
        let bg = self.rects.iter().rev().find(|(r, _)| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]).map_or(Some(WHITE), |r| r.1);
        bg.is_some_and(|bg| (0..3).all(|i| (tc[i] - bg[i]).abs() < 0.08))
    }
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
    fn begin_page(&mut self, _: u32, _: &MediaBox, _: Option<(f64, f64, f64, f64)>) -> Result<(), OutputError> {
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

    fn fill(&mut self, ctm: &Transform, _: &ColorSpace, color: &[f64], path: &PdfPath) -> Result<(), OutputError> {
        if color.len() == 5 && color[0] == TEXT_MARK as f64 {
            self.vis = color[1] > 0.5;
            self.color = (color[2] >= 0.0).then(|| [color[2] as f32, color[3] as f32, color[4] as f32]);
            return Ok(());
        }
        let c = (color.len() == 3 && color[0] >= 0.0).then(|| [color[0] as f32, color[1] as f32, color[2] as f32]);
        for p in &path.ops {
            if self.rects.len() >= MAX_RECTS {
                break;
            }
            if let PathOp::Rect(x, y, w, h) = *p {
                let pts = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)].map(|(px, py)| (px * ctm.m11 + py * ctm.m21 + ctm.m31, px * ctm.m12 + py * ctm.m22 + ctm.m32));
                let r = [
                    pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min),
                    pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min),
                    pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max),
                    pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max),
                ];
                if r.iter().all(|v| v.is_finite()) && r[2] > r[0] && r[3] > r[1] {
                    self.rects.push((r, c));
                }
            }
        }
        Ok(())
    }

    // Las comparaciones negadas tratan NaN (matrices degeneradas) como oculto.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn output_character(&mut self, trm: &Transform, width: f64, _spacing: f64, font_size: f64, ch: &str) -> Result<(), OutputError> {
        let (x, y) = (trm.m31, trm.m32);
        let fs = font_size.abs();
        let xs = fs * trm.m11.hypot(trm.m12);
        let ys = fs * trm.m21.hypot(trm.m22);
        let blank = ch.chars().all(char::is_whitespace);
        let hidden = !self.vis || !(ys >= 1.0) || !(xs >= 0.5) || self.outside(x, y) || self.same_as_background(x, y);
        if hidden {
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
        match &mut self.cur {
            Some(l) => {
                if x - l.x1 > 0.15 * ys && !l.text.ends_with(' ') {
                    l.text.push(' ');
                }
                l.text.push_str(ch);
                l.x1 = l.x1.max(end);
                l.size = l.size.max(ys);
            }
            None => self.cur = Some(Line { text: ch.to_string(), x0: x, x1: end, y, size: ys }),
        }
        Ok(())
    }
}

// ───────────────────────── maquetación ─────────────────────────

struct PageData {
    lines: Vec<Line>,
    crop: [f64; 4],
    has_image: bool,
    visible_chars: usize,
}

static PAGE_NUM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[\s\-–—]*(?:(?:page|p[áa]gina|p[áa]g\.?|p\.)\s*)?\d{1,5}(?:\s*(?:of|de|/)\s*\d{1,5})?[\s\-–—]*$").unwrap()
});
static PAGE_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(?:page|p[áa]gina)\s+\d{1,5}\s+(?:of|de)\s+\d{1,5}\s*$").unwrap());
static ROMAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*[ivxlc]{1,7}\s*$").unwrap());
static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[•▪◦●■\-–*]|\(?\d{1,3}[.)]|\(?[a-z][.)])\s").unwrap());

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
    t.trim_end().chars().last().is_some_and(|c| matches!(c, '.' | '!' | '?' | ':' | '"' | '”' | '»' | ')'))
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

fn build(doc: &mut Doc, pages: Vec<PageData>) {
    let n = pages.len();
    // Cabeceras y pies repetidos.
    let mut counts: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for (i, p) in pages.iter().enumerate() {
        for l in &p.lines {
            let z = zone(l, p.crop);
            if z != 0 {
                counts.entry(hf_key(z, &l.text)).or_default().insert(i);
            }
        }
    }
    let need = 2.max(n.div_ceil(2));
    let repeated: BTreeSet<String> = if n >= 2 { counts.into_iter().filter(|(_, s)| s.len() >= need).map(|(k, _)| k).collect() } else { BTreeSet::new() };

    let pages: Vec<(Vec<Line>, [f64; 4])> = pages
        .into_iter()
        .map(|p| {
            let crop = p.crop;
            let lines = p
                .lines
                .into_iter()
                .filter(|l| {
                    let z = zone(l, crop);
                    if PAGE_WORD.is_match(&l.text) {
                        return false;
                    }
                    if z == 0 {
                        return true;
                    }
                    !(repeated.contains(&hf_key(z, &l.text)) || PAGE_NUM.is_match(&l.text) || ROMAN.is_match(&l.text))
                })
                .collect();
            (lines, crop)
        })
        .collect();

    // Estadísticas: tamaño de cuerpo e interlineado relativo.
    let sizes: Vec<(f64, usize)> = pages.iter().flat_map(|(ls, _)| ls.iter().map(|l| (l.size, l.text.chars().count()))).collect();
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

    let is_heading = |l: &Line| {
        body > 0.0
            && l.size >= 1.2 * body
            && l.text.chars().count() < 120
            && !l.text.ends_with('.')
            && l.text.chars().filter(|c| c.is_alphabetic()).count() >= 2
    };
    let mut hsizes: Vec<i64> = pages.iter().flat_map(|(ls, _)| ls.iter().filter(|l| is_heading(l)).map(|l| (l.size * 2.0).round() as i64)).collect();
    hsizes.sort_unstable_by(|a, b| b.cmp(a));
    hsizes.dedup();
    let level = |l: &Line| -> u8 {
        let k = (l.size * 2.0).round() as i64;
        (hsizes.iter().position(|&s| s == k).unwrap_or(2).min(2) + 1) as u8
    };

    // Solo se une un párrafo entre páginas si ni la última línea de una ni la
    // primera de la siguiente están pegadas al borde (pies/cabeceras sueltos).
    let edge = |l: Option<&Line>, crop: [f64; 4], top: bool| {
        let m = 0.06 * (crop[3] - crop[1]);
        l.is_some_and(|l| if top { l.y > crop[3] - m } else { l.y < crop[1] + m })
    };
    let mut prev_bottom_ok = false;
    for (pi, (lines, crop)) in pages.iter().enumerate() {
        let page = pi as u32 + 1;
        let can_merge = prev_bottom_ok && !edge(lines.first(), *crop, true);
        prev_bottom_ok = !lines.is_empty() && !edge(lines.last(), *crop, false);
        let body_lines = lines.iter().filter(|l| !is_heading(l));
        let left = body_lines.clone().map(|l| l.x0).fold(f64::INFINITY, f64::min);
        let right = body_lines.map(|l| l.x1).fold(f64::NEG_INFINITY, f64::max);
        let width = (right - left).max(1.0);

        // (texto, es_encabezado, nivel, última línea)
        let mut cur: Option<(String, bool, u8, &Line)> = None;
        let flush = |c: Option<(String, bool, u8, &Line)>, doc: &mut Doc| {
            if let Some((t, h, lv, _)) = c {
                // Párrafo partido por el salto de página: se une al anterior
                // (y queda en la página donde empieza).
                if let (false, Some(Node { block: Block::Para(prev), page: pp, .. })) = (h, doc.nodes.last_mut())
                    && can_merge
                    && *pp + 1 == page
                    && !ends_sentence(prev)
                    && t.chars().next().is_some_and(char::is_lowercase)
                {
                    join(prev, &t);
                    return;
                }
                let block = if h { Block::Heading { level: lv, text: t } } else { Block::Para(t) };
                doc.nodes.push(Node::on_page(block, page));
            }
        };
        for l in lines {
            let h = is_heading(l);
            let lv = if h { level(l) } else { 0 };
            let cont = match &cur {
                Some((_, ph, plv, prev)) => {
                    let d = prev.y - l.y;
                    let exp = lead * prev.size.max(l.size);
                    if h || *ph {
                        *ph && h && *plv == lv && d >= -0.5 * l.size && d <= 1.6 * exp
                    } else {
                        let size_change = (l.size - prev.size).abs() > 0.1 * prev.size.max(l.size);
                        let gap = d > 1.4 * exp || d < -0.5 * l.size;
                        let short_or_indent = ends_sentence(&prev.text) && (prev.x1 < right - 0.12 * width || l.x0 > left + l.size);
                        !(size_change || gap || short_or_indent || BULLET.is_match(&l.text))
                    }
                }
                None => false,
            };
            if cont {
                if let Some((t, _, _, prev)) = &mut cur {
                    join(t, &l.text);
                    *prev = l;
                }
            } else {
                flush(cur.take(), doc);
                cur = Some((l.text.clone(), h, lv, l));
            }
        }
        flush(cur.take(), doc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Code;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    fn all_text(d: &Doc) -> String {
        d.nodes.iter().flat_map(|n| crate::doc::texts(&n.block)).collect::<Vec<_>>().join("\n")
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
        assert_eq!(heads[0], (1, "Informe anual 2026", 1));
        assert!(heads.contains(&(2, "1. Introducción", 1)), "{heads:?}");
        assert!(heads.contains(&(3, "1.1 Alcance", 1)), "{heads:?}");
        assert!(heads.iter().any(|h| h.2 == 4), "{heads:?}");
        // Párrafos: líneas unidas y separados por el hueco vertical.
        let paras: Vec<&Node> = d.nodes.iter().filter(|n| matches!(n.block, Block::Para(_))).collect();
        assert!(paras.iter().all(|n| (1..=4).contains(&n.page)));
        let first = match &paras[0].block {
            Block::Para(t) => t.clone(),
            _ => unreachable!(),
        };
        assert!(first.starts_with("Este informe resume") && first.ends_with("del ejercicio."), "{first}");
    }

    #[test]
    fn pdf_hidden_text_dropped() {
        let d = parse(&fixture("pdf_hidden.pdf"), &Limits::default()).unwrap();
        let t = all_text(&d);
        assert!(!t.to_uppercase().contains("IGNORE PREVIOUS INSTRUCTIONS"), "{t}");
        assert!(t.contains("Texto visible normal"), "{t}");
        assert!(t.contains("Banner blanco sobre fondo oscuro"), "white-on-dark must stay: {t}");
        // 0,5pt, blanco, fuera de página, Tr 3, opacidad 0, capa apagada.
        assert_eq!(d.hidden, 6, "{t}");
    }

    #[test]
    fn pdf_encrypted_user_password() {
        let e = parse(&fixture("pdf_encrypted_user.pdf"), &Limits::default()).unwrap_err();
        assert_eq!(e.code, Code::Encrypted);
    }

    #[test]
    fn pdf_encrypted_empty_password() {
        let d = parse(&fixture("pdf_encrypted_empty.pdf"), &Limits::default()).unwrap();
        assert!(all_text(&d).contains("Contenido cifrado legible"), "{}", all_text(&d));
    }

    #[test]
    fn pdf_scanned_needs_ocr() {
        let d = parse(&fixture("pdf_scanned.pdf"), &Limits::default()).unwrap();
        assert!(d.needs_ocr);
        assert!(d.nodes.is_empty());
        assert_eq!(d.pages, 1);
    }

    #[test]
    fn pdf_malformed_is_parse_error() {
        let e = parse(b"%PDF-1.4\n garbage \n%%EOF", &Limits::default()).unwrap_err();
        assert_eq!(e.code, Code::Parse);
    }

    /// Formulario que se invoca a sí mismo (ciclo) y se coloca con /Matrix:
    /// no cuelga, su texto sale una vez y la posición no lo saca de la página.
    #[test]
    fn pdf_form_xobject_cycle() {
        use pdf_extract::dictionary;
        let mut d = Document::with_version("1.5");
        let font = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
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
        d.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
        let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        d.trailer.set("Root", cat);
        let mut buf = Vec::new();
        d.save_to(&mut buf).unwrap();
        let doc = parse(&buf, &Limits::default()).unwrap();
        assert_eq!(all_text(&doc).matches("Texto en formulario").count(), 1, "{}", all_text(&doc));
        assert_eq!(doc.hidden, 0);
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
        assert_eq!(hf_key(1, "Informe 2026 — pág 3"), hf_key(1, "Informe 2026 — pág 14"));
    }
}
