//! Informe local sin fragmentos, nombres de hojas ni rutas.
use crate::{Code, InputFormat, Limits, TzError, detector, doc::Block, emit_err, load, out, risk};
use serde_json::{Value, json};
mod fields;
mod html;
mod layers;

const MAX_FINDINGS: usize = 256;

struct Unit<'a> {
    text: &'a str,
    block: usize,
    cell: Option<(usize, usize)>,
    prose: bool,
}

#[derive(Clone, Copy, clap::ValueEnum, PartialEq)]
enum Policy {
    Review,
    Block,
    Strict,
}

#[derive(Clone, Copy, clap::ValueEnum, PartialEq)]
enum Report {
    Json,
    Html,
}

#[derive(clap::Args)]
pub struct Options {
    /// Alias for --policy block.
    #[arg(long, conflicts_with = "policy")]
    block: bool,
    /// Review, block medium/high risk, or block all review cases including partial coverage.
    #[arg(long, value_enum)]
    policy: Option<Policy>,
    /// Emit a local static HTML report or machine-readable JSON.
    #[arg(long, value_enum, default_value = "json")]
    report: Report,
    /// Admit more candidates for the optional context model (still at most 32 per file).
    #[arg(long)]
    deep: bool,
    /// Locate Spanish amounts, decimals, dates and references without disclosing their values.
    #[arg(long)]
    fields: bool,
}

pub fn run(c: &crate::Common, lim: &Limits, opts: &Options, ocr: bool) -> i32 {
    let count = c.paths.len();
    let batch = count > 1;
    if count > 32 || (batch && (c.mcp_child || c.paths.iter().any(|s| s == "-"))) {
        return emit_err(
            &TzError::new(
                Code::Args,
                "invalid inspection batch",
                "pass 1 to 32 literal paths or stdin alone",
            ),
            None,
        );
    }
    let policy = if opts.block {
        Policy::Block
    } else {
        opts.policy.unwrap_or(Policy::Review)
    };
    let total_ms = c.timeout_ms.saturating_mul(count as u64);
    crate::safety::watchdog(if batch {
        total_ms.min(
            c.batch_timeout_ms
                .unwrap_or(crate::BATCH_MS.max(c.timeout_ms)),
        )
    } else {
        total_ms
    });
    let mut reports = Vec::with_capacity(count);
    let mut first_error = None;
    let (mut blocked, mut review, mut errors) = (0, 0, 0);
    let timer = if batch {
        match crate::safety::file_timer(c.timeout_ms) {
            Ok(tx) => Some(tx),
            Err(e) => return emit_err(&e, None),
        }
    } else {
        None
    };
    for (i, path) in c.paths.iter().enumerate() {
        if let Some(tx) = &timer
            && tx.send(std::time::Instant::now()).is_err()
        {
            return emit_err(&TzError::limit("inspection timer unavailable"), None);
        }
        let result = one(path, lim, policy, ocr, opts);
        let mut report = match result {
            Ok(value) => value,
            Err(e) => {
                let error = TzError::new(
                    e.code,
                    "document inspection failed",
                    "check format, input and resource limits",
                );
                if !batch {
                    return emit_err(&error, None);
                }
                first_error.get_or_insert(error);
                errors += 1;
                json!({"decision":"error","error":e.code.name()})
            }
        };
        if report["decision"] == "block" {
            blocked += 1;
        }
        if report["decision"] == "review" {
            review += 1;
        }
        if batch {
            report["index"] = json!(i + 1);
        }
        reports.push(report);
    }
    drop(timer);
    let policy = match policy {
        Policy::Review => "review",
        Policy::Block => "block",
        Policy::Strict => "strict",
    };
    let summary = json!({"total":count,"blocked":blocked,"review":review,"errors":errors,"policy":policy,"version":1});
    match opts.report {
        Report::Html => out(&html::render(&reports, &summary)),
        Report::Json => {
            let value = if batch {
                json!({"summary":summary,"reports":reports})
            } else {
                reports.pop().unwrap()
            };
            out(&format!("{value}\n"));
        }
    }
    if blocked > 0 {
        emit_err(
            &TzError::new(
                Code::Injection,
                "inspection blocked by policy",
                "review findings locally",
            ),
            None,
        )
    } else if let Some(error) = first_error {
        emit_err(&error, None)
    } else {
        0
    }
}

fn one(path: &str, lim: &Limits, policy: Policy, ocr: bool, opts: &Options) -> crate::Res<Value> {
    let (doc, _) = load(path, lim, InputFormat::Auto)?;
    let deep = opts.deep;
    let units = units(&doc);
    let gate = if deep {
        detector::DEEP_GATE
    } else {
        detector::GATE
    };
    let mut scan = detector::scan_blocks(units.iter().map(|u| u.text), gate);
    let pairs = if deep {
        let marked: Vec<_> = if scan.contextual > 0 {
            scan.flagged.iter().map(|&i| units[i].block - 1).collect()
        } else {
            Vec::new()
        };
        detector::scan_pairs(&doc, &mut scan, &marked)
    } else {
        detector::Pairs::default()
    };
    let risk = risk::assess_with(&doc, |_| scan.hit.take());
    let mut layers = layers::Layers::new(&doc);
    let mut findings = Vec::new();
    let mut omitted = 0;
    for (i, u) in units.iter().enumerate() {
        let mut reasons = risk::local_reasons(u.text, u.prose);
        if scan.flagged.binary_search(&i).is_ok() {
            reasons.push("ai_command_model");
        }
        let node = &doc.nodes[u.block - 1];
        layers.observe(node, &reasons);
        if reasons.is_empty() {
            continue;
        }
        if findings.len() == MAX_FINDINGS {
            omitted += 1;
            continue;
        }
        findings.push(
            json!({"source":node.origin,"block":u.block,"page":node.page,"page_end":node.page_end,
          "cell":u.cell,"reasons":reasons}),
        );
    }
    for &start in &pairs.flagged {
        if findings.len() == MAX_FINDINGS {
            omitted += 1;
            continue;
        }
        let page = doc.nodes[start].page;
        let source = layers::pair(&doc.nodes[start], &doc.nodes[start + 1]);
        findings.push(
            json!({"source":source,"block":start+1,"block_end":start+2,"page":page,"page_end":page,
           "cell":null,"reasons":["ai_command_model"]}),
        );
    }
    let partial = pairs.omitted > 0
        || pairs.candidates > pairs.contextual
        || units.is_empty()
        || doc.images > 0
        || doc.needs_ocr
        || !doc.attachments.is_empty()
        || doc.hidden > 0
        || scan.contextual < scan.candidates
        || scan.truncated > 0;
    let review = partial || !risk.is_none() || !findings.is_empty();
    let blocked = match policy {
        Policy::Review => false,
        Policy::Block => risk.at_least_medium(),
        Policy::Strict => review,
    };
    let decision = if blocked {
        "block"
    } else if review {
        "review"
    } else {
        "no_signal"
    };
    let mut report = json!({"decision":decision,"risk":risk.level,"reasons":risk.reasons,
        "findings":findings,"findings_omitted":omitted,
        "models":scan.models,"coverage":{"gate":gate,"blocks":doc.nodes.len(),"units":units.len(),"partial":partial,
        "pair_gate":detector::GATE,"pairs":pairs.windows,"pairs_omitted":pairs.omitted,"pair_candidates":pairs.candidates,"pair_contextual":pairs.contextual,
        "windows":scan.windows+pairs.windows,"candidates":scan.candidates+pairs.candidates,"contextual":scan.contextual+pairs.contextual,"truncated":scan.truncated,
        "hidden":doc.hidden,"hidden_unicode":doc.hidden_unicode,"unread_images":doc.images,"needs_ocr":doc.needs_ocr,
        "attachments":doc.attachments.len(),"ocr_enabled":ocr,"ocr_auto":lim.ocr_auto,"ocr_photo":lim.ocr_photo,"ocr_attempts":lim.ocr_max-lim.ocr_left.get()}});
    if ocr {
        if let Some(profile) = lim.ocr_document {
            report["coverage"]["ocr_document"] = json!(profile);
        }
        layers.report(&mut report);
    }
    if opts.fields {
        fields::locate(&units, &mut report);
    }
    Ok(report)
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
