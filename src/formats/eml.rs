//! Correo MIME local. Los adjuntos solo aportan metadatos sobre sus bytes codificados.
use crate::doc::{Block, Doc, Node, clean_inline};
use crate::error::{Code, Res, TzError};
use crate::safety::Limits;
use mail_parser::{Charset, HeaderForm, MessageParser, MessagePart, PartFlags};
use std::borrow::Cow;

fn malformed() -> TzError {
    TzError::parse("malformed MIME message")
}

fn attachment(part: &MessagePart<'_>) -> bool {
    part.is_attachment()
        || part.attachment_name().is_some()
        || part
            .content_disposition()
            .is_some_and(|d| d.is_attachment())
}

fn text<'a>(part: &MessagePart<'a>, lim: &Limits) -> Res<Cow<'a, str>> {
    let cap = lim
        .max_entry_bytes
        .min(lim.max_unzipped_bytes.saturating_sub(lim.read_total.get()));
    let limit = || TzError::limit("MIME body exceeds decoding budget");
    // Base64 y QP no expanden. Validar antes de asignar el buffer de transferencia.
    if part.raw_body().len() as u64 > cap {
        return Err(limit());
    }
    let (decoded, problems) = part.decoded_checked();
    if !problems.is_empty() || !part.has_known_transfer_encoding() {
        return Err(malformed());
    }
    // Una etiqueta desconocida se lee como UTF-8 o, si no lo es, Windows-1252.
    let charset = part
        .content_type()
        .and_then(|c| c.attribute("charset"))
        .and_then(|c| Charset::from_label(c.as_bytes()))
        .unwrap_or_default();
    // Camino UTF-8 sin expansión. Para los demás charsets se reserva un límite
    // superior conservador: hasta cuatro bytes UTF-8 por byte de entrada.
    let out = if charset == Charset::Utf8 && std::str::from_utf8(&decoded).is_ok() {
        match decoded {
            Cow::Borrowed(b) => Cow::Borrowed(std::str::from_utf8(b).map_err(|_| malformed())?),
            Cow::Owned(b) => Cow::Owned(String::from_utf8(b).map_err(|_| malformed())?),
        }
    } else {
        if (decoded.len() as u64).saturating_mul(4) > cap {
            return Err(limit());
        }
        // Un byte no válido no impide leer el resto.
        Cow::Owned(if charset == Charset::Utf8 {
            super::decode_text(&decoded).ok_or_else(malformed)?
        } else {
            charset.decode_checked(&decoded).0.into_owned()
        })
    };
    lim.read_total.set(lim.read_total.get() + out.len() as u64);
    Ok(out)
}

/// Principio del historial citado en `lines[0]`.
#[derive(PartialEq)]
enum Quote {
    No,
    /// `>` o una atribución («El … escribió:»): la cita son las líneas con `>`.
    Marked,
    /// Separador de Outlook: todo lo que sigue es el mensaje anterior.
    Rest,
}

fn quote_start(lines: &[&str]) -> Quote {
    let l = lines[0].trim();
    if l.starts_with('>') || attribution(l) {
        return Quote::Marked;
    }
    let dashed = l
        .strip_prefix("-----")
        .and_then(|r| r.strip_suffix("-----"));
    let separator = dashed.is_some_and(|t| {
        ["original message", "mensaje original"].contains(&t.trim().to_lowercase().as_str())
    });
    // Outlook sin separador: `De:` seguido de `Enviado:` o `Enviado el:`.
    let field = |l: &str, names: [&str; 2]| names.iter().any(|n| l.trim().starts_with(n));
    let header = field(l, ["De: ", "From: "])
        && lines
            .get(1)
            .is_some_and(|n| field(n, ["Enviado", "Sent:"]) && n.contains(':'));
    if separator || header {
        Quote::Rest
    } else {
        Quote::No
    }
}

fn attribution(l: &str) -> bool {
    l.starts_with("El ") && l.ends_with(" escribió:")
}

/// Líneas que ocupa la cita que empieza en `lines[0]`; 0 si no es una cita.
/// `marked`: más adelante hay líneas con `>`.
fn quote_len(lines: &[&str], marked: bool) -> usize {
    match quote_start(lines) {
        Quote::No => return 0,
        Quote::Rest => return lines.len(),
        Quote::Marked => {}
    }
    let mut n = 1;
    while n < lines.len() {
        // Entre la atribución y la cita puede haber líneas en blanco.
        let blank = lines[n..]
            .iter()
            .take_while(|l| l.trim().is_empty())
            .count();
        let after_attribution = attribution(lines[n - 1].trim());
        let next = if after_attribution { n + blank } else { n };
        match lines.get(next..).filter(|r| !r.is_empty()).map(quote_start) {
            Some(Quote::Marked) => n = next + 1,
            Some(Quote::Rest) => return lines.len(),
            // Atribución sin ninguna línea con `>`: el cliente no marca la
            // cita, así que es el resto del mensaje.
            _ if n == 1 && after_attribution && !marked => {
                return lines.len();
            }
            _ => break,
        }
    }
    n
}

fn plain_nodes(s: &str, nodes: &mut Vec<Node>) {
    let lines: Vec<&str> = s.lines().collect();
    let last = lines.iter().rposition(|l| l.trim_start().starts_with('>'));
    let mut i = 0;
    while i < lines.len() {
        let n = quote_len(&lines[i..], last.is_some_and(|m| m > i));
        if n > 0 {
            // Code preserva líneas hasta después de finalize y del análisis de riesgo.
            nodes.push(Node::new(Block::Code {
                lang: None,
                text: lines[i..i + n].join("\n"),
            }));
        } else if !lines[i].trim().is_empty() {
            nodes.push(Node::new(Block::Para(lines[i].to_owned())));
        }
        i += n.max(1);
    }
}

pub fn collapse_quotes(nodes: &mut [Node]) {
    for node in nodes {
        if let Block::Code { lang: None, text } = &node.block {
            let lines: Vec<&str> = text.lines().collect();
            if !lines.is_empty() && quote_start(&lines) != Quote::No {
                node.block = Block::Para(format!("[cita: {} líneas]", lines.len()));
            }
        }
    }
}

pub fn parse(bytes: &[u8], lim: &Limits) -> Res<Doc> {
    if bytes.len() as u64 > lim.max_file_bytes {
        return Err(TzError::limit("MIME input exceeds size limit"));
    }
    let mut parser = MessageParser::new()
        .max_parts(1000)
        .max_depth(16)
        .max_encoded_nesting(0);
    let names = ["From", "To", "Cc", "Date", "Subject"];
    for name in names {
        parser = parser.header(name, HeaderForm::Text);
    }
    let msg = parser.parse(bytes).ok_or_else(malformed)?;
    if msg
        .parts()
        .any(|p| p.flags().contains(PartFlags::LIMIT_REACHED))
    {
        return Err(TzError::limit("MIME part count or depth exceeded"));
    }
    if msg.headers().is_empty()
        || msg.parts().any(|p| {
            p.has_problems()
                || (p
                    .content_type()
                    .is_some_and(|c| c.ctype().eq_ignore_ascii_case("multipart"))
                    && !p.is_multipart())
        })
    {
        return Err(malformed());
    }
    let mut doc = Doc::new("eml", "message/rfc822");
    for name in names {
        for h in msg.headers().all(name) {
            if let Some(value) = h.value().as_text() {
                doc.nodes
                    .push(Node::new(Block::Para(format!("{name}: {value}"))));
            }
        }
    }
    let before = doc.nodes.len();
    for p in msg.root().parts() {
        // Un multipart adjunto no convierte a sus descendientes en cuerpos.
        if std::iter::successors(p.parent(), |a| a.parent()).any(|a| attachment(&a)) {
            continue;
        }
        if attachment(&p) {
            let mime = p
                .content_type()
                .and_then(|c| Some(format!("{}/{}", c.ctype(), c.subtype()?)))
                .unwrap_or_else(|| "application/octet-stream".into());
            doc.attachments.push((
                clean_inline(p.attachment_name().unwrap_or("")),
                mime.to_ascii_lowercase(),
                p.raw_body().len(),
            ));
        }
    }
    let visible = |p: &MessagePart<'_>| {
        !attachment(p) && !std::iter::successors(p.parent(), |a| a.parent()).any(|a| attachment(&a))
    };
    for p in msg
        .text_body()
        .filter(visible)
        .filter(|p| p.content_type().is_none() || p.is_content_type("text", "plain"))
    {
        plain_nodes(&text(&p, lim)?, &mut doc.nodes);
    }
    if doc.nodes.len() == before {
        for p in msg
            .html_body()
            .filter(visible)
            .filter(|p| p.is_content_type("text", "html"))
        {
            let html = super::html::parse(&text(&p, lim)?)?;
            doc.hidden += html.hidden;
            crate::doc::push_hidden(&mut doc.hidden_text, &html.hidden_text);
            doc.faint += html.faint;
            doc.nodes.extend(html.nodes);
        }
    }
    if doc.nodes.len() == before {
        return Err(TzError::new(
            Code::Empty,
            "email has no readable body",
            "request a message with a text body",
        ));
    }
    Ok(doc)
}
