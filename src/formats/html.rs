use crate::doc::{Doc, Node};
use crate::error::Res;

pub fn parse(_text: &str) -> Res<Doc> {
    Err(super::unsupported("html (not implemented yet)"))
}

pub fn to_nodes(_html: &str) -> Vec<Node> {
    Vec::new()
}
