use logos::Logos;
use ordered_float::NotNan;

use crate::context::{Output, Param};

#[derive(Logos, Debug, Clone, Copy, PartialEq, strum::IntoStaticStr)]
#[logos(skip(r"[ \t]", priority = 0))]
#[logos(skip(r"//", |lex| {
    let remainder = lex.remainder();
    lex.bump(remainder.find('\n').unwrap_or(remainder.len()));
}, priority = 0))]
pub enum Token<'a> {
    #[token("=")]
    Equal,
    #[regex(r"-?[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?")]
    LitNum(&'a str),
    #[regex(",")]
    Comma,
    #[regex(r"[ \t\r\n]*\.[ \t\r\n]*", priority = 3)]
    Dot,
    #[regex(r"\([ \t\r\n]*")]
    ParenStart,
    #[token(")")]
    ParenEnd,
    #[regex(r"in_[xyt]", callback = |lex| match lex.slice() {
        "in_x" => Param::X,
        "in_y" => Param::Y,
        "in_t" => Param::T,
        _ => unreachable!(),
    })]
    Input(Param),
    #[regex(r"out_[xy]", callback = |lex| match lex.slice() {
        "out_x" => Output::X,
        "out_y" => Output::Y,
        _ => unreachable!(),
    })]
    Output(Output),
    #[regex(r"\p{XID_Start}\p{XID_Continue}*", |lex| lex.slice(), priority = 5)]
    Ident(&'a str),
    #[regex(r";|(\r?\n[ \t\r\n]*)", priority = 5)]
    Separator,
}

impl<'a> Token<'a> {
    pub fn ident(self) -> Option<&'a str> {
        if let Self::Ident(ident) = self { Some(ident) } else { None }
    }

    pub fn lit_num(self) -> Option<&'a str> {
        if let Self::LitNum(ident) = self { Some(ident) } else { None }
    }
}
