//! G-code reading for xsender.
//!
//! [`parse_line`] turns text into words; [`analyze`] runs a whole program through a
//! modal interpreter and returns its extent, time estimate, tools and toolpath.

pub mod interp;
pub mod parse;

pub use interp::*;
pub use parse::{clean_line, parse_line, Block, Word};
