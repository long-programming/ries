//! Finite decimal inputs. The offline refresh step supplies both provenance
//! and the number of decimal places supported by each source.
#![forbid(unsafe_code)]
use crate::{input::scan, Settings};
use std::ffi::CStr;

#[non_exhaustive]
pub struct Constant {
    pub code: u8,
    pub name: &'static CStr,
    pub decimal: &'static CStr,
    pub places: u32,
    pub source: &'static str,
}

const fn entry(
    code: u8,
    name: &'static CStr,
    decimal: &'static CStr,
    places: u32,
    source: &'static str,
) -> Constant {
    Constant {
        code,
        name,
        decimal,
        places,
        source,
    }
}

pub const CATALOG: &[Constant] = include!("../constants.in");

impl Constant {
    pub fn text(&self) -> &'static str {
        self.decimal.to_str().expect("decimal ASCII")
    }
}

impl Settings {
    pub fn enable_constant(&mut self, entry: &'static Constant) {
        if !self
            .machine
            .extras
            .iter()
            .any(|&(c, _)| c.code == entry.code)
        {
            let value = scan(&self.machine, entry.decimal).expect("valid catalog decimal");
            self.machine.extras.push((entry, value));
        }
    }
}
