use std::collections::{VecDeque, hash_map};

use logos::{Lexer, Logos, SpannedIter};
use miette::{Diagnostic, NamedSource, SourceOffset, SourceSpan};
use snafu::Snafu;
use traffloat_util::noise;

use crate::context::{Context, FnCall, FnOption, Index, Output, Value, ValueRef};
use crate::lex::{self, Token};

pub fn parse(input: String, file_name: impl AsRef<str>) -> Result<Context, miette::Report> {
    let mut ctx = Context::default();
    match try_parse(&input, &mut ctx) {
        Ok(()) => Ok(ctx),
        Err(err) => {
            Err(miette::Report::new(err).with_source_code(NamedSource::new(file_name, input)))
        }
    }
}

fn try_parse(input: &str, ctx: &mut Context) -> Result<(), Error> {
    let lexer = Token::lexer(input).spanned();
    let mut lexer = TokenStream::new(lexer);
    loop {
        if !parse_stmt(ctx, &mut lexer)? {
            break Ok(());
        }
    }
}

fn parse_stmt(ctx: &mut Context, lexer: &mut TokenStream<'_>) -> Result<bool, Error> {
    let Some((lead, span)) = lexer.peek() else { return Ok(false) };
    let Ok(lead) = lead else { return Err(Error::Lex { span: source_span(span) }) };
    match lead {
        Token::Separator => {
            lexer.next().unwrap().0.unwrap();
        }
        Token::Output(_) | Token::Ident(_) => {
            parse_assignment(ctx, lexer)?;
        }
        token => {
            return Err(Error::ExpectToken {
                expect: "statement",
                got:    token.into(),
                span:   source_span(span),
            });
        }
    }
    Ok(true)
}

enum Place<'src> {
    Output(Output),
    Variable(&'src str),
}

fn parse_place<'src>(
    lexer: &mut TokenStream<'src>,
) -> Result<(Place<'src>, logos::Span, bool), Error> {
    let (token, span) = expect_non_eof(lexer, "variable or output")?;
    let (place, span) = match token {
        Token::Output(output) => (Place::Output(output), span),
        Token::Ident(ident) => (Place::Variable(ident), span),
        token => {
            return Err(Error::ExpectToken {
                expect: "variable or output",
                got:    token.into(),
                span:   source_span(span),
            });
        }
    };
    let cont = if matches_token_item(lexer.peek(), |t| t == Token::Comma) {
        lexer.next().unwrap().0.unwrap();
        true
    } else {
        false
    };
    Ok((place, span, cont))
}

fn parse_assignment(ctx: &mut Context, lexer: &mut TokenStream<'_>) -> Result<(), Error> {
    let mut places = Vec::new();
    while matches_token_item(lexer.peek(), |t| matches!(t, Token::Output(_) | Token::Ident(_))) {
        let (place, span, cont) = parse_place(lexer)?;
        places.push((place, span));
        if !cont {
            break;
        }
    }

    expect_token(lexer, |t| t == Token::Equal, "`=`")?;

    let values = parse_value(
        ctx,
        lexer,
        Some((places.len(), merge_spans(places.iter().map(|p| p.1.clone())))),
    )?;
    for ((place, span), value) in places.into_iter().zip(values) {
        match place {
            Place::Output(output) => {
                if let Some((_, prev_span)) = &ctx.output[output] {
                    return Err(Error::DuplicateOutput {
                        output,
                        prev_span: source_span(prev_span.clone()),
                        next_span: source_span(span),
                    });
                }
                ctx.output[output] = Some((value, span));
            }
            Place::Variable(var) => match ctx.variables.entry(var.to_string()) {
                hash_map::Entry::Vacant(entry) => {
                    entry.insert((value, span));
                }
                hash_map::Entry::Occupied(entry) => {
                    let (_, prev_span) = entry.get();
                    return Err(Error::DuplicateVariable {
                        ident:     entry.key().clone(),
                        prev_span: source_span(prev_span.clone()),
                        next_span: source_span(span),
                    });
                }
            },
        }
    }

    Ok(())
}

fn parse_value(
    ctx: &mut Context,
    lexer: &mut TokenStream<'_>,
    expect_out: Option<(usize, Option<logos::Span>)>,
) -> Result<Vec<ValueRef>, Error> {
    let (token, mut expr_span) = expect_non_eof(lexer, "value")?;
    let mut values = match token {
        Token::LitNum(num) => vec![ctx.insert_value(Value::LitNum(num.to_string()))],
        Token::Input(param) => vec![ctx.insert_value(Value::Param(param))],
        Token::Ident(ident) => {
            if matches_token_item(lexer.peek(), |t| t == Token::ParenStart) {
                parse_fn_call(ctx, lexer, ident.to_string(), expr_span.clone(), None)?
            } else {
                match ctx.variables.get(ident) {
                    Some(&(value, _)) => vec![value],
                    None => {
                        return Err(Error::UndefinedVariable {
                            ident: ident.to_string(),
                            span:  source_span(expr_span),
                        });
                    }
                }
            }
        }
        _ => {
            return Err(Error::ExpectToken {
                expect: "value",
                got:    token.into(),
                span:   source_span(expr_span),
            });
        }
    };
    expr_span.end = lexer.peek().map_or_else(|| lexer.lexer.source().len(), |(_, span)| span.start);

    while matches_token_item(lexer.peek(), |t| t == Token::Dot) {
        let (_, span) = expect_token(lexer, |t| t == Token::Dot, "`.`")?;
        let [value] = values[..] else {
            return Err(Error::MultiValueReceiver { span: source_span(span) });
        };

        let (fn_name, span) = expect_map_token(lexer, Token::ident, "function identifier")?;
        values = parse_fn_call(ctx, lexer, fn_name.to_string(), span.clone(), Some(value))?;
        expr_span = span;
    }

    if let Some((expect, reason_span)) = expect_out
        && values.len() != expect
    {
        return Err(match reason_span {
            Some(reason_span) => Error::UnbalancedArity {
                reason_span: source_span(reason_span),
                expect,
                expr_span: source_span(expr_span),
                actual: values.len(),
            },
            None => Error::DisallowedArity {
                expect,
                expr_span: source_span(expr_span),
                actual: values.len(),
            },
        });
    }

    Ok(values)
}

fn parse_literal<'src>(lexer: &mut TokenStream<'src>) -> Result<&'src str, Error> {
    // Currently only number literal is supported, but we can add more options here in the future.
    expect_map_token(lexer, Token::lit_num, "number literal").map(|(v, _)| v)
}

fn parse_fn_call(
    ctx: &mut Context,
    lexer: &mut TokenStream<'_>,
    fn_name: String,
    fn_name_span: logos::Span,
    receiver: Option<ValueRef>,
) -> Result<Vec<ValueRef>, Error> {
    expect_token(lexer, |t| t == Token::ParenStart, "`(`")?;

    let Some(fn_info) = noise::Function::info_by_name(&fn_name) else {
        return Err(Error::UndefinedFunction { ident: fn_name, span: source_span(fn_name_span) });
    };

    let mut pos_args = Vec::new();
    let mut options = Vec::new();

    if let Some(receiver) = receiver {
        pos_args.push(receiver);
    }

    loop {
        if matches_token_item(lexer.peek(), |t| t != Token::ParenEnd) {
            if matches_token_item(lexer.peek(), |t| matches!(t, Token::Ident(_)))
                && matches_token_item(lexer.peek_n(1), |t| t == Token::Equal)
            {
                let (key, key_span) = expect_map_token(lexer, Token::ident, "parameter name")?;
                let Some(option_info) = fn_info.options.iter().find(|info| info.name == key) else {
                    return Err(Error::UndefinedOption {
                        fn_ident:  fn_name,
                        key_ident: key.to_string(),
                        span:      source_span(key_span),
                    });
                };

                expect_token(lexer, |t| t == Token::Equal, "`=`")?;

                match option_info.ty {
                    noise::OptionType::Register => {
                        let register = parse_value(ctx, lexer, Some((1, None)))?[0];
                        options.push((key.to_string(), FnOption::Register(register)));
                    }
                    noise::OptionType::FromStr => {
                        let num = parse_literal(lexer)?;
                        options.push((key.to_string(), FnOption::FromStr(num.to_string())));
                    }
                }
            } else {
                let values = parse_value(ctx, lexer, None)?;
                pos_args.extend(values);
            }

            if matches_token_item(lexer.peek(), |t| t == Token::ParenEnd) {
                break;
            }
            expect_token(lexer, |t| t == Token::Comma, "`,`")?;
        } else {
            break;
        }
    }

    let (_, paren_end) = expect_token(lexer, |t| t == Token::ParenEnd, "`)`")?;

    if pos_args.len() != fn_info.params.len() && fn_info.params.last().is_none_or(|p| !p.variadic) {
        return Err(Error::InArityMismatch {
            ident: fn_name,
            span:  source_span(fn_name_span.start..paren_end.end),
            def:   fn_info.params.len(),
            src:   pos_args.len(),
        });
    }

    if fn_info.outputs.len() == 1 {
        let value = ctx.insert_value(Value::FnCall(FnCall { name: fn_name, pos_args, options }));
        Ok(vec![value])
    } else {
        let virt = ctx.insert_value(Value::FnCall(FnCall { name: fn_name, pos_args, options }));
        let vec = (0..fn_info.outputs.len())
            .map(|index| ctx.insert_value(Value::Index(Index { value: virt, index })))
            .collect();
        Ok(vec)
    }
}

fn expect_non_eof<'src>(
    lexer: &mut TokenStream<'src>,
    expect: &'static str,
) -> Result<(Token<'src>, logos::Span), Error> {
    match lexer.next() {
        None => Err(Error::ExpectToken {
            expect,
            got: "EOF",
            span: SourceSpan::new(SourceOffset::from(lexer.lexer.source().len()), 0),
        }),
        Some((Ok(token), span)) => Ok((token, span)),
        Some((Err(()), span)) => Err(Error::Lex { span: source_span(span) }),
    }
}

fn expect_token<'src>(
    lexer: &mut TokenStream<'src>,
    test: impl Fn(Token<'src>) -> bool,
    expect: &'static str,
) -> Result<(Token<'src>, logos::Span), Error> {
    expect_map_token(lexer, |t| test(t).then_some(t), expect)
}

fn expect_map_token<'src, T>(
    lexer: &mut TokenStream<'src>,
    test: impl Fn(Token<'src>) -> Option<T>,
    expect: &'static str,
) -> Result<(T, logos::Span), Error> {
    let (token, span) = expect_non_eof(lexer, expect)?;
    if let Some(resp) = test(token) {
        Ok((resp, span))
    } else {
        Err(Error::ExpectToken { expect, got: token.into(), span: source_span(span) })
    }
}

#[derive(Debug, Snafu, Diagnostic)]
pub enum Error {
    #[snafu(display("Unknown token"))]
    Lex {
        #[label]
        span: SourceSpan,
    },
    #[snafu(display("Expected {expect}, got {got}"))]
    ExpectToken {
        expect: &'static str,
        got:    &'static str,
        #[label]
        span:   SourceSpan,
    },
    #[snafu(display("Variable `{ident}` defined multiple times"))]
    DuplicateVariable {
        ident:     String,
        #[label = "previously defined here"]
        prev_span: SourceSpan,
        #[label = "redefined here"]
        next_span: SourceSpan,
    },
    #[snafu(display("Output `{}` assigned multiple times", output.lower()))]
    DuplicateOutput {
        output:    Output,
        #[label = "previously assigned here"]
        prev_span: SourceSpan,
        #[label = "reassigned here"]
        next_span: SourceSpan,
    },
    #[snafu(display("Undefined variable `{ident}`"))]
    UndefinedVariable {
        ident: String,
        #[label]
        span:  SourceSpan,
    },
    #[snafu(display("Undefined function `{ident}`"))]
    UndefinedFunction {
        ident: String,
        #[label]
        span:  SourceSpan,
    },
    #[snafu(display("`{ident}` expects {def} positional arguments, got {src}"))]
    InArityMismatch {
        ident: String,
        #[label]
        span:  SourceSpan,
        def:   usize,
        src:   usize,
    },
    #[snafu(display("`{fn_ident}` does not accept an option called `{key_ident}`"))]
    UndefinedOption {
        fn_ident:  String,
        key_ident: String,
        #[label]
        span:      SourceSpan,
    },
    #[snafu(display("Cannot use `a.b()` syntax when `a` is a function with multiple outputs"))]
    MultiValueReceiver {
        #[label]
        span: SourceSpan,
    },
    #[snafu(display("Expected {expect} value(s), got {actual} value(s)"))]
    UnbalancedArity {
        #[label = "{expect} outputs expected"]
        reason_span: SourceSpan,
        expect:      usize,
        #[label = "this produces {actual} outputs"]
        expr_span:   SourceSpan,
        actual:      usize,
    },
    #[snafu(display("Expected {expect} value(s), got {actual} value(s)"))]
    DisallowedArity {
        expect:    usize,
        #[label = "this produces {actual} outputs"]
        expr_span: SourceSpan,
        actual:    usize,
    },
}

fn source_span(range: logos::Span) -> SourceSpan {
    SourceSpan::new(SourceOffset::from(range.start), range.end - range.start)
}

/// Implements an API like `Peekable` but also exposes the underlying lexer.
struct TokenStream<'src> {
    peeked: VecDeque<(Result<Token<'src>, ()>, logos::Span)>,
    lexer:  SpannedIter<'src, Token<'src>>,
}

impl<'src> TokenStream<'src> {
    pub fn new(lexer: SpannedIter<'src, Token<'src>>) -> Self {
        Self { peeked: VecDeque::new(), lexer }
    }

    pub fn next(&mut self) -> TokenStreamItem<'src> {
        if let Some(peek) = self.peeked.pop_front() { Some(peek) } else { self.lexer.next() }
    }

    pub fn peek(&mut self) -> TokenStreamItem<'src> {
        if let Some(peeked) = self.peeked.front() {
            Some(peeked.clone())
        } else {
            let next = self.lexer.next()?;
            self.peeked.push_back(next.clone());
            Some(next)
        }
    }

    pub fn peek_n(&mut self, n: usize) -> TokenStreamItem<'src> {
        if let Some(peeked) = self.peeked.get(n) {
            Some(peeked.clone())
        } else {
            while self.peeked.len() <= n {
                let next = self.lexer.next()?;
                self.peeked.push_back(next);
            }
            self.peeked.get(n).cloned()
        }
    }
}

type TokenStreamItem<'src> = Option<(Result<Token<'src>, ()>, logos::Span)>;

fn matches_token_item<'src>(
    item: TokenStreamItem<'src>,
    t: impl FnOnce(Token<'src>) -> bool,
) -> bool {
    match item {
        Some((Ok(token), _)) => t(token),
        _ => false,
    }
}

fn merge_spans(mut spans: impl Iterator<Item = logos::Span>) -> Option<logos::Span> {
    let mut out = spans.next()?;
    for span in spans {
        out.start = out.start.min(span.start);
        out.end = out.end.max(span.end);
    }
    Some(out)
}

#[cfg(test)]
mod tests;
