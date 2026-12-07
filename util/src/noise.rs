//! Field generation function utils.
//!
//! The code is extracted to `util` instead of `physics` so that we can reuse this in `tools`.
//!
//! The generator is a pipeline of functions that
//! converts a Vec3 (`[x_coord, y_coord, time]`) into an output vector.
//!
//! The pipeline functions operate on a buffer of registers.
//! Initially, the input vector is stored in the first three registers,
//! i.e. `{0: x, 1: y, 2: time}`.
//! Other registers are uninitialized and may be of arbitrary value (but is not UB to read in Rust).
//!
//! Each pipeline function executes operations on specified input registers
//! and writes the result to output registers.
//!
//! The pipeline output vector is specified by selecting specific registers as output components.
//!
//! The engine performs necessary validation to avoid aliasing
//! (using the same register as input and output in the same function),
//! but it does not perform any validation on reading uninitialized registers,
//! nor does it perform any optimization to minimize register allocation.
//! Runtime memory usage is selected to fit the greatest register index used in the pipeline.
//!
//! For security reasons, the number of registers used must not be greater than 256.
//! Note that registers may be reused, so it is unreasonable to require more than 256 registers.

use std::time::Duration;
use std::{iter, ops};

use bevy::math::{Mat3, U8Vec3, Vec4};
pub use bevy::math::{Vec2, Vec3};
use enum_dispatch::enum_dispatch;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use traffloat_macro_util::NoiseFunction;

mod register;
pub use register::Register;
use register::RegisterData;

mod simplex;

const MAX_REGISTERS: usize = 256;

#[derive(Debug, Clone)]
pub struct ValidatedPipeline {
    pipeline:             NonValidatedPipeline,
    num_registers:        usize,
    /// This array is not necessarily disjoint.
    pub output_registers: [Register; 2],
}

impl ValidatedPipeline {
    pub fn new(pipeline: NonValidatedPipeline) -> Result<Self, ValidationError> {
        let max_register = pipeline.validate()?;
        let output_registers = pipeline.output_registers;
        Ok(Self { pipeline, num_registers: (max_register + 1).max(3), output_registers })
    }

    pub fn pipeline(&self) -> &NonValidatedPipeline { &self.pipeline }

    pub fn num_registers(&self) -> usize { self.num_registers }

    pub fn new_data(&self) -> RegisterData { RegisterData::new(self.num_registers) }

    pub fn seed(&mut self, seed: u64) {
        for entry in &mut self.pipeline.entries {
            entry.function.seed(seed);
        }
    }

    pub fn evaluate(&self, inputs: &[Vec3], data: &mut RegisterData) {
        {
            // Ensure x,y,z are dropped in this scope since they will be used in the pipeline below.
            let mut x = data.borrow_mut(Register(0));
            let mut y = data.borrow_mut(Register(1));
            let mut z = data.borrow_mut(Register(2));

            inputs.iter().zip(x.iter_mut()).zip(y.iter_mut()).zip(z.iter_mut()).for_each(
                |(((input, x), y), z)| {
                    *x = input.x;
                    *y = input.y;
                    *z = input.z;
                },
            );
        }

        for entry in &self.pipeline.entries {
            entry.function.compute(data);
        }
    }
}

impl Serialize for ValidatedPipeline {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.pipeline.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ValidatedPipeline {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let pipeline = NonValidatedPipeline::deserialize(deserializer)?;
        Self::new(pipeline).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NonValidatedPipeline {
    pub entries:          Vec<PipelineEntry>,
    pub output_registers: [Register; 2],
}

impl NonValidatedPipeline {
    pub fn validate(&self) -> Result<usize, ValidationError> {
        let mut max_register = 2;
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        let mut refmuts = Vec::new();

        for (function_index, entry) in self.entries.iter().enumerate() {
            inputs.clear();
            entry.function.collect_inputs(&mut inputs);

            outputs.clear();
            entry.function.collect_outputs(&mut outputs);

            refmuts.clear();
            entry.function.collect_refmuts(&mut refmuts);

            for registers in [&inputs, &outputs] {
                for &register in registers {
                    if register.0 >= MAX_REGISTERS {
                        return Err(ValidationError::RegisterOutOfBounds {
                            register,
                            function_index,
                        });
                    }
                    max_register = max_register.max(register.0);
                }
            }

            if let Some(&register) = inputs.iter().find(|&r| outputs.contains(r)) {
                return Err(ValidationError::AliasedRegister { function_index, register });
            }

            let mut exclusive: Vec<_> = outputs.iter().chain(&refmuts).copied().collect();
            exclusive.sort();
            if let Some(pair) = exclusive.windows(2).find(|pair| pair[0] == pair[1]) {
                return Err(ValidationError::AliasedRegister { function_index, register: pair[0] });
            }
        }

        if let Some(&requested) = self.output_registers.iter().find(|&&r| r.0 > max_register) {
            return Err(ValidationError::UndefinedOutputRegister {
                requested,
                max: Register(max_register),
            });
        }

        Ok(max_register)
    }
}

#[derive(Debug, Clone, snafu::Snafu)]
pub enum ValidationError {
    #[snafu(display(
        "Register {register:?} is used as a parameter in function {function_index} multiple times \
         and not all inputs; only inputs may be reused."
    ))]
    AliasedRegister { function_index: usize, register: Register },
    #[snafu(display(
        "{function_index} uses excessively large register {register:?} >= {MAX_REGISTERS}"
    ))]
    RegisterOutOfBounds { function_index: usize, register: Register },
    #[snafu(display(
        "Output register {requested:?} is out of bounds (max register used in pipeline is {max:?})"
    ))]
    UndefinedOutputRegister { requested: Register, max: Register },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineEntry {
    pub function: Function,
}

/// Computes the field value at a point.
///
/// In the initial input, the vector `v` corresponds to `[x_coord, y_coord, time]`.
#[enum_dispatch]
pub trait FunctionTrait: Compute {
    fn collect_inputs(&self, registers: &mut Vec<Register>);

    fn collect_outputs(&self, registers: &mut Vec<Register>);

    fn collect_refmuts(&self, registers: &mut Vec<Register>);
}

#[enum_dispatch]
pub trait Compute {
    fn seed(&mut self, seed: u64) { _ = seed }

    fn compute(&self, data: &RegisterData);
}

pub struct FunctionInfo {
    pub params:    &'static [ParamInfo],
    pub outputs:   &'static [OutputInfo],
    pub options:   &'static [OptionInfo],
    pub construct: Box<
        dyn Fn(
            &[Register],
            &[Register],
            &[(&str, Register)],
            &[(&str, &str)],
        ) -> Result<Function, String>,
    >,
}

pub struct ParamInfo {
    pub name:     &'static str,
    pub variadic: bool,
    pub refmut:   bool,
}

pub struct OutputInfo {
    pub name: &'static str,
}

pub struct OptionInfo {
    pub name: &'static str,
    pub ty:   OptionType,
}

pub enum OptionType {
    Register,
    FromStr,
}

pub trait GetInfo {
    fn info() -> FunctionInfo;
}

macro_rules! function_enum {
    ($($variant:ident ($ty:ty),)*) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[enum_dispatch(FunctionTrait, Compute)]
        pub enum Function {
            $($variant($ty),)*
        }

        impl Function {
            pub fn info_by_name(name: &str) -> Option<FunctionInfo> {
                match name {
                    $(
                        stringify!($variant) => Some(<$ty>::info()),
                    )*
                    _ => None,
                }
            }
        }
    }
}

function_enum! {
    Constant(Constant),
    Sin(Sin),
    Cos(Cos),
    Tan(Tan),
    SinCos(SinCos),
    ArcSin(ArcSin),
    ArcCos(ArcCos),
    ArcTan(ArcTan),
    Atan2(Atan2),
    Add(Add),
    Sub(Sub),
    Mul(Mul),
    Div(Div),
    Pow(Pow),
    Max(Max),
    Min(Min),
    IfNan(IfNan),
    Simplex2d(Simplex<2>),
    Simplex3d(Simplex<3>),
    Simplex4d(Simplex<4>),
}

#[derive(Debug, Clone, Serialize, Deserialize, NoiseFunction)]
pub struct Constant {
    #[option(type = FromStr)]
    pub value:  f32,
    #[output]
    pub output: Register,
}

impl Compute for Constant {
    fn compute(&self, data: &RegisterData) {
        let mut outputs = data.borrow_mut(self.output);
        outputs.fill(self.value);
    }
}

macro_rules! define_unary_function {
    ($name:ident, $op:expr) => {
        #[derive(Debug, Clone, Serialize, Deserialize, NoiseFunction)]
        pub struct $name {
            #[input]
            pub input:  Register,
            #[output]
            pub output: Register,
        }

        impl Compute for $name {
            fn compute(&self, data: &RegisterData) {
                let inputs = data.borrow(self.input);
                let mut outputs = data.borrow_mut(self.output);
                inputs.iter().zip(&mut *outputs).for_each(|(&input, output)| {
                    *output = $op(input);
                });
            }
        }
    };
}

define_unary_function!(Sin, |x: f32| x.sin());
define_unary_function!(Cos, |x: f32| x.cos());
define_unary_function!(Tan, |x: f32| x.tan());

define_unary_function!(ArcSin, |x: f32| x.asin());
define_unary_function!(ArcCos, |x: f32| x.acos());
define_unary_function!(ArcTan, |x: f32| x.atan());

macro_rules! define_binary_function {
    ($name:ident, $op:expr) => {
        #[derive(Debug, Clone, Serialize, Deserialize, NoiseFunction)]
        pub struct $name {
            #[input]
            pub a:      Register,
            #[input]
            pub b:      Register,
            #[output]
            pub output: Register,
        }

        impl Compute for $name {
            fn compute(&self, data: &RegisterData) {
                let a = data.borrow(self.a);
                let b = data.borrow(self.b);
                let mut outputs = data.borrow_mut(self.output);
                a.iter().zip(&*b).zip(&mut *outputs).for_each(|((&a, &b), out)| {
                    *out = $op(a, b);
                });
            }
        }
    };
}

define_binary_function!(Add, <f32 as ops::Add>::add);
define_binary_function!(Sub, <f32 as ops::Sub>::sub);
define_binary_function!(Mul, <f32 as ops::Mul>::mul);
define_binary_function!(Div, <f32 as ops::Div>::div);
define_binary_function!(Pow, f32::powf);
define_binary_function!(Max, f32::max);
define_binary_function!(Min, f32::min);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Polynomial {
    pub terms:  Vec<PolynomialTerm>,
    pub output: Register,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolynomialTerm {
    pub coefficient: f32,
    pub base:        Register,
    pub exponent:    i32,
}

impl Compute for Polynomial {
    fn compute(&self, data: &RegisterData) {
        let mut outputs = data.borrow_mut(self.output);
        let terms: Vec<_> = self
            .terms
            .iter()
            .map(|term| {
                let base = data.borrow(term.base);
                assert_eq!(outputs.len(), base.len()); // safety assertion
                (term, base)
            })
            .collect();

        for (i, output) in outputs.iter_mut().enumerate() {
            *output = terms
                .iter()
                .map(|(term, base)| {
                    let base = unsafe {
                        // SAFETY: `outputs.len() == base.len()` as checked above.
                        // We try to avoid bounds checks here to allow vectorization.
                        *base.get_unchecked(i)
                    };
                    term.coefficient * base.powi(term.exponent)
                })
                .sum();
        }
    }
}

impl FunctionTrait for Polynomial {
    fn collect_inputs(&self, registers: &mut Vec<Register>) {
        registers.extend(self.terms.iter().map(|term| term.base));
    }

    fn collect_outputs(&self, registers: &mut Vec<Register>) { registers.push(self.output) }

    fn collect_refmuts(&self, _: &mut Vec<Register>) {}
}

#[derive(Debug, Clone, Serialize, Deserialize, NoiseFunction)]
pub struct SinCos {
    #[input]
    pub input:      Register,
    #[output]
    pub sin_output: Register,
    #[output]
    pub cos_output: Register,
}

impl Compute for SinCos {
    fn compute(&self, data: &RegisterData) {
        let inputs = data.borrow(self.input);
        let mut sin_outputs = data.borrow_mut(self.sin_output);
        let mut cos_outputs = data.borrow_mut(self.cos_output);
        inputs.iter().zip(&mut *sin_outputs).zip(&mut *cos_outputs).for_each(
            |((&input, sin_out), cos_out)| {
                let (sin, cos) = input.sin_cos();
                *sin_out = sin;
                *cos_out = cos;
            },
        );
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, NoiseFunction)]
pub struct Atan2 {
    #[input]
    pub x:      Register,
    #[input]
    pub y:      Register,
    #[output]
    pub output: Register,
}

impl Compute for Atan2 {
    fn compute(&self, data: &RegisterData) {
        let x = data.borrow(self.x);
        let y = data.borrow(self.y);
        let mut outputs = data.borrow_mut(self.output);
        x.iter().zip(&*y).zip(&mut *outputs).for_each(|((&x, &y), out)| {
            *out = f32::atan2(y, x);
        });
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, NoiseFunction)]
pub struct IfNan {
    /// The register used for both input and output.
    #[refmut]
    pub register: Register,
    #[input]
    pub then:     Register,
}

impl Compute for IfNan {
    fn compute(&self, data: &RegisterData) {
        let mut slice = data.borrow_mut(self.register);
        let defaults = data.borrow(self.then);
        for (value, &default) in slice.iter_mut().zip(&*defaults) {
            if value.is_nan() {
                *value = default;
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, NoiseFunction)]
pub struct Simplex<const N: usize>
where
    [Register; N]: Serialize + DeserializeOwned,
    [f32; N]: SimplexArray,
    Function: From<Self>,
{
    #[input(var)]
    pub inputs: [Register; N],
    #[output]
    pub output: Register,

    #[option(type = FromStr)]
    pub salt: u32,

    #[serde(skip)]
    permutation: simplex::PermutationTable,
}

impl<const N: usize> Compute for Simplex<N>
where
    [Register; N]: Serialize + DeserializeOwned,
    [f32; N]: SimplexArray,
    Function: From<Self>,
{
    fn seed(&mut self, seed: u64) {
        #[expect(clippy::cast_possible_truncation, reason = "explicit truncation")]
        let xor_seed = (seed as u32) ^ ((seed >> 32) as u32);
        self.permutation = simplex::PermutationTable::new(xor_seed ^ self.salt);
    }

    fn compute(&self, data: &RegisterData) {
        let mut outputs = data.borrow_mut(self.output);
        let input_slices: [_; N] = self.inputs.map(|r| {
            let input = data.borrow(r);
            assert_eq!(outputs.len(), input.len()); // safety assertion
            input
        });

        for (slice_index, output) in outputs.iter_mut().enumerate() {
            let input = input_slices.each_ref().map(|input| unsafe {
                // SAFETY: `outputs.len() == input.len()` as checked above.
                // Avoid bounds checks to avoid a branch.
                *input.get_unchecked(slice_index)
            });

            *output = input.do_simplex(&self.permutation);
        }
    }
}

pub trait SimplexArray {
    fn do_simplex(self, hasher: &impl simplex::NoiseHasher) -> f32;
}

impl SimplexArray for [f32; 2] {
    fn do_simplex(self, hasher: &impl simplex::NoiseHasher) -> f32 {
        simplex::simplex_2d(Vec2::from_array(self), hasher).0
    }
}

impl SimplexArray for [f32; 3] {
    fn do_simplex(self, hasher: &impl simplex::NoiseHasher) -> f32 {
        simplex::simplex_3d(Vec3::from_array(self), hasher).0
    }
}

impl SimplexArray for [f32; 4] {
    fn do_simplex(self, hasher: &impl simplex::NoiseHasher) -> f32 {
        simplex::simplex_4d(Vec4::from_array(self), hasher).0
    }
}
