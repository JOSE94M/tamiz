//! Búsqueda BM25 determinista sobre fragmentos del AST documental.

use crate::doc::{Block, Node, depth};
use crate::error::{Code, Res, TzError};
use crate::render::{self, Fmt};
use crate::tokens;
use unicode_normalization::UnicodeNormalization;

const K1: f64 = 1.2;
const B: f64 = 0.75;

#[derive(Clone)]
struct Fragment {
    order: usize,
    source: usize,
    row: Option<usize>,
    node: Node,
    sections: Vec<Node>,
    terms: Vec<String>,
}

struct Term {
    text: String,
    postings: Vec<(usize, usize)>,
}

fn stop_word(s: &str) -> bool {
    matches!(
        s,
        "a" | "al"
            | "de"
            | "del"
            | "el"
            | "en"
            | "es"
            | "la"
            | "las"
            | "lo"
            | "los"
            | "o"
            | "para"
            | "por"
            | "que"
            | "se"
            | "su"
            | "un"
            | "una"
            | "y"
            | "and"
            | "are"
            | "as"
            | "at"
            | "be"
            | "by"
            | "for"
            | "from"
            | "in"
            | "is"
            | "it"
            | "of"
            | "on"
            | "or"
            | "the"
            | "to"
            | "was"
            | "with"
    )
}

/// Sin mayúsculas ni tildes.
fn folded(text: &str) -> impl Iterator<Item = char> {
    text.nfkd()
        .flat_map(char::to_lowercase)
        .filter(|&c| !unicode_normalization::char::is_combining_mark(c))
}

pub fn fold(text: &str) -> String {
    folded(text).collect()
}

fn tokenize(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in folded(text) {
        if c.is_alphanumeric() {
            word.push(c);
        } else if word.chars().count() >= 2 && !stop_word(&word) {
            out.push(std::mem::take(&mut word));
        } else {
            word.clear();
        }
    }
    if word.chars().count() >= 2 && !stop_word(&word) {
        out.push(word);
    }
    out
}

fn block_text(block: &Block) -> String {
    match block {
        Block::Heading { text, .. } | Block::Para(text) | Block::Code { text, .. } => text.clone(),
        Block::List { items, .. } => items.join(" "),
        Block::Table { name, rows } => name
            .iter()
            .map(String::as_str)
            .chain(rows.iter().flatten().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn fragments(nodes: &[Node]) -> Vec<Fragment> {
    let mut sections: Vec<Node> = Vec::new();
    let mut out = Vec::new();
    for (source, node) in nodes.iter().enumerate() {
        if matches!(node.block, Block::Heading { .. }) {
            let d = depth(&node.sid);
            while sections.last().is_some_and(|h| depth(&h.sid) >= d) {
                sections.pop();
            }
            sections.push(node.clone());
            continue;
        }
        let mut add = |row: Option<usize>, snippet: Node| {
            let mut searchable = sections
                .iter()
                .map(|n| block_text(&n.block))
                .collect::<Vec<_>>();
            searchable.push(block_text(&snippet.block));
            out.push(Fragment {
                order: out.len(),
                source,
                row,
                node: snippet,
                sections: sections.clone(),
                terms: tokenize(&searchable.join(" ")),
            });
        };
        match &node.block {
            Block::List { ordered, items } => {
                for (i, item) in items.iter().enumerate() {
                    add(
                        None,
                        Node {
                            block: Block::List {
                                ordered: ordered.map(|n| n.saturating_add(i as u32)),
                                items: vec![item.clone()],
                            },
                            ..node.clone()
                        },
                    );
                }
            }
            Block::Table { name, rows } if !rows.is_empty() => {
                if rows.len() == 1 {
                    add(
                        Some(0),
                        Node {
                            block: Block::Table {
                                name: name.clone(),
                                rows: rows.clone(),
                            },
                            ..node.clone()
                        },
                    );
                } else {
                    for row in 1..rows.len() {
                        add(
                            Some(row),
                            Node {
                                block: Block::Table {
                                    name: name.clone(),
                                    rows: vec![rows[0].clone(), rows[row].clone()],
                                },
                                ..node.clone()
                            },
                        );
                    }
                }
            }
            _ => add(None, node.clone()),
        }
    }
    out
}

fn index(fragments: &[Fragment]) -> Vec<Term> {
    let mut pairs = Vec::new();
    for (i, fragment) in fragments.iter().enumerate() {
        let mut terms = fragment.terms.clone();
        terms.sort();
        let mut j = 0;
        while j < terms.len() {
            let mut end = j + 1;
            while end < terms.len() && terms[end] == terms[j] {
                end += 1;
            }
            pairs.push((terms[j].clone(), i, end - j));
            j = end;
        }
    }
    pairs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut terms: Vec<Term> = Vec::new();
    for (text, doc, freq) in pairs {
        if terms.last().is_none_or(|t| t.text != text) {
            terms.push(Term {
                text,
                postings: Vec::new(),
            });
        }
        terms.last_mut().unwrap().postings.push((doc, freq));
    }
    terms
}

fn compose(fragments: &[Fragment], selected: &[usize]) -> Vec<Node> {
    let mut selected = selected.to_vec();
    selected.sort_by_key(|&i| fragments[i].order);
    let mut out = Vec::new();
    let mut section_ids: Vec<String> = Vec::new();
    let mut previous_order = None;
    let mut i = 0;
    while i < selected.len() {
        let first = &fragments[selected[i]];
        let is_table = first.row.is_some();
        let mut end = i + 1;
        if is_table {
            while end < selected.len()
                && fragments[selected[end]].source == first.source
                && fragments[selected[end]].row.is_some()
            {
                end += 1;
            }
        }
        if previous_order.is_some_and(|p| first.order > p + 1) {
            out.push(Node::new(Block::Para("…".into())));
        }
        let common = section_ids
            .iter()
            .zip(first.sections.iter())
            .take_while(|(a, b)| **a == b.sid)
            .count();
        out.extend(first.sections[common..].iter().cloned());
        section_ids = first.sections.iter().map(|n| n.sid.clone()).collect();

        if is_table {
            let Block::Table { name, rows } = &first.node.block else {
                unreachable!()
            };
            let mut merged = vec![rows[0].clone()];
            let mut previous_row = None;
            for &selected_index in &selected[i..end] {
                let fragment = &fragments[selected_index];
                let row = fragment.row.unwrap();
                if previous_row.is_some_and(|p| row > p + 1) {
                    let mut ellipsis = vec![String::new(); merged[0].len()];
                    if let Some(first) = ellipsis.first_mut() {
                        *first = "…".into();
                    }
                    merged.push(ellipsis);
                }
                if let Block::Table { rows, .. } = &fragment.node.block
                    && rows.len() > 1
                {
                    merged.push(rows[1].clone());
                }
                previous_row = Some(row);
            }
            out.push(Node {
                block: Block::Table {
                    name: name.clone(),
                    rows: merged,
                },
                ..first.node.clone()
            });
        } else {
            out.push(first.node.clone());
        }
        previous_order = Some(fragments[selected[end - 1]].order);
        i = end;
    }
    out
}

/// BM25. `None` means no query term occurs in the filtered document.
pub fn apply(
    nodes: &[Node],
    query: &str,
    budget: usize,
    fmt: Fmt,
    wrapped: bool,
) -> Res<Option<Vec<Node>>> {
    let mut query_terms = tokenize(query);
    let mut unique = Vec::new();
    for term in query_terms.drain(..) {
        if !unique.contains(&term) {
            unique.push(term);
        }
    }
    if unique.is_empty() {
        return Err(TzError::new(
            Code::Args,
            "--query is empty after tokenization",
            "provide at least one non-stopword term of two or more characters",
        ));
    }

    let fragments = fragments(nodes);
    if fragments.is_empty() {
        return Ok(None);
    }
    let avg_len =
        fragments.iter().map(|f| f.terms.len()).sum::<usize>() as f64 / fragments.len() as f64;
    let terms = index(&fragments);
    let mut scores = vec![0.0f64; fragments.len()];
    for query_term in &unique {
        let Ok(term_index) = terms.binary_search_by(|term| term.text.as_str().cmp(query_term))
        else {
            continue;
        };
        let term = &terms[term_index];
        let df = term.postings.len() as f64;
        let n = fragments.len() as f64;
        let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
        for &(doc, tf) in &term.postings {
            let tf = tf as f64;
            let len = fragments[doc].terms.len() as f64;
            scores[doc] += idf * tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * len / avg_len));
        }
    }
    let mut ranked: Vec<usize> = (0..fragments.len()).filter(|&i| scores[i] > 0.0).collect();
    ranked.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then_with(|| a.cmp(&b)));
    if ranked.is_empty() {
        return Ok(None);
    }

    let mut chosen = Vec::new();
    let mut used = 0usize;
    for candidate in ranked.iter().copied() {
        let context_cost: usize = fragments[candidate]
            .sections
            .iter()
            .map(|n| tokens::count(&render::md_block(n)))
            .sum();
        let fragment_cost = tokens::count(&render::md_block(&fragments[candidate].node));
        let gap_cost = if chosen.is_empty() { 0 } else { 2 };
        let cost = context_cost
            .saturating_add(fragment_cost)
            .saturating_add(gap_cost);
        if used.saturating_add(cost) <= budget {
            used += cost;
            chosen.push(candidate);
        }
    }
    if chosen.is_empty() {
        chosen.push(ranked[0]);
    }

    loop {
        let output = compose(&fragments, &chosen);
        let text = render::render(&output, fmt)?;
        if render::out_tokens(&text, wrapped && fmt != Fmt::Xml) <= budget || chosen.len() == 1 {
            return Ok(Some(output));
        }
        let weakest = chosen
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| scores[**a].total_cmp(&scores[**b]).then_with(|| b.cmp(a)))
            .map(|(i, _)| i)
            .unwrap();
        chosen.remove(weakest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_fold_accents_and_remove_stop_words() {
        assert_eq!(
            tokenize("El análisis de ÁRBOLES y agents"),
            ["analisis", "arboles", "agents"]
        );
    }
}
