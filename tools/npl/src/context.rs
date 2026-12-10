use enum_map::{Enum, EnumMap};
use foldhash::HashMap;
use ordered_float::NotNan;

#[derive(Default)]
pub struct Context {
    pub known_values: HashMap<Value, ValueRef>,
    pub variables:    HashMap<String, (ValueRef, logos::Span)>,
    pub output:       EnumMap<Output, Option<(ValueRef, logos::Span)>>,
}

impl Context {
    pub fn insert_value(&mut self, value: Value) -> ValueRef {
        let new_ref = ValueRef(self.known_values.len());
        *self.known_values.entry(value).or_insert(new_ref)
    }

    pub fn into_values(self) -> (Vec<Option<Value>>, EnumMap<Output, Option<ValueRef>>) {
        let mut list = vec![None; self.known_values.len()];
        for (value, vr) in self.known_values {
            list[vr.0] = Some(value);
        }
        (list, self.output.map(|_, value| value.map(|pair| pair.0)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ValueRef(pub usize);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Value {
    LitNum(String),
    Param(Param),
    FnCall(FnCall),
    // TODO consider refactoring this away making `ValueRef` into a simple `(StepId, usize)` struct?
    Index(Index),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Param {
    X,
    Y,
    T,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FnCall {
    pub name:     String,
    pub pos_args: Vec<ValueRef>,
    pub options:  Vec<(String, FnOption)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FnOption {
    Register(ValueRef),
    FromStr(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Index {
    pub value: ValueRef,
    pub index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Enum)]
pub enum Output {
    X,
    Y,
}

impl Output {
    pub fn lower(self) -> char {
        match self {
            Self::X => 'x',
            Self::Y => 'y',
        }
    }
}
