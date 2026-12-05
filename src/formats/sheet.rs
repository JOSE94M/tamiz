use super::SheetKind;
use crate::doc::Doc;
use crate::error::Res;
use crate::safety::Limits;

pub fn parse(_bytes: &[u8], _kind: SheetKind, _lim: &Limits) -> Res<Doc> {
    Err(super::unsupported("spreadsheet (not implemented yet)"))
}
