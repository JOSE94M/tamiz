use crate::doc::Doc;
use crate::error::Res;
use crate::safety::{Limits, Zip};

pub fn parse(_z: &mut Zip, _lim: &Limits) -> Res<Doc> {
    Err(super::unsupported("epub (not implemented yet)"))
}
