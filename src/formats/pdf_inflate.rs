//! Topes de descompresión de PDF (bombas): todo flujo que lopdf pueda
//! decodificar se mide antes de usarlo, capa a capa y en *streaming*.
//!
//! Imita a lopdf 0.42 (`Stream::decompressed_content`), que es quien de verdad
//! descomprime: aplica la cadena `/Filter` en orden y solo conoce `FlateDecode`
//! (con reintento *raw deflate* si zlib falla antes de dar un byte),
//! `LZWDecode` y `ASCII85Decode`; con cualquier otro filtro falla entero y no
//! hay nada que medir. La medida es una cota superior: ante datos corruptos
//! puede contar algo de más, nunca de menos.

use crate::error::{Res, TzError};
use flate2::read::{DeflateDecoder, ZlibDecoder};
use pdf_extract::{Object, Stream};
use std::cell::Cell;
use std::io::{BufReader, Read};

/// Por flujo y capa, y suma por documento.
pub const MAX_STREAM_BYTES: u64 = 64 << 20;
pub const MAX_DOC_INFLATE: u64 = 256 << 20;
/// Más filtros encadenados no aparece en PDF legítimos; sin tope, una cadena
/// de miles anidaría lectores hasta desbordar la pila.
const MAX_FILTERS: usize = 8;

#[derive(Default)]
pub struct Inflate {
    pub total: u64,
}

#[derive(Debug, Default)]
pub struct StreamMeasure {
    pub bytes: u64,
    pub invalid_raw: bool,
}

#[derive(Default)]
struct DecodeStatus {
    over: Cell<bool>,
    invalid_raw: Cell<bool>,
}

impl Inflate {
    /// Mide un flujo ya cargado por lopdf.
    pub fn measure_stream(&mut self, st: &Stream) -> Res<StreamMeasure> {
        let Ok(names) = st.filters() else {
            return Ok(StreamMeasure {
                bytes: st.content.len() as u64,
                invalid_raw: false,
            }); // sin filtro: lopdf lo usa tal cual
        };
        let early = st
            .dict
            .get(b"DecodeParms")
            .and_then(Object::as_dict)
            .ok()
            .and_then(|p| p.get(b"EarlyChange").ok())
            .and_then(|v| v.as_i64().ok())
            .is_none_or(|v| v != 0);
        self.measure_chain(&st.content, &names, early)
    }

    /// Mide `data` decodificado con la cadena `names` (orden de /Filter).
    pub fn measure_chain(
        &mut self,
        data: &[u8],
        names: &[&[u8]],
        early: bool,
    ) -> Res<StreamMeasure> {
        if names.len() > MAX_FILTERS {
            return Err(TzError::limit(format!(
                "pdf stream chains {} filters (max {MAX_FILTERS})",
                names.len()
            )));
        }
        let Some(chain) = names
            .iter()
            .map(|n| Filter::from_name(n, early))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(StreamMeasure::default()); // lopdf no sabe decodificarlo
        };
        let status = DecodeStatus::default();
        let n = count(open(data, &chain, &status), &status.over)?;
        self.total += n;
        if self.total > MAX_DOC_INFLATE {
            return Err(TzError::limit(format!(
                "pdf streams inflate beyond {} MiB in total",
                MAX_DOC_INFLATE >> 20
            )));
        }
        Ok(StreamMeasure {
            bytes: n,
            invalid_raw: status.invalid_raw.get(),
        })
    }
}

/// Cuenta bytes sin guardarlos. Error 13 si alguna capa (la última o una
/// intermedia, que lopdf tendría entera en memoria) pasa del tope por flujo.
fn count(mut r: impl Read, over: &Cell<bool>) -> Res<u64> {
    let mut buf = vec![0u8; 64 << 10];
    let mut n = 0u64;
    loop {
        match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k as u64,
        }
    }
    if over.get() {
        return Err(TzError::limit(format!(
            "pdf stream inflates beyond {} MiB",
            MAX_STREAM_BYTES >> 20
        )));
    }
    Ok(n)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Filter {
    Flate,
    Lzw { early: bool },
    A85,
}

impl Filter {
    /// Solo los nombres completos que reconoce lopdf 0.42.
    fn from_name(n: &[u8], early: bool) -> Option<Self> {
        match n {
            b"FlateDecode" => Some(Filter::Flate),
            b"LZWDecode" => Some(Filter::Lzw { early }),
            b"ASCII85Decode" => Some(Filter::A85),
            _ => None,
        }
    }
}

/// Lector de `data` con `chain` aplicada: el último filtro envuelve al resto.
/// Cada capa va acotada por `Capped`, que marca `over` al pasar del tope.
fn open<'a>(data: &'a [u8], chain: &'a [Filter], status: &'a DecodeStatus) -> Box<dyn Read + 'a> {
    let Some((last, rest)) = chain.split_last() else {
        return Box::new(data);
    };
    let inner = open(data, rest, status);
    let layer: Box<dyn Read + 'a> = match last {
        Filter::Flate => Box::new(FlateRead {
            data,
            prefix: rest,
            status,
            emitted: false,
            state: FState::Zlib(ZlibDecoder::new(inner)),
        }),
        Filter::Lzw { early } => Box::new(LzwRead::new(inner, *early)),
        Filter::A85 => Box::new(A85Read::new(inner)),
    };
    Box::new(Capped {
        inner: layer,
        n: 0,
        over: &status.over,
    })
}

/// Corta una capa en `MAX_STREAM_BYTES` (fin de datos) y lo anota en `over`.
struct Capped<'a> {
    inner: Box<dyn Read + 'a>,
    n: u64,
    over: &'a Cell<bool>,
}

impl Read for Capped<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.n > MAX_STREAM_BYTES {
            return Ok(0);
        }
        let k = self.inner.read(out)?;
        self.n += k as u64;
        if self.n > MAX_STREAM_BYTES {
            self.over.set(true);
            return Ok(0);
        }
        Ok(k)
    }
}

enum FState<'a> {
    Zlib(ZlibDecoder<Box<dyn Read + 'a>>),
    Raw(DeflateDecoder<Box<dyn Read + 'a>>),
    Done,
}

/// Flate como lopdf: si zlib falla sin haber dado ningún byte (cabecera
/// inválida), reintenta *raw deflate* saltando los 2 primeros bytes.
struct FlateRead<'a> {
    data: &'a [u8],
    prefix: &'a [Filter],
    status: &'a DecodeStatus,
    emitted: bool,
    state: FState<'a>,
}

impl Read for FlateRead<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let r = match &mut self.state {
                FState::Zlib(d) => d.read(out),
                FState::Raw(d) => d.read(out),
                FState::Done => return Ok(0),
            };
            match r {
                Ok(0) => self.state = FState::Done,
                Ok(n) => {
                    self.emitted = true;
                    return Ok(n);
                }
                Err(_) if !self.emitted && matches!(self.state, FState::Zlib(_)) => {
                    // Se reabre la entrada desde el principio (las capas
                    // anteriores son deterministas) y se saltan 2 bytes.
                    let mut inner = open(self.data, self.prefix, self.status);
                    let mut skip = [0u8; 2];
                    self.state = match inner.read_exact(&mut skip) {
                        Ok(()) => FState::Raw(DeflateDecoder::new(inner)),
                        Err(_) => FState::Done,
                    };
                }
                Err(_) if matches!(self.state, FState::Raw(_)) => {
                    self.status.invalid_raw.set(true);
                    self.state = FState::Done;
                }
                Err(_) => self.state = FState::Done,
            }
        }
    }
}

/// LZW con weezl, configurado como lopdf (MSB, 8 bits, `EarlyChange`).
struct LzwRead<R> {
    inner: R,
    dec: weezl::decode::Decoder,
    buf: Vec<u8>,
    start: usize,
    end: usize,
    eof: bool,
    done: bool,
}

impl<R: Read> LzwRead<R> {
    fn new(inner: R, early: bool) -> Self {
        use weezl::{BitOrder, decode::Decoder};
        let dec = if early {
            Decoder::with_tiff_size_switch(BitOrder::Msb, 8)
        } else {
            Decoder::new(BitOrder::Msb, 8)
        };
        LzwRead {
            inner,
            dec,
            buf: vec![0u8; 64 << 10],
            start: 0,
            end: 0,
            eof: false,
            done: false,
        }
    }
}

impl<R: Read> Read for LzwRead<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.done || out.is_empty() {
            return Ok(0);
        }
        loop {
            if self.start == self.end && !self.eof {
                match self.inner.read(&mut self.buf) {
                    Ok(0) | Err(_) => self.eof = true,
                    Ok(n) => (self.start, self.end) = (0, n),
                }
            }
            let r = self.dec.decode_bytes(&self.buf[self.start..self.end], out);
            self.start += r.consumed_in;
            let stalled = r.consumed_in == 0 && r.consumed_out == 0;
            if matches!(r.status, Ok(weezl::LzwStatus::Done) | Err(_))
                || (stalled && (self.eof || self.start < self.end))
            {
                self.done = true;
            }
            if r.consumed_out > 0 || self.done {
                return Ok(r.consumed_out);
            }
        }
    }
}

/// ASCII85 como lopdf: ignora espacios, `z` = 4 ceros, termina en el primer
/// carácter fuera de `!`..=`u` (incluido `~>`) y vacía el grupo parcial.
struct A85Read<R> {
    inner: BufReader<R>,
    group: u64,
    count: usize,
    pending: [u8; 4],
    pos: usize,
    len: usize,
    done: bool,
}

impl<R: Read> A85Read<R> {
    fn new(inner: R) -> Self {
        A85Read {
            inner: BufReader::new(inner),
            group: 0,
            count: 0,
            pending: [0; 4],
            pos: 0,
            len: 0,
            done: false,
        }
    }

    /// Emite el grupo actual (completo o parcial) como bytes pendientes.
    fn flush(&mut self, partial: bool) {
        let mut g = self.group;
        let keep = if partial {
            for _ in self.count..5 {
                g = g * 85 + 84;
            }
            self.count.saturating_sub(1)
        } else {
            4
        };
        self.pending = (g as u32).to_be_bytes();
        (self.pos, self.len) = (0, keep);
        (self.group, self.count) = (0, 0);
    }
}

impl<R: Read> Read for A85Read<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut n = 0;
        while n < out.len() {
            if self.pos < self.len {
                out[n] = self.pending[self.pos];
                self.pos += 1;
                n += 1;
                continue;
            }
            if self.done {
                break;
            }
            let mut b = [0u8; 1];
            let c = match self.inner.read(&mut b) {
                Ok(1) => b[0],
                _ => 0, // fin de entrada: cierra como un carácter final
            };
            match c {
                b'z' if self.count == 0 => {
                    (self.pending, self.pos, self.len) = ([0; 4], 0, 4);
                }
                c if c.is_ascii_whitespace() => {}
                b'!'..=b'u' => {
                    self.group = self.group * 85 + u64::from(c - b'!');
                    self.count += 1;
                    if self.count == 5 {
                        self.flush(false);
                    }
                }
                _ => {
                    self.flush(true);
                    self.done = true;
                }
            }
        }
        Ok(n)
    }
}

/// Mide en los bytes crudos los flujos /ObjStm y /XRef, que lopdf
/// descomprime durante la carga (antes de que podamos intervenir).
pub fn prescan_load_streams(bytes: &[u8], budget: &mut Inflate) -> Res<()> {
    let mut i = 0;
    while let Some(off) = find(&bytes[i..], b"stream") {
        let at = i + off;
        i = at + 6;
        if at >= 3 && &bytes[at - 3..at] == b"end" {
            continue;
        }
        let data = match bytes.get(i..) {
            Some([b'\r', b'\n', ..]) => i + 2,
            Some([b'\n', ..]) | Some([b'\r', ..]) => i + 1,
            _ => continue,
        };
        let from = at.saturating_sub(4096);
        let head = &bytes[from..at];
        let dict = match rfind(head, b"obj") {
            Some(p) => &head[p..],
            None => head,
        };
        if find(dict, b"/ObjStm").is_none() && find(dict, b"/XRef").is_none() {
            continue;
        }
        let names = raw_filters(dict);
        if names.is_empty() {
            continue;
        }
        let end = find(&bytes[data..], b"endstream").map_or(bytes.len(), |e| data + e);
        let early = find(dict, b"/EarlyChange 0").is_none();
        budget.measure_chain(&bytes[data..end], &names, early)?;
    }
    Ok(())
}

/// Nombres de `/Filter /X` o `/Filter [/X /Y]` en un diccionario sin parsear.
fn raw_filters(dict: &[u8]) -> Vec<&[u8]> {
    let Some(p) = find(dict, b"/Filter") else {
        return Vec::new();
    };
    let rest = &dict[p + 7..];
    let rest = &rest[rest.iter().take_while(|c| c.is_ascii_whitespace()).count()..];
    let (body, many) = match rest.first() {
        Some(b'[') => (
            &rest[1..rest.iter().position(|&c| c == b']').unwrap_or(rest.len())],
            true,
        ),
        Some(b'/') => (rest, false),
        _ => return Vec::new(),
    };
    let delim = |c: &u8| c.is_ascii_whitespace() || b"/[]<>()%".contains(c);
    let mut out = Vec::new();
    let mut s = body;
    while let Some(k) = s.iter().position(|&c| c == b'/') {
        let name = &s[k + 1..];
        let len = name.iter().position(delim).unwrap_or(name.len());
        out.push(&name[..len]);
        s = &name[len..];
        if !many {
            break;
        }
    }
    out
}

pub fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

fn rfind(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).rposition(|w| w == n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Code;
    use std::io::Write;

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(data).unwrap();
        z.finish().unwrap()
    }

    fn decode(data: &[u8], chain: &[Filter]) -> Vec<u8> {
        let mut v = Vec::new();
        let status = DecodeStatus::default();
        open(data, chain, &status).read_to_end(&mut v).unwrap();
        v
    }

    fn a85(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for ch in data.chunks(4) {
            let mut g = [0u8; 4];
            g[..ch.len()].copy_from_slice(ch);
            let mut v = u32::from_be_bytes(g) as u64;
            if ch.len() == 4 && v == 0 {
                out.push(b'z');
                continue;
            }
            let mut d = [0u8; 5];
            for x in d.iter_mut().rev() {
                *x = (v % 85) as u8 + b'!';
                v /= 85;
            }
            out.extend_from_slice(&d[..ch.len() + 1]);
        }
        out.extend_from_slice(b"~>");
        out
    }

    #[test]
    fn decoders_match_lopdf() {
        use pdf_extract::dictionary;
        let text = b"BT /F1 12 Tf (hola mundo) Tj ET\n".repeat(50);
        let lzw = weezl::encode::Encoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
            .encode(&text)
            .unwrap();
        let cases: Vec<(Vec<u8>, Vec<Filter>, Object)> = vec![
            (zlib(&text), vec![Filter::Flate], "FlateDecode".into()),
            (a85(&text), vec![Filter::A85], "ASCII85Decode".into()),
            (
                a85(&zlib(&text)),
                vec![Filter::A85, Filter::Flate],
                vec!["ASCII85Decode".into(), "FlateDecode".into()].into(),
            ),
            (
                zlib(&zlib(&text)),
                vec![Filter::Flate, Filter::Flate],
                vec!["FlateDecode".into(), "FlateDecode".into()].into(),
            ),
            (lzw, vec![Filter::Lzw { early: true }], "LZWDecode".into()),
            // Cabecera zlib inválida: lopdf reintenta raw deflate desde el byte 2.
            (
                [b"\x00\x00".as_slice(), &zlib(&text)[2..]].concat(),
                vec![Filter::Flate],
                "FlateDecode".into(),
            ),
        ];
        for (data, chain, filter) in cases {
            let st = Stream::new(dictionary! { "Filter" => filter }, data.clone());
            let want = st.decompressed_content().unwrap();
            assert_eq!(decode(&data, &chain), want, "{chain:?}");
        }
        // Grupo parcial de ASCII85.
        assert_eq!(decode(&a85(b"abcdefg"), &[Filter::A85]), b"abcdefg");
    }

    #[test]
    fn caps_per_stream_total_and_chain_length() {
        let bomb = zlib(&vec![0u8; (MAX_STREAM_BYTES + 1) as usize]);
        let mut b = Inflate::default();
        let e = b.measure_chain(&bomb, &[b"FlateDecode"], true).unwrap_err();
        assert_eq!(e.code, Code::Limit);
        // La bomba en la segunda capa también cuenta.
        let e = b
            .measure_chain(&zlib(&bomb), &[b"FlateDecode", b"FlateDecode"], true)
            .unwrap_err();
        assert_eq!(e.code, Code::Limit);
        let mut b = Inflate {
            total: MAX_DOC_INFLATE - 10,
        };
        let e = b
            .measure_chain(&zlib(&[0u8; 100]), &[b"FlateDecode"], true)
            .unwrap_err();
        assert_eq!(e.code, Code::Limit);
        let many = vec![b"FlateDecode".as_slice(); MAX_FILTERS + 1];
        assert_eq!(
            Inflate::default()
                .measure_chain(b"", &many, true)
                .unwrap_err()
                .code,
            Code::Limit
        );
        // Capa intermedia que se infla aunque la última no emita nada: lopdf
        // la tendría entera en memoria.
        let spaces = zlib(&vec![b' '; (MAX_STREAM_BYTES + 1) as usize]);
        let e = Inflate::default()
            .measure_chain(&spaces, &[b"FlateDecode", b"ASCII85Decode"], true)
            .unwrap_err();
        assert_eq!(e.code, Code::Limit);
        // Filtro que lopdf no sabe decodificar: nada que medir.
        Inflate::default()
            .measure_chain(&bomb, &[b"RunLengthDecode"], true)
            .unwrap();
    }

    #[test]
    fn raw_filter_names() {
        assert_eq!(
            raw_filters(b"<< /Type /ObjStm /Filter /FlateDecode /N 3 >>"),
            vec![b"FlateDecode".as_slice()]
        );
        assert_eq!(
            raw_filters(b"<</Filter[/ASCII85Decode/FlateDecode]/Type/XRef>>"),
            vec![b"ASCII85Decode".as_slice(), b"FlateDecode"]
        );
        assert!(raw_filters(b"<< /Type /XRef >>").is_empty());
    }
}
