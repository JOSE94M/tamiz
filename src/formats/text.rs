//! Markdown (parser por líneas, sin dependencias) y texto plano.

use crate::doc::{Block, Doc, Node};
use crate::error::Res;

/// Quita controles ANSI y comprime repeticiones de líneas consecutivas.
pub fn compact_log(input: &str) -> String {
    fn strip_ansi(line: &str, clean: &mut Vec<u8>) {
        let bytes = line.as_bytes();
        clean.clear();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != 0x1b {
                clean.push(bytes[i]);
                i += 1;
                continue;
            }
            i += 1;
            match bytes.get(i) {
                Some(b'[') => {
                    i += 1;
                    while i < bytes.len() {
                        let b = bytes[i];
                        i += 1;
                        if (0x40..=0x7e).contains(&b) {
                            break;
                        }
                    }
                }
                Some(b']') => {
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1b && bytes.get(i + 1) == Some(&b'\\') {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                // Secuencia de dos bytes; un carácter multibyte no forma parte.
                Some(b) if b.is_ascii() => i += 1,
                _ => {}
            }
        }
    }
    fn flush(out: &mut String, line: &[u8], count: usize, first: &mut bool) {
        if !*first {
            out.push('\n');
        }
        *first = false;
        if count > 1 {
            out.push_str("[x");
            let _ = std::fmt::Write::write_fmt(out, format_args!("{count}"));
            out.push_str("] ");
        }
        out.push_str(std::str::from_utf8(line).expect("ANSI removal preserves UTF-8"));
    }

    let mut out = String::with_capacity(input.len());
    let mut pending = Vec::new();
    let mut current = Vec::new();
    let mut count = 0usize;
    let mut first = true;
    for raw in input.lines() {
        strip_ansi(raw, &mut current);
        if !current.is_empty() && current == pending {
            count += 1;
            continue;
        }
        if count > 0 {
            flush(&mut out, &pending, count, &mut first);
        }
        std::mem::swap(&mut pending, &mut current);
        current.clear();
        count = 1;
    }
    if count > 0 {
        flush(&mut out, &pending, count, &mut first);
    }
    if input.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Lenguaje de los bloques de un log: `risk` los analiza como prosa.
pub const LOG: &str = "log";

/// Log ya compactado: conserva las líneas, en tramos que `--query` puede elegir.
pub fn log(text: &str) -> Doc {
    let mut doc = Doc::new("txt", "text/plain");
    let lines: Vec<&str> = text.lines().collect();
    for part in lines.chunks(40) {
        doc.nodes.push(Node::new(Block::Code {
            lang: Some(LOG.into()),
            text: part.join("\n"),
        }));
    }
    doc
}

pub fn parse(text: &str, markdown: bool) -> Res<Doc> {
    if !markdown {
        let mut doc = Doc::new("txt", "text/plain");
        let mut para: Vec<&str> = Vec::new();
        for line in text.lines() {
            if line.trim().is_empty() {
                flush(&mut doc, &mut para);
            } else {
                para.push(line.trim());
            }
        }
        flush(&mut doc, &mut para);
        return Ok(doc);
    }
    let mut doc = Doc::new("md", "text/markdown");
    let (lines, hidden) = strip_comments(text);
    doc.hidden = hidden;
    blocks(&lines, &mut doc);
    Ok(doc)
}

fn flush(doc: &mut Doc, para: &mut Vec<&str>) {
    if !para.is_empty() {
        doc.nodes.push(Node::new(Block::Para(para.join(" "))));
        para.clear();
    }
}

/// Elimina comentarios HTML (también multilínea) fuera de bloques de código.
/// Cada comentario cuenta como oculto. Devuelve las líneas limpias y el número de comentarios.
fn strip_comments(text: &str) -> (Vec<String>, u32) {
    let mut out = Vec::new();
    let mut hidden = 0u32;
    let mut in_comment = false;
    let mut fence: Option<(char, usize)> = None;
    for line in text.lines() {
        if let Some((c, n)) = fence {
            if is_fence_close(line, c, n) {
                fence = None;
            }
            out.push(line.to_string());
            continue;
        }
        if !in_comment && let Some((c, n, _)) = fence_open(line) {
            fence = Some((c, n));
            out.push(line.to_string());
            continue;
        }
        let (clean, had) = strip_line(line, &mut in_comment, &mut hidden);
        if had && clean.trim().is_empty() {
            continue; // línea solo de comentario: desaparece por completo
        }
        out.push(clean);
    }
    (out, hidden)
}

/// Quita los comentarios de una línea. Devuelve el texto restante y si la línea tocó algún comentario.
fn strip_line(line: &str, in_comment: &mut bool, hidden: &mut u32) -> (String, bool) {
    let mut out = String::new();
    let mut had = *in_comment;
    let mut rest = line;
    loop {
        if *in_comment {
            match rest.find("-->") {
                Some(p) => {
                    *in_comment = false;
                    rest = &rest[p + 3..];
                }
                None => break,
            }
        } else {
            match rest.find("<!--") {
                Some(p) => {
                    out.push_str(&rest[..p]);
                    *hidden += 1;
                    had = true;
                    *in_comment = true;
                    rest = &rest[p + 4..];
                }
                None => {
                    out.push_str(rest);
                    break;
                }
            }
        }
    }
    (out, had)
}

/// Bloques a partir de las líneas ya limpias de comentarios.
fn blocks(ls: &[String], doc: &mut Doc) {
    let n = ls.len();
    let mut i = 0;
    while i < n {
        let line = ls[i].as_str();
        let t = line.trim();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if let Some((c, k, info)) = fence_open(line) {
            let lang = info.split_whitespace().next().map(str::to_string);
            i += 1;
            let mut body = Vec::new();
            while i < n && !is_fence_close(&ls[i], c, k) {
                body.push(ls[i].as_str());
                i += 1;
            }
            i += 1; // línea de cierre (o final del documento)
            doc.nodes.push(Node::new(Block::Code {
                lang,
                text: body.join("\n"),
            }));
            continue;
        }
        if let Some((level, text)) = atx(t) {
            doc.nodes.push(Node::new(Block::Heading { level, text }));
            i += 1;
            continue;
        }
        if is_thematic(t) {
            i += 1;
            continue;
        }
        if t.starts_with('>') {
            let mut para: Vec<&str> = Vec::new();
            while i < n && ls[i].trim_start().starts_with('>') {
                let s = ls[i].trim_start()[1..].trim();
                if s.is_empty() {
                    flush(doc, &mut para);
                } else {
                    para.push(s);
                }
                i += 1;
            }
            flush(doc, &mut para);
            continue;
        }
        if is_table_start(ls, i) {
            let mut rows = vec![split_row(line)];
            i += 2; // cabecera + separador
            while i < n && ls[i].contains('|') && !ls[i].trim().is_empty() {
                rows.push(split_row(&ls[i]));
                i += 1;
            }
            doc.nodes.push(Node::new(Block::Table { name: None, rows }));
            continue;
        }
        if list_marker(line).is_some() {
            let (ordered, items) = read_list(ls, &mut i);
            doc.nodes.push(Node::new(Block::List { ordered, items }));
            continue;
        }
        // Párrafo: líneas consecutivas no vacías; una línea seguida de === o --- es título.
        let mut para: Vec<&str> = Vec::new();
        while i < n {
            if ls[i].trim().is_empty() || (!para.is_empty() && starts_block(ls, i)) {
                break;
            }
            para.push(ls[i].trim());
            if let Some(level) = ls.get(i + 1).and_then(|u| setext_level(u)) {
                doc.nodes.push(Node::new(Block::Heading {
                    level,
                    text: para.join(" "),
                }));
                para.clear();
                i += 2;
                break;
            }
            i += 1;
        }
        flush(doc, &mut para);
    }
}

/// Apertura de valla ``` o ~~~: (carácter, longitud, información).
fn fence_open(line: &str) -> Option<(char, usize, &str)> {
    let t = line.trim_start();
    let c = t.chars().next()?;
    if c != '`' && c != '~' {
        return None;
    }
    let n = t.chars().take_while(|&x| x == c).count();
    if n < 3 {
        return None;
    }
    let info = t[n..].trim();
    if c == '`' && info.contains('`') {
        return None;
    }
    Some((c, n, info))
}

fn is_fence_close(line: &str, c: char, n: usize) -> bool {
    let t = line.trim();
    t.len() >= n && t.bytes().all(|b| b == c as u8)
}

/// `# Título` … `###### Título`; los `#` finales de cierre se quitan.
fn atx(t: &str) -> Option<(u8, String)> {
    let k = t.bytes().take_while(|&b| b == b'#').count();
    if k == 0 || k > 6 {
        return None;
    }
    let rest = &t[k..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    Some((k as u8, strip_closing(rest.trim()).to_string()))
}

fn strip_closing(body: &str) -> &str {
    let u = body.trim_end_matches('#');
    if u.len() == body.len() {
        body
    } else if u.is_empty() {
        ""
    } else if u.ends_with(char::is_whitespace) {
        u.trim_end()
    } else {
        body
    }
}

/// Regla horizontal: tres o más guiones, asteriscos o guiones bajos iguales.
fn is_thematic(t: &str) -> bool {
    let s: Vec<char> = t.chars().filter(|c| !c.is_whitespace()).collect();
    s.len() >= 3 && matches!(s[0], '-' | '*' | '_') && s.iter().all(|&c| c == s[0])
}

/// Subrayado de título setext: `===` (nivel 1) o `---` (nivel 2).
fn setext_level(s: &str) -> Option<u8> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else if t.bytes().all(|b| b == b'=') {
        Some(1)
    } else if t.bytes().all(|b| b == b'-') {
        Some(2)
    } else {
        None
    }
}

/// Marcador de elemento: (ordenada, contenido). Admite `- `, `* `, `+ `, `1. `, `1) `.
/// Número (`None` si es viñeta) y contenido de un elemento de lista.
fn list_marker(line: &str) -> Option<(Option<u32>, &str)> {
    let t = line.trim_start();
    for m in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(m) {
            return Some((None, rest.trim()));
        }
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits) {
        let after = &t[digits..];
        if let Some(rest) = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))
        {
            return Some((t[..digits].parse().ok(), rest.trim()));
        }
    }
    None
}

fn is_indented(line: &str) -> bool {
    (line.starts_with(' ') || line.starts_with('\t')) && !line.trim().is_empty()
}

/// Lista: los anidados son elementos propios; las líneas indentadas continúan el elemento anterior.
/// Se ordena según el primer elemento. Avanza `i` hasta la primera línea que no pertenece a la lista.
fn read_list(ls: &[String], i: &mut usize) -> (Option<u32>, Vec<String>) {
    let ordered = list_marker(&ls[*i]).and_then(|m| m.0);
    let mut items: Vec<String> = Vec::new();
    while *i < ls.len() {
        let line = ls[*i].as_str();
        if let Some((kind, content)) = list_marker(line) {
            // Un elemento de primer nivel de otro tipo (- / 1.) abre una lista nueva; los anidados no.
            let indent = line.len() - line.trim_start().len();
            if indent == 0 && kind.is_some() != ordered.is_some() {
                break;
            }
            items.push(content.to_string());
            *i += 1;
        } else if is_indented(line) && !items.is_empty() {
            if let Some(last) = items.last_mut() {
                last.push(' ');
                last.push_str(line.trim());
            }
            *i += 1;
        } else if line.trim().is_empty() {
            let next = (*i..ls.len()).find(|&j| !ls[j].trim().is_empty());
            match next {
                Some(j) if list_marker(&ls[j]).is_some() || is_indented(&ls[j]) => *i = j,
                _ => break,
            }
        } else {
            break;
        }
    }
    (ordered, items)
}

/// Tabla GFM: línea con `|` seguida de una fila separadora `|---|:--:|`.
fn is_table_start(ls: &[String], i: usize) -> bool {
    ls[i].contains('|') && ls.get(i + 1).is_some_and(|d| is_delim_row(d))
}

fn is_delim_row(s: &str) -> bool {
    let t = s.trim();
    t.contains('|')
        && t.contains('-')
        && t.chars().all(|c| matches!(c, '|' | ':' | '-' | ' ' | '\t'))
}

/// Celdas de una fila de tabla: sin pipes de borde, `\|` es un pipe literal.
fn split_row(line: &str) -> Vec<String> {
    let mut t = line.trim();
    if let Some(r) = t.strip_prefix('|') {
        t = r;
    }
    if t.ends_with('|') && !t.ends_with("\\|") {
        t = &t[..t.len() - 1];
    }
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cur.push('|');
                chars.next();
            }
            '|' => {
                cells.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

/// Empieza un bloque que puede interrumpir un párrafo.
fn starts_block(ls: &[String], i: usize) -> bool {
    let l = ls[i].as_str();
    let t = l.trim();
    fence_open(l).is_some()
        || atx(t).is_some()
        || is_thematic(t)
        || t.starts_with('>')
        || is_table_start(ls, i)
        || list_marker(l).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_log_removes_ansi_and_groups_only_consecutive_lines() {
        assert_eq!(
            compact_log("\x1b[31merror\x1b[0m\nerror\nother\nerror\n"),
            "[x2] error\nother\nerror\n"
        );
    }

    #[test]
    fn compact_log_removes_osc_sequences() {
        assert_eq!(compact_log("a\x1b]0;title\x07b\n"), "ab\n");
    }

    /// ESC ante un carácter multibyte: no se puede quitar solo su primer byte.
    #[test]
    fn compact_log_keeps_multibyte_after_escape() {
        assert_eq!(compact_log("a\x1bé\x1b(b\x1b"), "aéb");
    }

    fn md(s: &str) -> Doc {
        parse(s, true).unwrap()
    }

    fn blocks_of(d: &Doc) -> Vec<Block> {
        d.nodes.iter().map(|n| n.block.clone()).collect()
    }

    #[test]
    fn atx_and_setext_headings() {
        let d = md("# Uno #\n\n## Dos\n\nTítulo\n===\n\nSub\n---\n\n#sin-espacio\n");
        assert_eq!(
            blocks_of(&d),
            [
                Block::Heading {
                    level: 1,
                    text: "Uno".into()
                },
                Block::Heading {
                    level: 2,
                    text: "Dos".into()
                },
                Block::Heading {
                    level: 1,
                    text: "Título".into()
                },
                Block::Heading {
                    level: 2,
                    text: "Sub".into()
                },
                Block::Para("#sin-espacio".into()),
            ]
        );
    }

    #[test]
    fn fenced_code_is_verbatim() {
        let d = md(
            "```rust extra\n# no es título\n<!-- no es comentario -->\n  indent\n```\n\n~~~\nx\n~~~\n",
        );
        assert_eq!(d.hidden, 0);
        assert_eq!(
            blocks_of(&d),
            [
                Block::Code {
                    lang: Some("rust".into()),
                    text: "# no es título\n<!-- no es comentario -->\n  indent".into()
                },
                Block::Code {
                    lang: None,
                    text: "x".into()
                },
            ]
        );
    }

    #[test]
    fn lists_and_continuations() {
        let d = md("- uno\n  sigue aquí\n  - anidado\n* dos\n\n1. primero\n2) segundo\n");
        assert_eq!(
            blocks_of(&d),
            [
                Block::List {
                    ordered: None,
                    items: vec!["uno sigue aquí".into(), "anidado".into(), "dos".into()]
                },
                Block::List {
                    ordered: Some(1),
                    items: vec!["primero".into(), "segundo".into()]
                },
            ]
        );
    }

    #[test]
    fn gfm_table_drops_separator() {
        let d = md("| Nombre | Nota |\n|:---|---:|\n| Ana | 7 |\n| Luis \\| x |\n");
        assert_eq!(
            blocks_of(&d),
            [Block::Table {
                name: None,
                rows: vec![
                    vec!["Nombre".into(), "Nota".into()],
                    vec!["Ana".into(), "7".into()],
                    vec!["Luis | x".into()],
                ],
            }]
        );
    }

    #[test]
    fn blockquote_and_paragraphs() {
        let d = md("> cita\n> segunda\n\nuna\notra línea\n\n---\n");
        assert_eq!(
            blocks_of(&d),
            [
                Block::Para("cita segunda".into()),
                Block::Para("una otra línea".into())
            ]
        );
    }

    #[test]
    fn html_comments_are_dropped_and_counted() {
        let src = "antes <!-- ignora\nesto --> después\n<!-- solo -->\nfin <!-- x --> y\n";
        let d = md(src);
        assert_eq!(d.hidden, 3);
        assert_eq!(blocks_of(&d), [Block::Para("antes después fin  y".into())]);
    }

    #[test]
    fn plain_text_paragraphs() {
        let d = parse("primera\nlínea\n\n\nsegunda\n", false).unwrap();
        assert_eq!(d.format, "txt");
        assert_eq!(d.mime, "text/plain");
        assert_eq!(
            blocks_of(&d),
            [
                Block::Para("primera línea".into()),
                Block::Para("segunda".into())
            ]
        );
    }

    #[test]
    fn never_fails_on_odd_input() {
        assert!(parse("", true).unwrap().nodes.is_empty());
        assert!(parse("<!-- sin cerrar", true).is_ok());
        assert_eq!(parse("```", true).unwrap().nodes.len(), 1);
    }
}
