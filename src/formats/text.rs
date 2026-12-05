use crate::doc::Doc;
use crate::error::Res;

pub fn parse(_text: &str, _markdown: bool) -> Res<Doc> {
    Err(super::unsupported("text (not implemented yet)"))
}
