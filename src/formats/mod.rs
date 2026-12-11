//! Detección del tipo real (bytes mágicos > extensión) y despacho al parser.

pub mod data;
pub mod docx;
pub mod eml;
pub mod epub;
pub mod html;
pub mod pdf;
pub mod pdf_inflate;
pub mod pptx;
pub mod sheet;
pub mod text;

use crate::doc::Doc;
use crate::error::{Code, Res, TzError};
use crate::safety::{Limits, open_zip, read_entry_str};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetKind {
    Xlsx,
    Xls,
    Ods,
}

pub const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";

pub fn parse(path: &Path, bytes: &[u8], lim: &Limits) -> Res<Doc> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let head = &bytes[..bytes.len().min(1024)];

    // %PDF- al principio (tras espacios/BOM), o en el primer KiB si la
    // extensión es .pdf (la especificación tolera basura previa).
    let trimmed = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let lead = trimmed
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(0);
    if trimmed[lead..].starts_with(b"%PDF-")
        || ext == "pdf" && head.windows(5).any(|w| w == b"%PDF-")
    {
        return pdf::parse(bytes, lim);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        let mut z = open_zip(bytes, lim)?;
        let names: Vec<String> = z
            .file_names()
            .filter_map(Result::ok)
            .map(|n| n.into_owned())
            .collect();
        let has = |n: &str| names.iter().any(|x| x == n);
        let mimetype = read_entry_str(&mut z, "mimetype", lim)?.unwrap_or_default();
        if has("word/document.xml") {
            return docx::parse(&mut z, lim);
        }
        if has("ppt/presentation.xml") {
            return pptx::parse(&mut z, lim);
        }
        if has("xl/workbook.xml") {
            return sheet::parse(bytes, SheetKind::Xlsx, lim);
        }
        if mimetype.trim() == "application/epub+zip"
            || has("META-INF/container.xml") && ext == "epub"
        {
            return epub::parse(&mut z, lim);
        }
        if mimetype.contains("opendocument.spreadsheet") {
            return sheet::parse(bytes, SheetKind::Ods, lim);
        }
        return Err(unsupported(&format!(
            "zip container ({})",
            if mimetype.is_empty() {
                "unknown"
            } else {
                mimetype.trim()
            }
        )));
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        // OOXML cifrado = contenedor OLE con el flujo "EncryptedPackage".
        let has = |stream: &str| {
            let name: Vec<u8> = stream.encode_utf16().flat_map(u16::to_le_bytes).collect();
            bytes.windows(name.len()).any(|w| w == name.as_slice())
        };
        if has("EncryptedPackage") {
            return Err(TzError::encrypted());
        }
        if ext == "xls" {
            return sheet::parse(bytes, SheetKind::Xls, lim);
        }
        if ext == "msg" || has("__substg1.0_") {
            return Err(TzError::new(
                Code::Unsupported,
                "unsupported format: Outlook message (.msg)",
                "save the message as .eml or .txt and retry",
            ));
        }
        return Err(unsupported("legacy OLE document (.doc/.ppt)"));
    }

    if bytes.starts_with(SQLITE_MAGIC) {
        return Err(TzError::new(
            Code::Unsupported,
            "unsupported format: SQLite database",
            "use `tamiz db FILE` to list its tables",
        ));
    }

    if ext == "eml" {
        return eml::parse(bytes, lim);
    }
    let text = decode_text(bytes).ok_or_else(|| {
        let mime = infer::get(bytes)
            .map(|t| t.mime_type())
            .unwrap_or("application/octet-stream");
        unsupported(mime)
    })?;
    let lower_head: String = text
        .chars()
        .take(512)
        .collect::<String>()
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" | "xhtml" | "email" => html::parse(&text),
        "csv" => data::csv(&text, b','),
        "tsv" | "tab" => data::csv(&text, b'\t'),
        "json" => data::json(&text),
        "md" | "markdown" | "mdx" => text::parse(&text, true),
        _ if lower_head.contains("<!doctype html")
            || lower_head.contains("<html")
            || html_fragment(&lower_head) =>
        {
            html::parse(&text)
        }
        _ => text::parse(&text, false),
    }
}

/// Un trozo de HTML sin cabecera (plantillas de correo): empieza por una de
/// las etiquetas con las que se maqueta.
fn html_fragment(lower: &str) -> bool {
    let Some(rest) = lower.trim_start().strip_prefix('<') else {
        return false;
    };
    let name = rest.split(|c: char| !c.is_ascii_alphanumeric()).next();
    matches!(
        name,
        Some("table" | "div" | "p" | "body" | "head" | "center" | "style" | "span")
    ) && rest.contains('>')
}

/// UTF-8 (con o sin BOM), UTF-16 con BOM, o Windows-1252 si no hay bytes NUL.
/// `None` = binario.
pub fn decode_text(b: &[u8]) -> Option<String> {
    if let Some(rest) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return Some(String::from_utf8_lossy(rest).into_owned());
    }
    for (bom, le) in [([0xFF, 0xFE], true), ([0xFE, 0xFF], false)] {
        if let Some(rest) = b.strip_prefix(&bom) {
            let u: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| {
                    if le {
                        u16::from_le_bytes(c)
                    } else {
                        u16::from_be_bytes(c)
                    }
                })
                .collect();
            return Some(String::from_utf16_lossy(&u));
        }
    }
    if b.contains(&0) {
        return None;
    }
    if let Ok(s) = std::str::from_utf8(b) {
        return Some(s.to_owned());
    }
    let cp1252 = |b| encoding_rs::WINDOWS_1252.decode_without_bom_handling(b).0;
    // UTF-8 con algún byte suelto: solo esos bytes son Windows-1252.
    let (mut multibyte, mut invalid) = (0usize, 0usize);
    for c in b.utf8_chunks() {
        multibyte += c.valid().chars().filter(|c| !c.is_ascii()).count();
        invalid += usize::from(!c.invalid().is_empty());
    }
    if multibyte <= invalid {
        return Some(cp1252(b).into_owned());
    }
    let mut s = String::with_capacity(b.len());
    for c in b.utf8_chunks() {
        s.push_str(c.valid());
        s.push_str(&cp1252(c.invalid()));
    }
    Some(s)
}

pub fn unsupported(what: &str) -> TzError {
    TzError::new(
        Code::Unsupported,
        format!("unsupported format: {what}"),
        "supported: pdf docx pptx xlsx xls ods epub eml html md txt csv tsv json; convert the file first",
    )
}
