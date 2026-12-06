use foldhash::HashMap;
use miette::Diagnostic;
pub use miette::Report;
use ordered_float::NotNan;
use snafu::Snafu;

pub mod compiler;
mod context;
mod lex;
mod parser;

pub use compiler::compile;
pub use parser::{Error, parse};
