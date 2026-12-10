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
    let charset = part
        .content_type()
        .and_then(|c| c.attribute("charset"))
        .map(|c| Charset::from_label(c.as_bytes()).ok_or_else(malformed))
        .transpose()?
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
        let (s, bad) = charset.decode_checked(&decoded);
        if bad {
            return Err(malformed());
        }
        Cow::Owned(s.into_owned())
    };
    lim.read_total.set(lim.read_total.get() + out.len() as u64);
    Ok(out)
}

fn thread_start(line: &str) -> bool {
    line.eq_ignore_ascii_case("-----Original Message-----")
        || (line.starts_with("El ") && line.ends_with(" escribió:"))
}

fn plain_nodes(s: &str, nodes: &mut Vec<Node>) {
    let mut lines = s.lines().peekable();
    while let Some(line) = lines.next() {
        let mut tail = thread_start(line.trim());
        if tail || line.trim_start().starts_with('>') {
            let mut quoted = line.to_owned();
            while let Some(next) =
                lines.next_if(|l| tail || l.trim_start().starts_with('>') || thread_start(l.trim()))
            {
                tail |= thread_start(next.trim());
                quoted.push('\n');
                quoted.push_str(next);
            }
            // Code preserva líneas hasta después de finalize y del análisis de riesgo.
            nodes.push(Node::new(Block::Code {
                lang: None,
                text: quoted,
            }));
        } else if !line.trim().is_empty() {
            nodes.push(Node::new(Block::Para(line.to_owned())));
        }
    }
}

pub fn collapse_quotes(nodes: &mut [Node]) {
    for node in nodes {
        if let Block::Code { lang: None, text } = &node.block
            && text
                .lines()
                .next()
                .is_some_and(|l| l.trim_start().starts_with('>') || thread_start(l.trim()))
        {
            node.block = Block::Para(format!("[cita: {} líneas]", text.lines().count()));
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
