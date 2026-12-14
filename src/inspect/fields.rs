//! Posiciones en las mismas unidades que se inspeccionan. Nunca serializar el texto.
use super::Unit;
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;

static FIELD: LazyLock<Regex> = LazyLock::new(|| {
    let label = r"(?i)\b(?:referencia|expediente|factura|ref)\b\.?\s{0,8}[:#]?\s{0,8}";
    let date = r"\b[0-9]{1,2}[/.-][0-9]{1,2}[/.-][0-9]{4}\b";
    let number = r"[-+]?\b(?:[0-9]{1,3}(?:\.[0-9]{3}){1,5}|[0-9]{1,18}),[0-9]{1,6}\b";
    let reference = r"[\p{L}0-9][\p{L}0-9/_-]{1,39}\b";
    Regex::new(&format!(
        r"(?:{label})?(?:(?P<date>{date})|(?P<number>{number}))|{label}(?P<reference>{reference})"
    ))
    .unwrap()
});

fn date(s: &str) -> bool {
    let Some(sep) = s.find(['/', '.', '-']) else {
        return false;
    };
    let mut parts = s
        .split(s.as_bytes()[sep] as char)
        .filter_map(|p| p.parse::<u32>().ok());
    let (Some(d), Some(m), Some(y)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let max = match m {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    y > 0 && d > 0 && d <= max
}

pub(super) fn locate(units: &[Unit], report: &mut Value) {
    let mut fields = Vec::new();
    let mut omitted = 0;
    for (i, u) in units.iter().enumerate() {
        for c in FIELD.captures_iter(u.text) {
            let (kind, m) = if let Some(m) = c.name("reference") {
                if !m.as_str().bytes().any(|b| b.is_ascii_digit()) {
                    continue;
                }
                ("reference", m)
            } else if let Some(m) = c.name("date") {
                if !date(m.as_str()) {
                    continue;
                }
                ("date", m)
            } else {
                let m = c.name("number").unwrap();
                let before = &u.text[..m.start()];
                let after = &u.text[m.end()..];
                if before.ends_with(['.', ','])
                    || (after.starts_with(['.', ','])
                        && after.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
                {
                    continue;
                }
                let cents = m.as_str().rsplit_once(',').unwrap().1.len() == 2;
                (if cents { "amount" } else { "decimal" }, m)
            };
            if fields.len() == 256 {
                omitted += 1;
                continue;
            }
            fields.push(json!({"unit":i+1,"block":u.block,"cell":u.cell,"kind":kind,"start":m.start(),"end":m.end()}));
        }
    }
    report["fields"] = Value::Array(fields);
    report["fields_omitted"] = json!(omitted);
}
