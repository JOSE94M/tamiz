use crate::doc::Doc;
use crate::error::Res;
use crate::safety::Limits;

pub fn parse(_bytes: &[u8], _lim: &Limits) -> Res<Doc> {
    Err(super::unsupported("pdf (not implemented yet)"))
}
