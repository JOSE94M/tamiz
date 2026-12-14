//! Se comparan tipos de señal, nunca fragmentos ni el rótulo impreso por el lector.
use crate::doc::{Doc, Node, Origin};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Signals = BTreeSet<&'static str>;

#[derive(Default)]
struct Page {
    text: Signals,
    image: Signals,
    has_text: bool,
}

pub(super) struct Layers(BTreeMap<u32, Page>);

pub(super) fn pair(a: &Node, b: &Node) -> Origin {
    if a.origin == b.origin {
        a.origin
    } else {
        Origin::Mixed
    }
}

impl Layers {
    pub(super) fn new(doc: &Doc) -> Self {
        Self(
            doc.nodes
                .iter()
                .filter(|n| n.origin == Origin::Image)
                .map(|n| (n.page, Page::default()))
                .collect(),
        )
    }

    pub(super) fn observe(&mut self, node: &Node, reasons: &[&'static str]) {
        let Some(p) = self.0.get_mut(&node.page) else {
            return;
        };
        match node.origin {
            Origin::Image => p.image.extend(reasons),
            Origin::Text if node.page == node.page_end => {
                p.has_text = true;
                p.text.extend(reasons);
            }
            _ => {}
        }
    }

    pub(super) fn report(self, r: &mut Value) {
        let mut pages = Vec::new();
        let mut omitted = 0;
        r["coverage"]["image_pages_read"] = json!(self.0.len());
        for (page, p) in self.0 {
            if p.text.is_empty() && p.image.is_empty() {
                continue;
            }
            if pages.len() == super::MAX_FINDINGS {
                omitted += 1;
                continue;
            }
            pages.push(json!({"page":page,"has_text":p.has_text,
                "image_only":p.image.difference(&p.text).collect::<Vec<_>>(),
                "text_only":p.text.difference(&p.image).collect::<Vec<_>>(),
                "shared":p.image.intersection(&p.text).collect::<Vec<_>>() }));
        }
        r["layers"] = Value::Array(pages);
        r["layers_omitted"] = json!(omitted);
    }
}

#[test]
fn markers_do_not_create_image_provenance() {
    use crate::doc::Block;
    let mut doc = Doc::default();
    doc.nodes
        .push(Node::on_page(Block::Para("[imagen p.1, OCR]".into()), 1));
    doc.nodes.push(Node::image("ejemplo".into(), 1));
    doc.nodes
        .push(Node::on_page(Block::Para("texto".into()), 2));
    let mut l = Layers::new(&doc);
    l.observe(&doc.nodes[0], &["a", "b"]);
    l.observe(&doc.nodes[1], &["b", "c"]);
    l.observe(&doc.nodes[2], &["c"]);
    let mut r = json!({});
    l.report(&mut r);
    assert_eq!(
        r["layers"],
        json!([{"page":1,"has_text":true,"text_only":["a"],"image_only":["c"],"shared":["b"]}])
    );
    assert_eq!(pair(&doc.nodes[0], &doc.nodes[1]), Origin::Mixed);
}
