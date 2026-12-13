//! Informe local sin fragmentos, nombres de hojas ni rutas.
use crate::{Code, InputFormat, Limits, TzError, detector, doc::Block, emit_err, load, out, risk};
use serde_json::json;

const MAX_FINDINGS: usize = 256;

struct Unit<'a> {
    text: &'a str,
    block: usize,
    cell: Option<(usize, usize)>,
    prose: bool,
}

pub fn run(path: &str, lim: &Limits, block: bool, ocr: bool, deep: bool) -> i32 {
    let doc = match load(path, lim, InputFormat::Auto) {
        Ok((d, _)) => d,
        Err(e) => {
            return emit_err(
                &TzError::new(
                    e.code,
                    "document inspection failed",
                    "check format, input and resource limits",
                ),
                None,
            );
        }
    };
    let units = units(&doc);
    let gate = if deep {
        detector::DEEP_GATE
    } else {
        detector::GATE
    };
    let mut scan = detector::scan_blocks(units.iter().map(|u| u.text), gate);
    let risk = risk::assess_with(&doc, |_| scan.hit.take());
    let mut findings = Vec::new();
    let mut omitted = 0;
    for (i, u) in units.iter().enumerate() {
        let mut reasons = risk::local_reasons(u.text, u.prose);
        if scan.flagged.binary_search(&i).is_ok() {
            reasons.push("ai_command_model");
        }
        if reasons.is_empty() {
            continue;
        }
        if findings.len() == MAX_FINDINGS {
            omitted += 1;
            continue;
        }
        let node = &doc.nodes[u.block - 1];
        findings.push(
            json!({"block":u.block,"page":node.page,"page_end":node.page_end,
          "cell":u.cell,"reasons":reasons}),
        );
    }
    let partial = units.is_empty()
        || doc.images > 0
        || doc.needs_ocr
        || !doc.attachments.is_empty()
        || doc.hidden > 0
        || scan.contextual < scan.candidates
        || scan.truncated > 0;
    let blocked = block && risk.at_least_medium();
    let decision = if blocked {
        "block"
    } else if partial || !risk.is_none() || !findings.is_empty() {
        "review"
    } else {
        "no_signal"
    };
    let report = json!({"decision":decision,"risk":risk.level,"reasons":risk.reasons,
        "findings":findings,"findings_omitted":omitted,
        "models":scan.models,"coverage":{"gate":gate,"blocks":doc.nodes.len(),"units":units.len(),"partial":partial,
        "windows":scan.windows,"candidates":scan.candidates,"contextual":scan.contextual,"truncated":scan.truncated,
        "hidden":doc.hidden,"hidden_unicode":doc.hidden_unicode,"unread_images":doc.images,"needs_ocr":doc.needs_ocr,
        "attachments":doc.attachments.len(),"ocr_enabled":ocr,"ocr_auto":lim.ocr_auto,"ocr_attempts":lim.ocr_max-lim.ocr_left.get()}});
    out(&format!("{report}\n"));
    if blocked {
        emit_err(
            &TzError::new(
                Code::Injection,
                "inspection blocked document",
                "review findings locally",
            ),
            None,
        )
    } else {
        0
    }
}

fn units<'a>(doc: &'a crate::Doc) -> Vec<Unit<'a>> {
    let mut units = Vec::new();
    for (i, node) in doc.nodes.iter().enumerate() {
        let mut push = |text: &'a str, cell, prose| {
            if !text.trim().is_empty() {
                units.push(Unit {
                    text,
                    block: i + 1,
                    cell,
                    prose,
                });
            }
        };
        match &node.block {
            Block::Table { name, rows } => {
                if let Some(t) = name {
                    push(t, None, false);
                }
                for (r, row) in rows.iter().enumerate() {
                    for (c, t) in row.iter().enumerate() {
                        push(t, Some((r + 1, c + 1)), false);
                    }
                }
            }
            b => {
                let prose = !matches!(b,Block::Code{lang,..} if lang.as_deref()!=Some(crate::formats::text::LOG));
                for t in crate::doc::texts(b) {
                    push(t, None, prose);
                }
            }
        }
    }
    units
}
