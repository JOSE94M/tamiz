use crate::doc::Doc;
use crate::error::Res;

pub fn csv(_text: &str, _delim: u8) -> Res<Doc> {
    Err(super::unsupported("csv (not implemented yet)"))
}

pub fn json(_text: &str) -> Res<Doc> {
    Err(super::unsupported("json (not implemented yet)"))
}
