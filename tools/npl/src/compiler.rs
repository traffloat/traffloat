use std::collections::BinaryHeap;
use std::num::ParseFloatError;
use std::{cmp, iter};

use either::Either;
use enum_map::EnumMap;
use foldhash::HashMap;
use traffloat_util::noise::{self, PipelineEntry, Register};

use crate::context::{Context, FnCall, FnOption, Output, Param, Value, ValueRef};

pub fn compile(ctx: Context) -> Result<noise::ValidatedPipeline, Error> {
    let mut alloc = RegisterAllocator::default();

    let mut value_list = vec![None; ctx.known_values.len()];
    for (value, &ref_) in &ctx.known_values {
        value_list[ref_.0] = Some(value);
    }

    let mut dep_graph = DepGraph::default();
    for (value, &ref_) in &ctx.known_values {
        dep_graph.add_value(value, ref_, &value_list);
    }

    for list in dep_graph.dependents.values_mut() {
        list.sort();
    }

    let is_program_output = |ref_| {
        ctx.output.iter().filter_map(|(_, v)| v.as_ref()).any(|&(output_ref, _)| {
            ref_ == output_ref || matches!(value_list.get(output_ref.0), Some(Some(Value::Index(index))) if index.value == ref_)
        })
    };

    // These are always preassigned by the engine.
    alloc.top.0 = 3; // allocate in_x, in_y, in_t
    for (i, param) in [(0, Param::X), (1, Param::Y), (2, Param::T)] {
        if let Some(&ref_) = ctx.known_values.get(&Value::Param(param)) {
            alloc.assign_with(
                ScalarRef { ref_, index: 0 },
                Register(i),
                &dep_graph,
                is_program_output(ref_),
            );
        }
    }

    // Allocate without sorting, just based on the order given by the user.
    // The order of ValueRef assignment must have followed dependency order during context build.

    for (ref_, value) in value_list.iter().enumerate() {
        let ref_ = ValueRef(ref_);
        let &Some(value) = value else { continue };
        assign_value(ref_, value, &mut alloc, &dep_graph, is_program_output(ref_));
    }

    let mut outputs = Vec::new();
    for (i, value) in value_list.iter().enumerate() {
        if let Some(value) = value {
            write_output(&mut outputs, value, ValueRef(i), &mut alloc, &value_list)?;
        }
    }

    let output_registers = ctx.output.try_map(|output, option| {
        option
            .and_then(|(ref_, _)| alloc.get(ref_, &value_list))
            .ok_or(Error::MissingOutput { output })
    })?;

    Ok(noise::ValidatedPipeline::new(noise::NonValidatedPipeline {
        entries:          outputs,
        output_registers: [Output::X, Output::Y].map(|output| output_registers[output]),
    })
    .expect("internal validation error"))
}

fn assign_value(
    ref_: ValueRef,
    value: &Value,
    alloc: &mut RegisterAllocator,
    dep_graph: &DepGraph,
    is_program_output: bool,
) {
    // List the `ScalarRef`s that require register assignment.
    let outputs = match value {
        Value::LitNum(_) => Either::Right(Either::Right(iter::once(ScalarRef { ref_, index: 0 }))),
        // Value::Param has already been assigned above.
        Value::Param(_) => Either::Right(Either::Left(iter::empty())),
        Value::FnCall(call) => {
            let fn_info = noise::Function::info_by_name(&call.name).expect("checked during parse");
            Either::Left((0..fn_info.outputs.len()).map(|index| ScalarRef { ref_, index }))
        }
        // Value::Index is a virtual function that gets skipped in future stages.
        Value::Index(_) => Either::Right(Either::Left(iter::empty())),
    };

    for output in outputs {
        alloc.assign(output, dep_graph, is_program_output);
    }

    alloc.recycle_lte(ref_);
}

#[derive(Default)]
struct RegisterAllocator {
    top:      Register,
    /// FILO queue to maximize cache reuse.
    recycled: Vec<Register>,

    assigned:     HashMap<ScalarRef, Register>,
    dealloc_heap: BinaryHeap<(cmp::Reverse<ValueRef>, Register)>,
}

impl RegisterAllocator {
    fn recycle(&mut self, register: Register) { self.recycled.push(register); }

    fn allocate(&mut self) -> Register {
        if let Some(pop) = self.recycled.pop() {
            pop
        } else {
            let next = self.top;
            self.top.0 += 1;
            next
        }
    }

    fn assign(&mut self, ref_: ScalarRef, dep_graph: &DepGraph, is_output: bool) -> Register {
        let register = self.allocate();
        self.assign_with(ref_, register, dep_graph, is_output);
        register
    }

    fn assign_with(
        &mut self,
        ref_: ScalarRef,
        register: Register,
        dep_graph: &DepGraph,
        is_output: bool,
    ) {
        self.assigned.insert(ref_, register);

        if !is_output {
            if let Some(&max_dependent) = dep_graph.dependents.get(&ref_).and_then(|v| v.last()) {
                self.dealloc_heap.push((cmp::Reverse(max_dependent), register));
            } else {
                // the register is never used after this instruction,
                // but we will still need to write it somewhere
                // and reserve it until this instruction completes.
                self.dealloc_heap.push((cmp::Reverse(ValueRef(0)), register));
            }
        }
    }

    fn recycle_lte(&mut self, max_dependent: ValueRef) {
        while let Some((head, _)) = self.dealloc_heap.peek() {
            if head.0 > max_dependent {
                break;
            }
            // when stabilize binary_heap_pop_if -_-#
            // AI attribution: this emoticon is vibe coded
            // because I couldn't think of a good alternative to the colon open parenthesis sad emoticon
            // that looks good on my font and doesn't cause editor pairing caveats
            let (_, register) = self.dealloc_heap.pop().expect("peek is some");
            self.recycle(register);
        }
    }

    fn get(&self, ref_: ValueRef, value_list: &[Option<&Value>]) -> Option<Register> {
        let scalar = if let Some(Some(Value::Index(index))) = value_list.get(ref_.0) {
            ScalarRef { ref_: index.value, index: index.index }
        } else {
            ScalarRef { ref_, index: 0 }
        };
        self.assigned.get(&scalar).copied()
    }
}

#[derive(Default)]
struct DepGraph {
    /// Key = dependency, value = dependent
    dependents: HashMap<ScalarRef, Vec<ValueRef>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ScalarRef {
    ref_:  ValueRef,
    index: usize,
}

impl DepGraph {
    fn add_value(&mut self, value: &Value, dependent: ValueRef, value_list: &[Option<&Value>]) {
        match value {
            Value::FnCall(call) => {
                for &dependency in &call.pos_args {
                    self.add(dependency, dependent, value_list);
                }
                for (_, option) in &call.options {
                    if let &FnOption::Register(dependency) = option {
                        self.add(dependency, dependent, value_list);
                    }
                }
            }
            Value::Index(index) => {
                if let Some(pointee) = &value_list[index.value.0] {
                    self.add_value(pointee, dependent, value_list);
                }
            }
            _ => {}
        }
    }

    fn add(&mut self, dependency: ValueRef, dependent: ValueRef, value_list: &[Option<&Value>]) {
        if let Some(Some(Value::Index(index))) = value_list.get(dependency.0) {
            self.dependents
                .entry(ScalarRef { ref_: index.value, index: index.index })
                .or_default()
                .push(dependent);
        } else {
            self.dependents
                .entry(ScalarRef { ref_: dependency, index: 0 })
                .or_default()
                .push(dependent);
        }
    }
}

fn write_output(
    pipeline: &mut Vec<PipelineEntry>,
    value: &Value,
    out_ref: ValueRef,
    alloc: &mut RegisterAllocator,
    value_list: &[Option<&Value>],
) -> Result<(), Error> {
    match value {
        Value::LitNum(num) => pipeline.push(PipelineEntry {
            function: noise::Constant {
                value:  num.parse().map_err(|err| Error::ParseFloat { err })?,
                output: *alloc
                    .assigned
                    .get(&ScalarRef { ref_: out_ref, index: 0 })
                    .expect("must be assigned during assign_value"),
            }
            .into(),
        }),
        // does not require an explicit instruction
        Value::Param(_) => {}
        Value::FnCall(call) => {
            let fn_info = noise::Function::info_by_name(&call.name).expect("checked during parse");

            let pos_args: Vec<_> = call
                .pos_args
                .iter()
                .map(|arg| {
                    alloc.get(*arg, value_list).expect("must be assigned during assign_value")
                })
                .collect();

            let outputs: Vec<_> = (0..fn_info.outputs.len())
                .map(|index| {
                    alloc
                        .assigned
                        .get(&ScalarRef { ref_: out_ref, index })
                        .copied()
                        .unwrap_or(alloc.top)
                })
                .collect();

            let mut reg_options = Vec::new();
            let mut str_options = Vec::new();

            for (key, option) in &call.options {
                match option {
                    FnOption::Register(reg) => reg_options.push((key.as_str(), {
                        alloc.get(*reg, value_list).expect("must be assigned during assign_value")
                    })),
                    FnOption::FromStr(s) => str_options.push((key.as_str(), s.as_str())),
                }
            }

            let function = (fn_info.construct)(&pos_args, &outputs, &reg_options, &str_options)
                .map_err(|err| Error::ConstructFn { fn_name: call.name.clone(), err })?;
            pipeline.push(PipelineEntry { function });
        }
        Value::Index(_) => {}
    }
    Ok(())
}

#[derive(Debug, snafu::Snafu)]
pub enum Error {
    #[snafu(display("Parse number as float: {err}"))]
    ParseFloat { err: ParseFloatError },
    #[snafu(display("Construct call to `{fn_name}`: {err}"))]
    ConstructFn { fn_name: String, err: String },
    #[snafu(display("Program does not assign to output {output:?}"))]
    MissingOutput { output: Output },
}

#[cfg(test)]
mod tests;
