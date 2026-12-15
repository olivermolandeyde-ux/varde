// SPDX-License-Identifier: LicenseRef-VTL-1.0
//! An interpreter for validated modules: values, memory, tables, globals,
//! function calls (with our own call stack, never the host's), traps and fuel.
//!
//! The module is always validated first, so the interpreter trusts the types
//! it pops and pushes; the only runtime failures are the ones the
//! specification calls traps.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::decode::Module;
use crate::instr::{BlockType, Instr, LoadOp, MemArg, StoreOp};
use crate::{Error, Invalid, ValType, decode, validate};

const PAGE: usize = 65_536;
const MAX_PAGES: u32 = 65_536;
const MAX_FRAMES: usize = 10_000;

/// A value on the stack. Floats are kept as their bit patterns so the engine
/// never changes them (NaN payloads survive).
#[derive(Clone, Copy, PartialEq)]
pub enum Value {
    I32(i32),
    I64(i64),
    F32(u32),
    F64(u64),
}

impl Value {
    pub fn i32(v: i32) -> Self {
        Value::I32(v)
    }
    pub fn i64(v: i64) -> Self {
        Value::I64(v)
    }
    pub fn f32(v: f32) -> Self {
        Value::F32(v.to_bits())
    }
    pub fn f64(v: f64) -> Self {
        Value::F64(v.to_bits())
    }
    pub fn as_i32(self) -> Option<i32> {
        match self {
            Value::I32(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_i64(self) -> Option<i64> {
        match self {
            Value::I64(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_f32(self) -> Option<f32> {
        match self {
            Value::F32(bits) => Some(f32::from_bits(bits)),
            _ => None,
        }
    }
    pub fn as_f64(self) -> Option<f64> {
        match self {
            Value::F64(bits) => Some(f64::from_bits(bits)),
            _ => None,
        }
    }
}

impl core::fmt::Debug for Value {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Value::I32(v) => write!(f, "{v}i32"),
            Value::I64(v) => write!(f, "{v}i64"),
            Value::F32(bits) => write!(f, "{}f32", f32::from_bits(bits)),
            Value::F64(bits) => write!(f, "{}f64", f64::from_bits(bits)),
        }
    }
}

fn zero(t: ValType) -> Value {
    match t {
        ValType::I32 => Value::I32(0),
        ValType::I64 => Value::I64(0),
        ValType::F32 => Value::F32(0),
        ValType::F64 => Value::F64(0),
    }
}

/// Why an execution stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trap {
    /// `unreachable` was executed: a Varde panic lands here.
    Unreachable,
    /// The fuel ran out, which stops endless loops.
    OutOfFuel,
    DivideByZero,
    IntegerOverflow,
    /// A float that cannot become an integer (NaN) was truncated.
    InvalidConversion,
    /// A load, store or bulk memory operation outside the memory.
    OutOfBounds,
    /// A table index outside the table.
    InvalidTableIndex,
    /// A `call_indirect` through a null element.
    UninitializedElement,
    /// A `call_indirect` whose function has another type than the call site.
    IndirectTypeMismatch,
    /// Too many nested calls.
    CallStackExhausted,
    /// The export does not exist, or is not a function.
    UnknownExport,
    /// An import this engine cannot serve (the host declined it).
    UnsupportedImport,
    /// The host refused the call and wrote why; the text is shown as is.
    Host(String),
    /// The module was not validated, or the engine is confused: a bug.
    TypeMismatch,
    StackUnderflow,
    /// A debugged run stopped (V12.8). Only `debug_start` and `debug_resume`
    /// see this; they turn it into a `Stop`.
    Paused,
}

impl core::fmt::Display for Trap {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let text = match self {
            Trap::Unreachable => "unreachable",
            Trap::OutOfFuel => "fuel exhausted",
            Trap::DivideByZero => "division by zero",
            Trap::IntegerOverflow => "integer overflow",
            Trap::InvalidConversion => "invalid conversion to integer",
            Trap::OutOfBounds => "out of bounds memory access",
            Trap::InvalidTableIndex => "undefined element",
            Trap::UninitializedElement => "uninitialized element",
            Trap::IndirectTypeMismatch => "indirect call type mismatch",
            Trap::CallStackExhausted => "call stack exhausted",
            Trap::UnknownExport => "unknown export",
            Trap::UnsupportedImport => "unsupported import",
            Trap::Host(why) => return f.write_str(why),
            Trap::TypeMismatch => "type mismatch",
            Trap::StackUnderflow => "stack underflow",
            Trap::Paused => "paused",
        };
        f.write_str(text)
    }
}

/// Why an instance could not be created.
#[derive(Debug)]
pub enum LoadError {
    Decode(Error),
    Invalid(Invalid),
    Trap(Trap),
}

impl From<Trap> for LoadError {
    fn from(t: Trap) -> Self {
        LoadError::Trap(t)
    }
}

impl core::fmt::Display for LoadError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            LoadError::Decode(e) => write!(f, "decode: {e:?}"),
            LoadError::Invalid(e) => write!(f, "invalid: {e}"),
            LoadError::Trap(t) => write!(f, "instantiate: {t}"),
        }
    }
}

/// The host's view of memory, so imports can read and write Varde's strings.
pub struct Memory {
    bytes: Vec<u8>,
    max_pages: u32,
}

impl Memory {
    pub fn new(min_pages: u32, max_pages: Option<u32>) -> Self {
        let max = max_pages.unwrap_or(MAX_PAGES).min(MAX_PAGES);
        let min = min_pages.min(max);
        Self {
            bytes: vec![0; min as usize * PAGE],
            max_pages: max,
        }
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn pages(&self) -> u32 {
        (self.bytes.len() / PAGE) as u32
    }

    pub fn read(&self, addr: usize, len: usize) -> Result<&[u8], Trap> {
        let end = addr.checked_add(len).ok_or(Trap::OutOfBounds)?;
        self.bytes.get(addr..end).ok_or(Trap::OutOfBounds)
    }

    pub fn write(&mut self, addr: usize, data: &[u8]) -> Result<(), Trap> {
        let end = addr.checked_add(data.len()).ok_or(Trap::OutOfBounds)?;
        let dst = self.bytes.get_mut(addr..end).ok_or(Trap::OutOfBounds)?;
        dst.copy_from_slice(data);
        Ok(())
    }

    /// Grows by `delta` pages and returns the old size in pages, or -1 when
    /// the memory cannot grow that far.
    pub fn grow(&mut self, delta: u32) -> i32 {
        let old = self.pages();
        let Some(new) = old.checked_add(delta) else {
            return -1;
        };
        if new > self.max_pages {
            return -1;
        }
        let add = delta as usize * PAGE;
        if self.bytes.try_reserve(add).is_err() {
            return -1;
        }
        self.bytes.resize(self.bytes.len() + add, 0);
        old as i32
    }

    fn read_u8(&self, addr: usize) -> Result<u8, Trap> {
        self.bytes.get(addr).copied().ok_or(Trap::OutOfBounds)
    }

    fn read_le(&self, addr: usize, width: usize) -> Result<&[u8], Trap> {
        self.read(addr, width)
    }

    fn store(&mut self, addr: usize, data: &[u8]) -> Result<(), Trap> {
        self.write(addr, data)
    }
}

/// What an instance asks the host to do for an imported function.
pub trait Host {
    /// Calls `module.name` with `args`. `memory` is the instance's memory, so
    /// imports can read and write strings and buffers.
    fn call(
        &mut self,
        module: &str,
        name: &str,
        args: &[Value],
        memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Func,
    Block,
    Loop,
    If,
}

#[derive(Debug, Clone, Copy)]
struct Ctrl {
    kind: Kind,
    /// Stack height when the frame was entered; branching truncates to it.
    height: usize,
    /// Values a branch carries to this label.
    arity: usize,
    /// Where a branch to this label continues.
    ip: usize,
}

#[derive(Debug, Clone, Copy, Default)]
struct Target {
    end: usize,
    else_ip: Option<usize>,
}

struct Compiled {
    locals: Vec<ValType>,
    instrs: Vec<Instr>,
    targets: Vec<Target>,
}

fn compile(body: &crate::Body) -> Compiled {
    let instrs = body.instrs.clone();
    let mut targets = vec![Target::default(); instrs.len()];
    let mut open: Vec<usize> = Vec::new();
    for (i, ins) in instrs.iter().enumerate() {
        match ins {
            Instr::Block(_) | Instr::Loop(_) | Instr::If(_) => open.push(i),
            Instr::Else => {
                if let Some(&if_ip) = open.last() {
                    targets[if_ip].else_ip = Some(i);
                }
            }
            Instr::End => {
                if let Some(start) = open.pop() {
                    targets[start].end = i;
                    if let Some(e) = targets[start].else_ip {
                        targets[e].end = i;
                    }
                }
            }
            _ => {}
        }
    }
    Compiled {
        locals: body.locals.clone(),
        instrs,
        targets,
    }
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    /// Index in the function index space (imports first).
    func: u32,
    /// Index into the defined bodies, when this is not an import.
    body: Option<usize>,
    ip: usize,
    /// Stack index of the first local.
    base: usize,
}

/// A loaded module, ready to run.
/// Why a debugged run stopped (V12.8).
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    /// About to run the first instruction of this function.
    Entered(u32),
    /// Back in this function after a call returned.
    Returned(u32),
    /// The run ended with these results.
    Finished(Vec<Value>),
}

/// How far a debugged run goes before it stops again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// To the next breakpoint.
    Continue,
    /// To the next call of a function of the program.
    Into,
    /// To the next call at this depth or shallower, or the return from this
    /// function.
    Over,
    /// To the return from this function.
    Out,
}

#[derive(Debug, Clone)]
struct Debugger {
    /// Functions that stop the run when entered.
    breakpoints: Vec<bool>,
    /// Functions of the program, the ones stepping stops in.
    user: Vec<bool>,
    step: Step,
    /// The number of frames when the step began.
    depth: usize,
    /// The number of frames at the last instruction.
    last_depth: usize,
    pending: Option<Stop>,
}

impl Debugger {
    /// Decides before an instruction whether the run stops.
    fn check(&mut self, func: u32, ip: usize, frames: usize) -> Option<Stop> {
        let last = self.last_depth;
        self.last_depth = frames;
        let f = func as usize;
        let is_user = self.user.get(f).copied().unwrap_or(false);
        if frames > last && ip == 0 {
            let stop = self.breakpoints.get(f).copied().unwrap_or(false)
                || (is_user
                    && match self.step {
                        Step::Into => true,
                        Step::Over => frames <= self.depth,
                        Step::Continue | Step::Out => false,
                    });
            return stop.then_some(Stop::Entered(func));
        }
        if frames < last && is_user {
            let stop = match self.step {
                Step::Over | Step::Out => frames < self.depth,
                Step::Continue | Step::Into => false,
            };
            return stop.then_some(Stop::Returned(func));
        }
        None
    }
}

/// What a profiled run counted, per function index (V12.7). One instruction
/// is one step of the interpreter, the same unit as fuel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profile {
    /// Times each function was entered.
    pub calls: Vec<u64>,
    /// Instructions run in the function itself.
    pub self_instr: Vec<u64>,
    /// Instructions run in the function and what it called. A recursive
    /// function is counted once, from its outermost call.
    pub total_instr: Vec<u64>,
    /// All instructions run.
    pub instructions: u64,
    /// Open calls: function and the instruction count at its entry.
    open: Vec<(u32, u64)>,
    /// Open calls of each function.
    depth: Vec<u32>,
}

impl Profile {
    fn new(functions: usize) -> Self {
        Profile {
            calls: vec![0; functions],
            self_instr: vec![0; functions],
            total_instr: vec![0; functions],
            instructions: 0,
            open: Vec::new(),
            depth: vec![0; functions],
        }
    }

    /// Called before each instruction with the running function and the
    /// number of frames: a deeper stack means a call, a shallower one that
    /// calls returned.
    fn step(&mut self, func: u32, frames: usize) {
        while self.open.len() > frames {
            self.leave();
        }
        if self.open.len() < frames {
            self.calls[func as usize] += 1;
            self.depth[func as usize] += 1;
            self.open.push((func, self.instructions));
        }
        self.self_instr[func as usize] += 1;
        self.instructions += 1;
    }

    fn leave(&mut self) {
        if let Some((func, entry)) = self.open.pop() {
            let f = func as usize;
            self.depth[f] -= 1;
            if self.depth[f] == 0 {
                self.total_instr[f] += self.instructions - entry;
            }
        }
    }

    fn finish(&mut self) {
        while !self.open.is_empty() {
            self.leave();
        }
    }
}

pub struct Instance<'m> {
    module: Module<'m>,
    /// The bytes this instance was decoded from; empty when it was built
    /// from an already decoded module.
    bytes: &'m [u8],
    /// Type index of every function, imports first.
    func_types: Vec<u32>,
    imported: usize,
    bodies: Vec<Compiled>,
    globals: Vec<Value>,
    memory: Memory,
    table: Vec<Option<u32>>,
    start: Option<u32>,
    fuel: u64,
    stack: Vec<Value>,
    ctrl: Vec<Ctrl>,
    frames: Vec<Frame>,
    /// Where the last instruction ran, for error messages and debugging.
    pos: (u32, usize),
    /// Counts for `varde profile`; off unless asked for.
    profile: Option<Profile>,
    /// Breakpoints and stepping for `varde debug`; off unless asked for.
    debugger: Option<Debugger>,
    /// The end of the module's data segments: heap objects start here.
    data_end: usize,
    /// The module bytes, when this instance owns them (`from_owned`).
    /// Declared last so it is dropped after every view into it.
    owned: Option<Box<[u8]>>,
}

impl Instance<'static> {
    /// Loads a module whose bytes the instance owns.
    ///
    /// A host that keeps an instance alive (the mock host, Tindr's loader)
    /// needs the module bytes to outlive the call that read them. Owning
    /// them here is the alternative to leaking a copy: the boxed block is
    /// freed with the instance, and moving the instance does not move the
    /// heap block that the decoded module borrows.
    pub fn from_owned(wasm: Vec<u8>, fuel: u64) -> Result<Self, LoadError> {
        let owned: Box<[u8]> = wasm.into_boxed_slice();
        // SAFETY: `owned` is moved into the instance returned below. The
        // allocation behind a `Box<[u8]>` keeps its address when the box is
        // moved, and nothing can replace, shrink or mutate it: the field is
        // private and has no setter, and the instance exposes only shared
        // access. The field is declared last, so it is dropped after every
        // other field, including the module view that borrows it. The
        // extended lifetime therefore ends before the bytes are freed.
        let bytes: &'static [u8] =
            unsafe { core::slice::from_raw_parts(owned.as_ptr(), owned.len()) };
        let module = decode(bytes).map_err(LoadError::Decode)?;
        validate(&module).map_err(LoadError::Invalid)?;
        Self::from_module_and_bytes(module, bytes, Some(owned), fuel)
    }
}

impl<'m> Instance<'m> {
    /// Decodes, validates and instantiates a module.
    pub fn load(wasm: &'m [u8], fuel: u64) -> Result<Self, LoadError> {
        let module = decode(wasm).map_err(LoadError::Decode)?;
        validate(&module).map_err(LoadError::Invalid)?;
        Self::from_module_and_bytes(module, wasm, None, fuel)
    }

    /// Instantiates a module that has already been decoded and validated.
    pub fn from_module(module: Module<'m>, fuel: u64) -> Result<Self, LoadError> {
        Self::from_module_and_bytes(module, &[], None, fuel)
    }

    fn from_module_and_bytes(
        module: Module<'m>,
        bytes: &'m [u8],
        owned: Option<Box<[u8]>>,
        fuel: u64,
    ) -> Result<Self, LoadError> {
        let mut func_types = Vec::new();
        for imp in &module.imports {
            match imp.ty {
                crate::ExternType::Func(ty) => func_types.push(ty),
                _ => return Err(Trap::UnsupportedImport.into()),
            }
        }
        let imported = func_types.len();
        func_types.extend_from_slice(&module.funcs);

        let mut globals = Vec::new();
        for g in &module.globals {
            globals.push(const_eval(&g.init, &globals)?);
        }

        let (min, max) = match module.memories.first() {
            Some(l) => (l.min, l.max),
            None => (0, Some(0)),
        };
        let mut memory = Memory::new(min, max);

        let table_len = module.tables.first().map(|t| t.limits.min).unwrap_or(0);
        let mut table = vec![None; table_len as usize];
        for elem in &module.elems {
            let base = const_eval(&elem.offset, &globals)?;
            let base = base.as_i32().ok_or(Trap::TypeMismatch)? as u32 as usize;
            for (i, f) in elem.funcs.iter().enumerate() {
                let slot = base.checked_add(i).ok_or(Trap::OutOfBounds)?;
                *table.get_mut(slot).ok_or(Trap::OutOfBounds)? = Some(*f);
            }
        }

        let mut data_end = 0;
        for data in &module.data {
            let base = const_eval(&data.offset, &globals)?;
            let base = base.as_i32().ok_or(Trap::TypeMismatch)? as u32 as usize;
            memory.write(base, data.bytes)?;
            data_end = data_end.max(base + data.bytes.len());
        }

        let bodies = module.codes.iter().map(compile).collect();
        let start = module.start;
        Ok(Self {
            module,
            bytes,
            func_types,
            imported,
            bodies,
            globals,
            memory,
            table,
            start,
            fuel,
            stack: Vec::new(),
            ctrl: Vec::new(),
            frames: Vec::new(),
            pos: (0, 0),
            profile: None,
            debugger: None,
            data_end,
            owned,
        })
    }

    /// Turns on breakpoints and stepping (V12.8). `user[f]` says whether
    /// function `f` belongs to the program (stepping stops in those only).
    pub fn enable_debugger(&mut self, user: Vec<bool>) {
        let functions = self.func_types.len();
        self.debugger = Some(Debugger {
            breakpoints: vec![false; functions],
            user,
            step: Step::Continue,
            depth: 0,
            last_depth: 0,
            pending: None,
        });
    }

    /// The functions that stop the run when entered.
    pub fn set_breakpoints(&mut self, functions: &[u32]) {
        if let Some(d) = self.debugger.as_mut() {
            d.breakpoints = vec![false; d.user.len().max(self.func_types.len())];
            for f in functions {
                if let Some(slot) = d.breakpoints.get_mut(*f as usize) {
                    *slot = true;
                }
            }
        }
    }

    /// Runs the export until the first stop (V12.8).
    pub fn debug_start(
        &mut self,
        host: &mut dyn Host,
        name: &str,
        args: &[Value],
    ) -> Result<Stop, Trap> {
        if let Some(d) = self.debugger.as_mut() {
            d.last_depth = 0;
            d.step = Step::Continue;
        }
        let result = self.invoke(host, name, args);
        self.finish_debug(result)
    }

    /// Continues a stopped run with the given step.
    pub fn debug_resume(&mut self, host: &mut dyn Host, step: Step) -> Result<Stop, Trap> {
        let depth = self.frames.len();
        if let Some(d) = self.debugger.as_mut() {
            d.step = step;
            d.depth = depth;
        }
        let mut fuel = self.fuel;
        let bodies = core::mem::take(&mut self.bodies);
        let result = self.execute(host, &bodies, &mut fuel);
        self.bodies = bodies;
        self.fuel = fuel;
        self.finish_debug(result)
    }

    fn finish_debug(&mut self, result: Result<Vec<Value>, Trap>) -> Result<Stop, Trap> {
        match result {
            Ok(values) => Ok(Stop::Finished(values)),
            Err(Trap::Paused) => self
                .debugger
                .as_mut()
                .and_then(|d| d.pending.take())
                .ok_or(Trap::TypeMismatch),
            Err(t) => Err(t),
        }
    }

    /// The number of parameters of a function.
    pub fn param_count(&self, func: u32) -> Option<usize> {
        let ty = *self.func_types.get(func as usize)?;
        Some(self.module.types.get(ty as usize)?.params.len())
    }

    /// The values of the parameters and locals of a live frame (0 is the
    /// outermost), in slot order.
    pub fn frame_locals(&self, frame: usize) -> Vec<Value> {
        let Some(f) = self.frames.get(frame) else {
            return Vec::new();
        };
        let params = self
            .func_types
            .get(f.func as usize)
            .and_then(|t| self.module.types.get(*t as usize))
            .map_or(0, |t| t.params.len());
        let locals = f
            .body
            .and_then(|b| self.bodies.get(b))
            .map_or(0, |b| b.locals.len());
        let end = (f.base + params + locals).min(self.stack.len());
        self.stack[f.base.min(end)..end].to_vec()
    }

    /// Starts counting calls and instructions per function (V12.7).
    pub fn enable_profile(&mut self) {
        let functions = self.func_types.len();
        self.profile = Some(Profile::new(functions));
    }

    /// Stops counting and returns what was counted; calls still open (a
    /// trap, an app waiting) are closed at the last instruction.
    pub fn take_profile(&mut self) -> Option<Profile> {
        let mut profile = self.profile.take()?;
        profile.finish();
        Some(profile)
    }

    /// The bytes this instance was decoded from (empty for `from_module`).
    pub fn module_bytes(&self) -> &[u8] {
        self.bytes
    }

    /// Whether this instance keeps its module bytes alive (`from_owned`).
    pub fn owns_bytes(&self) -> bool {
        self.owned.is_some()
    }

    /// The number of functions in the index space, imports included.
    pub fn func_count(&self) -> usize {
        self.func_types.len()
    }

    /// The length of the module's function table.
    pub fn table_len(&self) -> usize {
        self.table.len()
    }

    pub fn memory(&self) -> &Memory {
        &self.memory
    }

    pub fn memory_mut(&mut self) -> &mut Memory {
        &mut self.memory
    }

    pub fn fuel(&self) -> u64 {
        self.fuel
    }

    /// The function index and instruction index of the last executed step;
    /// after a trap this is where it happened.
    pub fn last_position(&self) -> (u32, usize) {
        self.pos
    }

    /// The frames that were live when execution stopped, outermost first.
    pub fn call_stack(&self) -> Vec<(u32, usize)> {
        self.frames.iter().map(|f| (f.func, f.ip)).collect()
    }

    pub fn globals(&self) -> &[Value] {
        &self.globals
    }

    /// The declared type of every global, in index order (V8.4): a reload
    /// may only copy values into globals with the same types.
    pub fn global_types(&self) -> Vec<(ValType, bool)> {
        self.module
            .globals
            .iter()
            .map(|g| (g.ty.ty, g.ty.mutable))
            .collect()
    }

    /// The imported functions, by module, name, parameters and results
    /// (V8.4): a reload must not rebind a preserved closure's host calls.
    pub fn import_keys(&self) -> Vec<(String, String, Vec<ValType>, Vec<ValType>)> {
        self.module
            .imports
            .iter()
            .filter_map(|i| match i.ty {
                crate::decode::ExternType::Func(t) => {
                    let ty = self.module.types.get(t as usize)?;
                    Some((
                        String::from(i.module),
                        String::from(i.name),
                        ty.params.clone(),
                        ty.results.clone(),
                    ))
                }
                _ => None,
            })
            .collect()
    }

    /// The end of the module's data segments: heap objects start here.
    pub fn data_end(&self) -> usize {
        self.data_end
    }

    /// A custom section's payload, by name (the V8.2 closure table).
    pub fn custom_section(&self, name: &str) -> Option<&[u8]> {
        self.module
            .custom
            .iter()
            .find(|section| section.name == name)
            .map(|section| section.data)
    }

    /// Replaces every global; returns false when the counts differ.
    pub fn set_globals(&mut self, values: &[Value]) -> bool {
        if values.len() != self.globals.len() {
            return false;
        }
        self.globals.clone_from_slice(values);
        true
    }

    pub fn set_fuel(&mut self, fuel: u64) {
        self.fuel = fuel;
    }

    /// The type index of an exported function.
    pub fn export_func(&self, name: &str) -> Option<u32> {
        self.module
            .exports
            .iter()
            .find(|e| e.name == name && e.kind == crate::ExternKind::Func)
            .map(|e| e.index)
    }

    /// The number of results of an exported function.
    pub fn result_count(&self, func: u32) -> Option<usize> {
        let ty = *self.func_types.get(func as usize)?;
        Some(self.module.types.get(ty as usize)?.results.len())
    }

    /// Calls an exported function.
    pub fn invoke(
        &mut self,
        host: &mut dyn Host,
        name: &str,
        args: &[Value],
    ) -> Result<Vec<Value>, Trap> {
        let func = self.export_func(name).ok_or(Trap::UnknownExport)?;
        if let Some(start) = self.start.take() {
            self.run(host, start, &[])?;
        }
        self.run(host, func, args)
    }

    fn run(&mut self, host: &mut dyn Host, func: u32, args: &[Value]) -> Result<Vec<Value>, Trap> {
        self.stack.clear();
        self.ctrl.clear();
        self.frames.clear();
        // A new invocation starts with no calls open.
        if let Some(profile) = self.profile.as_mut() {
            profile.finish();
        }
        self.push_frame(func, args)?;

        let mut fuel = self.fuel;
        let bodies = core::mem::take(&mut self.bodies);
        let result = self.execute(host, &bodies, &mut fuel);
        self.bodies = bodies;
        self.fuel = fuel;
        result
    }

    fn execute(
        &mut self,
        host: &mut dyn Host,
        bodies: &[Compiled],
        fuel: &mut u64,
    ) -> Result<Vec<Value>, Trap> {
        let mut budget = *fuel;
        let result = loop {
            if budget == 0 {
                break Err(Trap::OutOfFuel);
            }
            budget -= 1;
            let Some(frame) = self.frames.last().copied() else {
                break Ok(core::mem::take(&mut self.stack));
            };
            let Some(b) = frame.body else {
                break Err(Trap::TypeMismatch);
            };
            let body = &bodies[b];
            let ip = frame.ip;
            self.pos = (frame.func, ip);
            if let Some(profile) = self.profile.as_mut() {
                profile.step(frame.func, self.frames.len());
            }
            if let Some(debugger) = self.debugger.as_mut()
                && let Some(stop) = debugger.check(frame.func, ip, self.frames.len())
            {
                debugger.pending = Some(stop);
                budget += 1;
                break Err(Trap::Paused);
            }
            let Some(ins) = body.instrs.get(ip) else {
                break Err(Trap::Unreachable);
            };
            self.frames.last_mut().expect("frame").ip = ip + 1;
            if let Err(t) = self.step(ins, ip, body, host, bodies) {
                break Err(t);
            }
        };
        *fuel = budget;
        result
    }

    fn step(
        &mut self,
        ins: &Instr,
        ip: usize,
        body: &Compiled,
        host: &mut dyn Host,
        bodies: &[Compiled],
    ) -> Result<(), Trap> {
        match ins {
            Instr::Unreachable => return Err(Trap::Unreachable),
            Instr::Nop => {}
            Instr::Block(bt) => {
                let t = body.targets[ip];
                self.ctrl.push(Ctrl {
                    kind: Kind::Block,
                    height: self.stack.len(),
                    arity: arity(*bt),
                    ip: t.end + 1,
                });
            }
            Instr::Loop(_) => {
                self.ctrl.push(Ctrl {
                    kind: Kind::Loop,
                    height: self.stack.len(),
                    arity: 0,
                    ip: ip + 1,
                });
            }
            Instr::If(bt) => {
                let cond = pop_i32(&mut self.stack)?;
                let t = body.targets[ip];
                let frame = Ctrl {
                    kind: Kind::If,
                    height: self.stack.len(),
                    arity: arity(*bt),
                    ip: t.end + 1,
                };
                self.ctrl.push(frame);
                if cond == 0 {
                    self.ctrl.last_mut().expect("frame").ip = t.end + 1;
                    self.frames.last_mut().expect("frame").ip = match t.else_ip {
                        Some(e) => e + 1,
                        None => t.end,
                    };
                }
            }
            Instr::Else => {
                let Some(c) = self.ctrl.pop() else {
                    return Err(Trap::TypeMismatch);
                };
                self.frames.last_mut().expect("frame").ip = c.ip;
            }
            Instr::End => match self.ctrl.last() {
                Some(c) if c.kind == Kind::Func => {
                    self.do_return()?;
                }
                Some(_) => {
                    self.ctrl.pop();
                }
                None => return Err(Trap::TypeMismatch),
            },
            Instr::Br(depth) => self.branch(*depth)?,
            Instr::BrIf(depth) => {
                let cond = pop_i32(&mut self.stack)?;
                if cond != 0 {
                    self.branch(*depth)?;
                }
            }
            Instr::BrTable { labels, default } => {
                let i = pop_u32(&mut self.stack)? as usize;
                let label = labels.get(i).copied().unwrap_or(*default);
                self.branch(label)?;
            }
            Instr::Return => self.return_from_func()?,
            Instr::Call(f) => self.call(*f, host, bodies)?,
            Instr::CallIndirect { ty, table } => {
                if *table != 0 {
                    return Err(Trap::InvalidTableIndex);
                }
                let idx = pop_u32(&mut self.stack)? as usize;
                let f = self
                    .table
                    .get(idx)
                    .ok_or(Trap::InvalidTableIndex)?
                    .ok_or(Trap::UninitializedElement)?;
                if self.func_types.get(f as usize) != Some(ty) {
                    return Err(Trap::IndirectTypeMismatch);
                }
                self.call(f, host, bodies)?;
            }
            Instr::Drop => {
                self.stack.pop().ok_or(Trap::StackUnderflow)?;
            }
            Instr::Select => {
                let cond = pop_i32(&mut self.stack)?;
                let b = self.stack.pop().ok_or(Trap::StackUnderflow)?;
                let a = self.stack.pop().ok_or(Trap::StackUnderflow)?;
                self.stack.push(if cond != 0 { a } else { b });
            }
            Instr::LocalGet(i) => {
                let base = self.frames.last().ok_or(Trap::TypeMismatch)?.base;
                let v = *self
                    .stack
                    .get(base + *i as usize)
                    .ok_or(Trap::TypeMismatch)?;
                self.stack.push(v);
            }
            Instr::LocalSet(i) => {
                let base = self.frames.last().ok_or(Trap::TypeMismatch)?.base;
                let v = self.stack.pop().ok_or(Trap::StackUnderflow)?;
                let slot = self
                    .stack
                    .get_mut(base + *i as usize)
                    .ok_or(Trap::TypeMismatch)?;
                *slot = v;
            }
            Instr::LocalTee(i) => {
                let base = self.frames.last().ok_or(Trap::TypeMismatch)?.base;
                let v = *self.stack.last().ok_or(Trap::StackUnderflow)?;
                let slot = self
                    .stack
                    .get_mut(base + *i as usize)
                    .ok_or(Trap::TypeMismatch)?;
                *slot = v;
            }
            Instr::GlobalGet(i) => {
                let v = *self.globals.get(*i as usize).ok_or(Trap::TypeMismatch)?;
                self.stack.push(v);
            }
            Instr::GlobalSet(i) => {
                let v = self.stack.pop().ok_or(Trap::StackUnderflow)?;
                let slot = self
                    .globals
                    .get_mut(*i as usize)
                    .ok_or(Trap::TypeMismatch)?;
                *slot = v;
            }
            Instr::Load(op, arg) => {
                let addr = pop_u32(&mut self.stack)?;
                let v = load(&self.memory, *op, addr as usize, *arg)?;
                self.stack.push(v);
            }
            Instr::Store(op, arg) => {
                let v = self.stack.pop().ok_or(Trap::StackUnderflow)?;
                let addr = pop_u32(&mut self.stack)?;
                store(&mut self.memory, *op, addr as usize, *arg, v)?;
            }
            Instr::MemorySize => {
                self.stack.push(Value::I32(self.memory.pages() as i32));
            }
            Instr::MemoryGrow => {
                let delta = pop_u32(&mut self.stack)?;
                self.stack.push(Value::I32(self.memory.grow(delta)));
            }
            Instr::MemoryCopy => {
                let len = pop_u32(&mut self.stack)? as usize;
                let src = pop_u32(&mut self.stack)? as usize;
                let dst = pop_u32(&mut self.stack)? as usize;
                let end_src = src.checked_add(len).ok_or(Trap::OutOfBounds)?;
                let end_dst = dst.checked_add(len).ok_or(Trap::OutOfBounds)?;
                if end_src > self.memory.len() || end_dst > self.memory.len() {
                    return Err(Trap::OutOfBounds);
                }
                self.memory.bytes.copy_within(src..end_src, dst);
            }
            Instr::MemoryFill => {
                let len = pop_u32(&mut self.stack)? as usize;
                let val = pop_i32(&mut self.stack)? as u8;
                let dst = pop_u32(&mut self.stack)? as usize;
                let end = dst.checked_add(len).ok_or(Trap::OutOfBounds)?;
                let slice = self
                    .memory
                    .bytes
                    .get_mut(dst..end)
                    .ok_or(Trap::OutOfBounds)?;
                slice.fill(val);
            }
            Instr::I32Const(v) => self.stack.push(Value::I32(*v)),
            Instr::I64Const(v) => self.stack.push(Value::I64(*v)),
            Instr::F32Const(bits) => self.stack.push(Value::F32(*bits)),
            Instr::F64Const(bits) => self.stack.push(Value::F64(*bits)),
            Instr::Num(op) => num(op.raw(), &mut self.stack)?,
            Instr::TruncSat(op) => trunc_sat(*op, &mut self.stack)?,
        }
        Ok(())
    }

    fn branch(&mut self, depth: u32) -> Result<(), Trap> {
        let idx = self
            .ctrl
            .len()
            .checked_sub(1 + depth as usize)
            .ok_or(Trap::TypeMismatch)?;
        let c = self.ctrl[idx];
        let vals = self.split_values(c.arity)?;
        self.stack.truncate(c.height);
        match c.kind {
            Kind::Func => {
                self.ctrl.truncate(idx);
                self.frames.pop();
            }
            Kind::Loop => {
                self.ctrl.truncate(idx + 1);
                self.frames.last_mut().expect("frame").ip = c.ip;
            }
            Kind::Block | Kind::If => {
                self.ctrl.truncate(idx);
                self.frames.last_mut().expect("frame").ip = c.ip;
            }
        }
        self.stack.extend(vals);
        Ok(())
    }

    fn split_values(&mut self, n: usize) -> Result<Vec<Value>, Trap> {
        if self.stack.len() < n {
            return Err(Trap::StackUnderflow);
        }
        Ok(self.stack.split_off(self.stack.len() - n))
    }

    /// `return` leaves the whole function, not just the innermost block.
    fn return_from_func(&mut self) -> Result<(), Trap> {
        let idx = self
            .ctrl
            .iter()
            .rposition(|c| c.kind == Kind::Func)
            .ok_or(Trap::TypeMismatch)?;
        let c = self.ctrl[idx];
        let vals = self.split_values(c.arity)?;
        self.stack.truncate(c.height);
        self.ctrl.truncate(idx);
        self.frames.pop();
        self.stack.extend(vals);
        Ok(())
    }

    fn do_return(&mut self) -> Result<(), Trap> {
        let c = self.ctrl.pop().ok_or(Trap::TypeMismatch)?;
        let vals = self.split_values(c.arity)?;
        self.stack.truncate(c.height);
        self.stack.extend(vals);
        self.frames.pop();
        Ok(())
    }

    fn push_frame(&mut self, func: u32, args: &[Value]) -> Result<(), Trap> {
        if self.frames.len() >= MAX_FRAMES {
            return Err(Trap::CallStackExhausted);
        }
        let (nparams, nresults) = {
            let ty = self.func_type(func)?;
            (ty.params.len(), ty.results.len())
        };
        if nparams != args.len() {
            return Err(Trap::TypeMismatch);
        }
        if func < self.imported as u32 {
            return Err(Trap::TypeMismatch);
        }
        let defined = (func - self.imported as u32) as usize;
        let base = self.stack.len();
        self.stack.extend_from_slice(args);
        for t in &self.bodies[defined].locals {
            self.stack.push(zero(*t));
        }
        self.frames.push(Frame {
            func,
            body: Some(defined),
            ip: 0,
            base,
        });
        self.ctrl.push(Ctrl {
            kind: Kind::Func,
            height: base,
            arity: nresults,
            ip: 0,
        });
        Ok(())
    }

    fn call(&mut self, func: u32, host: &mut dyn Host, bodies: &[Compiled]) -> Result<(), Trap> {
        let ty = self.func_type(func)?;
        let nparams = ty.params.len();
        let nresults = ty.results.len();
        if func < self.imported as u32 {
            if self.stack.len() < nparams {
                return Err(Trap::StackUnderflow);
            }
            let args = self.split_values(nparams)?;
            let imp = &self.module.imports[func as usize];
            let results = host.call(imp.module, imp.name, &args, &mut self.memory)?;
            if results.len() != nresults {
                return Err(Trap::TypeMismatch);
            }
            self.stack.extend(results);
            return Ok(());
        }
        if self.frames.len() >= MAX_FRAMES {
            return Err(Trap::CallStackExhausted);
        }
        if self.stack.len() < nparams {
            return Err(Trap::StackUnderflow);
        }
        let defined = (func - self.imported as u32) as usize;
        let base = self.stack.len() - nparams;
        for t in &bodies[defined].locals {
            self.stack.push(zero(*t));
        }
        self.frames.push(Frame {
            func,
            body: Some(defined),
            ip: 0,
            base,
        });
        self.ctrl.push(Ctrl {
            kind: Kind::Func,
            height: base,
            arity: nresults,
            ip: 0,
        });
        Ok(())
    }

    fn func_type(&self, func: u32) -> Result<&crate::FuncType, Trap> {
        let ty = *self
            .func_types
            .get(func as usize)
            .ok_or(Trap::TypeMismatch)?;
        self.module.types.get(ty as usize).ok_or(Trap::TypeMismatch)
    }
}

fn arity(bt: BlockType) -> usize {
    match bt {
        BlockType::Empty => 0,
        BlockType::Value(_) => 1,
    }
}

fn const_eval(instrs: &[Instr], globals: &[Value]) -> Result<Value, Trap> {
    let mut out = None;
    for ins in instrs {
        match ins {
            Instr::I32Const(v) => out = Some(Value::I32(*v)),
            Instr::I64Const(v) => out = Some(Value::I64(*v)),
            Instr::F32Const(bits) => out = Some(Value::F32(*bits)),
            Instr::F64Const(bits) => out = Some(Value::F64(*bits)),
            Instr::GlobalGet(i) => {
                out = Some(*globals.get(*i as usize).ok_or(Trap::TypeMismatch)?);
            }
            Instr::End => break,
            _ => return Err(Trap::TypeMismatch),
        }
    }
    out.ok_or(Trap::TypeMismatch)
}

fn pop(stack: &mut Vec<Value>) -> Result<Value, Trap> {
    stack.pop().ok_or(Trap::StackUnderflow)
}

fn pop_i32(stack: &mut Vec<Value>) -> Result<i32, Trap> {
    match pop(stack)? {
        Value::I32(v) => Ok(v),
        _ => Err(Trap::TypeMismatch),
    }
}

fn pop_u32(stack: &mut Vec<Value>) -> Result<u32, Trap> {
    Ok(pop_i32(stack)? as u32)
}

fn pop_i64(stack: &mut Vec<Value>) -> Result<i64, Trap> {
    match pop(stack)? {
        Value::I64(v) => Ok(v),
        _ => Err(Trap::TypeMismatch),
    }
}

fn pop_f32(stack: &mut Vec<Value>) -> Result<f32, Trap> {
    match pop(stack)? {
        Value::F32(bits) => Ok(f32::from_bits(bits)),
        _ => Err(Trap::TypeMismatch),
    }
}

fn pop_f64(stack: &mut Vec<Value>) -> Result<f64, Trap> {
    match pop(stack)? {
        Value::F64(bits) => Ok(f64::from_bits(bits)),
        _ => Err(Trap::TypeMismatch),
    }
}

fn cmp_i32(stack: &mut Vec<Value>, f: impl Fn(i32, i32) -> bool) -> Result<(), Trap> {
    let b = pop_i32(stack)?;
    let a = pop_i32(stack)?;
    stack.push(Value::I32(i32::from(f(a, b))));
    Ok(())
}

fn cmp_u32(stack: &mut Vec<Value>, f: impl Fn(u32, u32) -> bool) -> Result<(), Trap> {
    let b = pop_u32(stack)?;
    let a = pop_u32(stack)?;
    stack.push(Value::I32(i32::from(f(a, b))));
    Ok(())
}

fn cmp_i64(stack: &mut Vec<Value>, f: impl Fn(i64, i64) -> bool) -> Result<(), Trap> {
    let b = pop_i64(stack)?;
    let a = pop_i64(stack)?;
    stack.push(Value::I32(i32::from(f(a, b))));
    Ok(())
}

fn cmp_u64(stack: &mut Vec<Value>, f: impl Fn(u64, u64) -> bool) -> Result<(), Trap> {
    let b = pop_i64(stack)? as u64;
    let a = pop_i64(stack)? as u64;
    stack.push(Value::I32(i32::from(f(a, b))));
    Ok(())
}

fn cmp_f32(stack: &mut Vec<Value>, f: impl Fn(f32, f32) -> bool) -> Result<(), Trap> {
    let b = pop_f32(stack)?;
    let a = pop_f32(stack)?;
    stack.push(Value::I32(i32::from(f(a, b))));
    Ok(())
}

fn cmp_f64(stack: &mut Vec<Value>, f: impl Fn(f64, f64) -> bool) -> Result<(), Trap> {
    let b = pop_f64(stack)?;
    let a = pop_f64(stack)?;
    stack.push(Value::I32(i32::from(f(a, b))));
    Ok(())
}

fn bin_i32(stack: &mut Vec<Value>, f: impl Fn(i32, i32) -> i32) -> Result<(), Trap> {
    let b = pop_i32(stack)?;
    let a = pop_i32(stack)?;
    stack.push(Value::I32(f(a, b)));
    Ok(())
}

fn bin_i64(stack: &mut Vec<Value>, f: impl Fn(i64, i64) -> i64) -> Result<(), Trap> {
    let b = pop_i64(stack)?;
    let a = pop_i64(stack)?;
    stack.push(Value::I64(f(a, b)));
    Ok(())
}

fn bin_f32(stack: &mut Vec<Value>, f: impl Fn(f32, f32) -> f32) -> Result<(), Trap> {
    let b = pop_f32(stack)?;
    let a = pop_f32(stack)?;
    stack.push(Value::f32(f(a, b)));
    Ok(())
}

fn bin_f64(stack: &mut Vec<Value>, f: impl Fn(f64, f64) -> f64) -> Result<(), Trap> {
    let b = pop_f64(stack)?;
    let a = pop_f64(stack)?;
    stack.push(Value::f64(f(a, b)));
    Ok(())
}

fn un_i32(stack: &mut Vec<Value>, f: impl Fn(i32) -> i32) -> Result<(), Trap> {
    let a = pop_i32(stack)?;
    stack.push(Value::I32(f(a)));
    Ok(())
}

fn un_i64(stack: &mut Vec<Value>, f: impl Fn(i64) -> i64) -> Result<(), Trap> {
    let a = pop_i64(stack)?;
    stack.push(Value::I64(f(a)));
    Ok(())
}

fn un_f32(stack: &mut Vec<Value>, f: impl Fn(f32) -> f32) -> Result<(), Trap> {
    let a = pop_f32(stack)?;
    stack.push(Value::f32(f(a)));
    Ok(())
}

fn un_f64(stack: &mut Vec<Value>, f: impl Fn(f64) -> f64) -> Result<(), Trap> {
    let a = pop_f64(stack)?;
    stack.push(Value::f64(f(a)));
    Ok(())
}

/// WebAssembly's `min`: NaN wins, and -0 is smaller than +0.
fn f32_min(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else if a < b {
        a
    } else {
        b
    }
}

fn f32_max(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() && b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else if a > b {
        a
    } else {
        b
    }
}

fn f64_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else if a < b {
        a
    } else {
        b
    }
}

fn f64_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() && b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else if a > b {
        a
    } else {
        b
    }
}

/// `core` has no `floor`/`ceil`/`sqrt` for floats (they are `std`), so the
/// engine brings its own: truncation by integer casts, rounding from the
/// fraction, and an exact integer square root.
fn trunc_impl(v: f64) -> f64 {
    if !v.is_finite() || v.abs() >= 4_503_599_627_370_496.0 {
        return v;
    }
    let t = (v as i64) as f64;
    if t == 0.0 {
        // Truncating a small negative number gives negative zero.
        f64::from_bits(v.to_bits() & (1u64 << 63))
    } else {
        t
    }
}

fn floor_impl(v: f64) -> f64 {
    let t = trunc_impl(v);
    if t > v { t - 1.0 } else { t }
}

fn ceil_impl(v: f64) -> f64 {
    let t = trunc_impl(v);
    if t < v { t + 1.0 } else { t }
}

fn nearest_impl(v: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    let negative = v.is_sign_negative();
    let a = if negative { -v } else { v };
    let t = trunc_impl(a);
    let frac = a - t;
    let r = if frac > 0.5 {
        t + 1.0
    } else if frac < 0.5 {
        t
    } else if (t as i64) % 2 != 0 {
        t + 1.0
    } else {
        t
    };
    if negative { -r } else { r }
}

/// The integer square root, exactly, by the digit-by-digit method.
fn isqrt(n: u128) -> u128 {
    let mut x = n;
    let mut r = 0u128;
    let mut bit = 1u128 << 126;
    while bit > n {
        bit >>= 2;
    }
    while bit != 0 {
        if x >= r + bit {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    r
}

/// The square root rounded to nearest even: the significand is scaled up by
/// 2^60, its integer root is exact to 57 bits, and one rounding step gives the
/// 53 bits of the result (Newton's method missed the last bit on some inputs).
fn sqrt_impl(v: f64) -> f64 {
    if v.is_nan() {
        return v;
    }
    if v == 0.0 {
        return v;
    }
    // `-inf` and every negative number have no real root.
    if v < 0.0 {
        return f64::NAN;
    }
    if v.is_infinite() {
        return v;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i64;
    let mut m = bits & ((1u64 << 52) - 1);
    let mut e = if exp == 0 {
        -1074
    } else {
        m |= 1u64 << 52;
        exp - 1075
    };
    if e % 2 != 0 {
        m <<= 1;
        e -= 1;
    }
    // Scale the significand so that its integer root has at least 53 bits,
    // keeping the total inside 128 bits (the shift is even, so the exponent
    // stays whole).
    let bm = (64 - m.leading_zeros()) as i64;
    let mut scale = 126 - bm;
    if scale % 2 != 0 {
        scale -= 1;
    }
    let n = (m as u128) << scale as u32;
    let s = isqrt(n);
    let bs = (128 - s.leading_zeros()) as i64;
    let mut shift = bs - 53;
    let mut keep = (s >> shift) as u64;
    let rem = s & ((1u128 << shift) - 1);
    let half = 1u128 << (shift - 1);
    if rem > half || (rem == half && (s * s != n || keep & 1 == 1)) {
        keep += 1;
    }
    if keep >> 53 != 0 {
        keep >>= 1;
        shift += 1;
    }
    let unbiased = 52 + shift + (e - scale) / 2;
    let field = (unbiased + 1023) as u64;
    f64::from_bits((field << 52) | (keep & ((1u64 << 52) - 1)))
}

fn trunc_i32_s(v: f64) -> Result<i32, Trap> {
    if v.is_nan() {
        return Err(Trap::InvalidConversion);
    }
    let t = trunc_impl(v);
    if !(-2_147_483_648.0..2_147_483_648.0).contains(&t) {
        return Err(Trap::IntegerOverflow);
    }
    Ok(t as i32)
}

fn trunc_i32_u(v: f64) -> Result<u32, Trap> {
    if v.is_nan() {
        return Err(Trap::InvalidConversion);
    }
    let t = trunc_impl(v);
    if !(0.0..4_294_967_296.0).contains(&t) {
        return Err(Trap::IntegerOverflow);
    }
    Ok(t as u32)
}

fn trunc_i64_s(v: f64) -> Result<i64, Trap> {
    if v.is_nan() {
        return Err(Trap::InvalidConversion);
    }
    let t = trunc_impl(v);
    if !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&t) {
        return Err(Trap::IntegerOverflow);
    }
    Ok(t as i64)
}

fn trunc_i64_u(v: f64) -> Result<u64, Trap> {
    if v.is_nan() {
        return Err(Trap::InvalidConversion);
    }
    let t = trunc_impl(v);
    if !(0.0..18_446_744_073_709_551_616.0).contains(&t) {
        return Err(Trap::IntegerOverflow);
    }
    Ok(t as u64)
}

fn trunc_sat_i32_s(v: f64) -> i32 {
    if v.is_nan() {
        0
    } else if v <= -2_147_483_648.0 {
        i32::MIN
    } else if v >= 2_147_483_647.0 {
        i32::MAX
    } else {
        v as i32
    }
}

fn trunc_sat_i32_u(v: f64) -> u32 {
    if v.is_nan() || v <= 0.0 {
        0
    } else if v >= 4_294_967_295.0 {
        u32::MAX
    } else {
        v as u32
    }
}

fn trunc_sat_i64_s(v: f64) -> i64 {
    if v.is_nan() {
        0
    } else if v <= -9_223_372_036_854_775_808.0 {
        i64::MIN
    } else if v >= 9_223_372_036_854_775_808.0 {
        i64::MAX
    } else {
        v as i64
    }
}

fn trunc_sat_i64_u(v: f64) -> u64 {
    if v.is_nan() || v <= 0.0 {
        0
    } else if v >= 18_446_744_073_709_551_616.0 {
        u64::MAX
    } else {
        v as u64
    }
}

fn trunc_sat(op: u32, stack: &mut Vec<Value>) -> Result<(), Trap> {
    match op {
        0 => {
            let v = pop_f32(stack)? as f64;
            stack.push(Value::I32(trunc_sat_i32_s(v)));
        }
        1 => {
            let v = pop_f32(stack)? as f64;
            stack.push(Value::I32(trunc_sat_i32_u(v) as i32));
        }
        2 => {
            let v = pop_f64(stack)?;
            stack.push(Value::I32(trunc_sat_i32_s(v)));
        }
        3 => {
            let v = pop_f64(stack)?;
            stack.push(Value::I32(trunc_sat_i32_u(v) as i32));
        }
        4 => {
            let v = pop_f32(stack)? as f64;
            stack.push(Value::I64(trunc_sat_i64_s(v)));
        }
        5 => {
            let v = pop_f32(stack)? as f64;
            stack.push(Value::I64(trunc_sat_i64_u(v) as i64));
        }
        6 => {
            let v = pop_f64(stack)?;
            stack.push(Value::I64(trunc_sat_i64_s(v)));
        }
        7 => {
            let v = pop_f64(stack)?;
            stack.push(Value::I64(trunc_sat_i64_u(v) as i64));
        }
        _ => return Err(Trap::TypeMismatch),
    }
    Ok(())
}

/// One numeric instruction (0x45–0xC4).
fn num(op: u8, stack: &mut Vec<Value>) -> Result<(), Trap> {
    match op {
        0x45 => {
            let a = pop_i32(stack)?;
            stack.push(Value::I32(i32::from(a == 0)));
        }
        0x46 => cmp_i32(stack, |a, b| a == b)?,
        0x47 => cmp_i32(stack, |a, b| a != b)?,
        0x48 => cmp_i32(stack, |a, b| a < b)?,
        0x49 => cmp_u32(stack, |a, b| a < b)?,
        0x4a => cmp_i32(stack, |a, b| a > b)?,
        0x4b => cmp_u32(stack, |a, b| a > b)?,
        0x4c => cmp_i32(stack, |a, b| a <= b)?,
        0x4d => cmp_u32(stack, |a, b| a <= b)?,
        0x4e => cmp_i32(stack, |a, b| a >= b)?,
        0x4f => cmp_u32(stack, |a, b| a >= b)?,
        0x50 => {
            let a = pop_i64(stack)?;
            stack.push(Value::I32(i32::from(a == 0)));
        }
        0x51 => cmp_i64(stack, |a, b| a == b)?,
        0x52 => cmp_i64(stack, |a, b| a != b)?,
        0x53 => cmp_i64(stack, |a, b| a < b)?,
        0x54 => cmp_u64(stack, |a, b| a < b)?,
        0x55 => cmp_i64(stack, |a, b| a > b)?,
        0x56 => cmp_u64(stack, |a, b| a > b)?,
        0x57 => cmp_i64(stack, |a, b| a <= b)?,
        0x58 => cmp_u64(stack, |a, b| a <= b)?,
        0x59 => cmp_i64(stack, |a, b| a >= b)?,
        0x5a => cmp_u64(stack, |a, b| a >= b)?,
        0x5b => cmp_f32(stack, |a, b| a == b)?,
        0x5c => cmp_f32(stack, |a, b| a != b)?,
        0x5d => cmp_f32(stack, |a, b| a < b)?,
        0x5e => cmp_f32(stack, |a, b| a > b)?,
        0x5f => cmp_f32(stack, |a, b| a <= b)?,
        0x60 => cmp_f32(stack, |a, b| a >= b)?,
        0x61 => cmp_f64(stack, |a, b| a == b)?,
        0x62 => cmp_f64(stack, |a, b| a != b)?,
        0x63 => cmp_f64(stack, |a, b| a < b)?,
        0x64 => cmp_f64(stack, |a, b| a > b)?,
        0x65 => cmp_f64(stack, |a, b| a <= b)?,
        0x66 => cmp_f64(stack, |a, b| a >= b)?,
        0x67 => un_i32(stack, |a| a.leading_zeros() as i32)?,
        0x68 => un_i32(stack, |a| a.trailing_zeros() as i32)?,
        0x69 => un_i32(stack, |a| a.count_ones() as i32)?,
        0x6a => bin_i32(stack, i32::wrapping_add)?,
        0x6b => bin_i32(stack, i32::wrapping_sub)?,
        0x6c => bin_i32(stack, i32::wrapping_mul)?,
        0x6d => {
            let b = pop_i32(stack)?;
            let a = pop_i32(stack)?;
            if b == 0 {
                return Err(Trap::DivideByZero);
            }
            if a == i32::MIN && b == -1 {
                return Err(Trap::IntegerOverflow);
            }
            stack.push(Value::I32(a.wrapping_div(b)));
        }
        0x6e => {
            let b = pop_u32(stack)?;
            let a = pop_u32(stack)?;
            if b == 0 {
                return Err(Trap::DivideByZero);
            }
            stack.push(Value::I32((a / b) as i32));
        }
        0x6f => {
            let b = pop_i32(stack)?;
            let a = pop_i32(stack)?;
            if b == 0 {
                return Err(Trap::DivideByZero);
            }
            stack.push(Value::I32(a.wrapping_rem(b)));
        }
        0x70 => {
            let b = pop_u32(stack)?;
            let a = pop_u32(stack)?;
            if b == 0 {
                return Err(Trap::DivideByZero);
            }
            stack.push(Value::I32((a % b) as i32));
        }
        0x71 => bin_i32(stack, |a, b| a & b)?,
        0x72 => bin_i32(stack, |a, b| a | b)?,
        0x73 => bin_i32(stack, |a, b| a ^ b)?,
        0x74 => bin_i32(stack, |a, b| a.wrapping_shl(b as u32 & 31))?,
        0x75 => bin_i32(stack, |a, b| a.wrapping_shr(b as u32 & 31))?,
        0x76 => bin_i32(stack, |a, b| ((a as u32) >> (b as u32 & 31)) as i32)?,
        0x77 => bin_i32(stack, |a, b| a.rotate_left(b as u32 & 31))?,
        0x78 => bin_i32(stack, |a, b| a.rotate_right(b as u32 & 31))?,
        0x79 => un_i64(stack, |a| a.leading_zeros() as i64)?,
        0x7a => un_i64(stack, |a| a.trailing_zeros() as i64)?,
        0x7b => un_i64(stack, |a| a.count_ones() as i64)?,
        0x7c => bin_i64(stack, i64::wrapping_add)?,
        0x7d => bin_i64(stack, i64::wrapping_sub)?,
        0x7e => bin_i64(stack, i64::wrapping_mul)?,
        0x7f => {
            let b = pop_i64(stack)?;
            let a = pop_i64(stack)?;
            if b == 0 {
                return Err(Trap::DivideByZero);
            }
            if a == i64::MIN && b == -1 {
                return Err(Trap::IntegerOverflow);
            }
            stack.push(Value::I64(a.wrapping_div(b)));
        }
        0x80 => {
            let b = pop_i64(stack)? as u64;
            let a = pop_i64(stack)? as u64;
            if b == 0 {
                return Err(Trap::DivideByZero);
            }
            stack.push(Value::I64((a / b) as i64));
        }
        0x81 => {
            let b = pop_i64(stack)?;
            let a = pop_i64(stack)?;
            if b == 0 {
                return Err(Trap::DivideByZero);
            }
            stack.push(Value::I64(a.wrapping_rem(b)));
        }
        0x82 => {
            let b = pop_i64(stack)? as u64;
            let a = pop_i64(stack)? as u64;
            if b == 0 {
                return Err(Trap::DivideByZero);
            }
            stack.push(Value::I64((a % b) as i64));
        }
        0x83 => bin_i64(stack, |a, b| a & b)?,
        0x84 => bin_i64(stack, |a, b| a | b)?,
        0x85 => bin_i64(stack, |a, b| a ^ b)?,
        0x86 => bin_i64(stack, |a, b| a.wrapping_shl(b as u32 & 63))?,
        0x87 => bin_i64(stack, |a, b| a.wrapping_shr(b as u32 & 63))?,
        0x88 => bin_i64(stack, |a, b| ((a as u64) >> (b as u32 & 63)) as i64)?,
        0x89 => bin_i64(stack, |a, b| a.rotate_left(b as u32 & 63))?,
        0x8a => bin_i64(stack, |a, b| a.rotate_right(b as u32 & 63))?,
        0x8b => un_f32(stack, f32::abs)?,
        0x8c => un_f32(stack, |a| -a)?,
        0x8d => un_f32(stack, |a| ceil_impl(a as f64) as f32)?,
        0x8e => un_f32(stack, |a| floor_impl(a as f64) as f32)?,
        0x8f => un_f32(stack, |a| trunc_impl(a as f64) as f32)?,
        0x90 => un_f32(stack, |a| nearest_impl(a as f64) as f32)?,
        0x91 => un_f32(stack, |a| sqrt_impl(a as f64) as f32)?,
        0x92 => bin_f32(stack, |a, b| a + b)?,
        0x93 => bin_f32(stack, |a, b| a - b)?,
        0x94 => bin_f32(stack, |a, b| a * b)?,
        0x95 => bin_f32(stack, |a, b| a / b)?,
        0x96 => bin_f32(stack, f32_min)?,
        0x97 => bin_f32(stack, f32_max)?,
        0x98 => bin_f32(stack, |a, b| {
            f32::from_bits((a.to_bits() & 0x7fff_ffff) | (b.to_bits() & 0x8000_0000))
        })?,
        0x99 => un_f64(stack, f64::abs)?,
        0x9a => un_f64(stack, |a| -a)?,
        0x9b => un_f64(stack, ceil_impl)?,
        0x9c => un_f64(stack, floor_impl)?,
        0x9d => un_f64(stack, trunc_impl)?,
        0x9e => un_f64(stack, nearest_impl)?,
        0x9f => un_f64(stack, sqrt_impl)?,
        0xa0 => bin_f64(stack, |a, b| a + b)?,
        0xa1 => bin_f64(stack, |a, b| a - b)?,
        0xa2 => bin_f64(stack, |a, b| a * b)?,
        0xa3 => bin_f64(stack, |a, b| a / b)?,
        0xa4 => bin_f64(stack, f64_min)?,
        0xa5 => bin_f64(stack, f64_max)?,
        0xa6 => bin_f64(stack, |a, b| {
            f64::from_bits(
                (a.to_bits() & 0x7fff_ffff_ffff_ffff) | (b.to_bits() & 0x8000_0000_0000_0000),
            )
        })?,
        0xa7 => {
            let a = pop_i64(stack)?;
            stack.push(Value::I32(a as i32));
        }
        0xa8 => {
            let v = pop_f32(stack)? as f64;
            stack.push(Value::I32(trunc_i32_s(v)?));
        }
        0xa9 => {
            let v = pop_f32(stack)? as f64;
            stack.push(Value::I32(trunc_i32_u(v)? as i32));
        }
        0xaa => {
            let v = pop_f64(stack)?;
            stack.push(Value::I32(trunc_i32_s(v)?));
        }
        0xab => {
            let v = pop_f64(stack)?;
            stack.push(Value::I32(trunc_i32_u(v)? as i32));
        }
        0xac => {
            let a = pop_i32(stack)?;
            stack.push(Value::I64(a as i64));
        }
        0xad => {
            let a = pop_u32(stack)?;
            stack.push(Value::I64(a as i64));
        }
        0xae => {
            let v = pop_f32(stack)? as f64;
            stack.push(Value::I64(trunc_i64_s(v)?));
        }
        0xaf => {
            let v = pop_f32(stack)? as f64;
            stack.push(Value::I64(trunc_i64_u(v)? as i64));
        }
        0xb0 => {
            let v = pop_f64(stack)?;
            stack.push(Value::I64(trunc_i64_s(v)?));
        }
        0xb1 => {
            let v = pop_f64(stack)?;
            stack.push(Value::I64(trunc_i64_u(v)? as i64));
        }
        0xb2 => {
            let a = pop_i32(stack)?;
            stack.push(Value::f32(a as f32));
        }
        0xb3 => {
            let a = pop_u32(stack)?;
            stack.push(Value::f32(a as f32));
        }
        0xb4 => {
            let a = pop_i64(stack)?;
            stack.push(Value::f32(a as f32));
        }
        0xb5 => {
            let a = pop_i64(stack)? as u64;
            stack.push(Value::f32(a as f32));
        }
        0xb6 => {
            let a = pop_f64(stack)?;
            stack.push(Value::f32(a as f32));
        }
        0xb7 => {
            let a = pop_i32(stack)?;
            stack.push(Value::f64(a as f64));
        }
        0xb8 => {
            let a = pop_u32(stack)?;
            stack.push(Value::f64(a as f64));
        }
        0xb9 => {
            let a = pop_i64(stack)?;
            stack.push(Value::f64(a as f64));
        }
        0xba => {
            let a = pop_i64(stack)? as u64;
            stack.push(Value::f64(a as f64));
        }
        0xbb => {
            let a = pop_f32(stack)?;
            stack.push(Value::f64(a as f64));
        }
        0xbc => {
            let a = pop_f32(stack)?;
            stack.push(Value::I32(a.to_bits() as i32));
        }
        0xbd => {
            let a = pop_f64(stack)?;
            stack.push(Value::I64(a.to_bits() as i64));
        }
        0xbe => {
            let a = pop_i32(stack)?;
            stack.push(Value::F32(a as u32));
        }
        0xbf => {
            let a = pop_i64(stack)?;
            stack.push(Value::F64(a as u64));
        }
        0xc0 => {
            let a = pop_i32(stack)?;
            stack.push(Value::I32(a as i8 as i32));
        }
        0xc1 => {
            let a = pop_i32(stack)?;
            stack.push(Value::I32(a as i16 as i32));
        }
        0xc2 => {
            let a = pop_i64(stack)?;
            stack.push(Value::I64(a as i8 as i64));
        }
        0xc3 => {
            let a = pop_i64(stack)?;
            stack.push(Value::I64(a as i16 as i64));
        }
        0xc4 => {
            let a = pop_i64(stack)?;
            stack.push(Value::I64(a as i32 as i64));
        }
        _ => return Err(Trap::TypeMismatch),
    }
    Ok(())
}

fn load(memory: &Memory, op: LoadOp, addr: usize, arg: MemArg) -> Result<Value, Trap> {
    let ea = addr
        .checked_add(arg.offset as usize)
        .ok_or(Trap::OutOfBounds)?;
    let v = match op {
        LoadOp::I32 => {
            let b = memory.read_le(ea, 4)?;
            Value::I32(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        LoadOp::I64 => {
            let b = memory.read_le(ea, 8)?;
            Value::I64(i64::from_le_bytes([
                b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
            ]))
        }
        LoadOp::F32 => {
            let b = memory.read_le(ea, 4)?;
            Value::F32(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        LoadOp::F64 => {
            let b = memory.read_le(ea, 8)?;
            Value::F64(u64::from_le_bytes([
                b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
            ]))
        }
        LoadOp::I32S8 => Value::I32(memory.read_u8(ea)? as i8 as i32),
        LoadOp::I32U8 => Value::I32(memory.read_u8(ea)? as i32),
        LoadOp::I32S16 => {
            let b = memory.read_le(ea, 2)?;
            Value::I32(i16::from_le_bytes([b[0], b[1]]) as i32)
        }
        LoadOp::I32U16 => {
            let b = memory.read_le(ea, 2)?;
            Value::I32(u16::from_le_bytes([b[0], b[1]]) as i32)
        }
        LoadOp::I64S8 => Value::I64(memory.read_u8(ea)? as i8 as i64),
        LoadOp::I64U8 => Value::I64(memory.read_u8(ea)? as i64),
        LoadOp::I64S16 => {
            let b = memory.read_le(ea, 2)?;
            Value::I64(i16::from_le_bytes([b[0], b[1]]) as i64)
        }
        LoadOp::I64U16 => {
            let b = memory.read_le(ea, 2)?;
            Value::I64(u16::from_le_bytes([b[0], b[1]]) as i64)
        }
        LoadOp::I64S32 => {
            let b = memory.read_le(ea, 4)?;
            Value::I64(i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as i64)
        }
        LoadOp::I64U32 => {
            let b = memory.read_le(ea, 4)?;
            Value::I64(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as i64)
        }
    };
    Ok(v)
}

fn store(memory: &mut Memory, op: StoreOp, addr: usize, arg: MemArg, v: Value) -> Result<(), Trap> {
    let ea = addr
        .checked_add(arg.offset as usize)
        .ok_or(Trap::OutOfBounds)?;
    match op {
        StoreOp::I32 => memory.store(ea, &v.as_i32().ok_or(Trap::TypeMismatch)?.to_le_bytes())?,
        StoreOp::I64 => memory.store(ea, &v.as_i64().ok_or(Trap::TypeMismatch)?.to_le_bytes())?,
        StoreOp::F32 => {
            let bits = match v {
                Value::F32(b) => b,
                _ => return Err(Trap::TypeMismatch),
            };
            memory.store(ea, &bits.to_le_bytes())?
        }
        StoreOp::F64 => {
            let bits = match v {
                Value::F64(b) => b,
                _ => return Err(Trap::TypeMismatch),
            };
            memory.store(ea, &bits.to_le_bytes())?
        }
        StoreOp::I32_8 => memory.store(ea, &[(v.as_i32().ok_or(Trap::TypeMismatch)? as u8)])?,
        StoreOp::I32_16 => memory.store(
            ea,
            &(v.as_i32().ok_or(Trap::TypeMismatch)? as u16).to_le_bytes(),
        )?,
        StoreOp::I64_8 => memory.store(ea, &[(v.as_i64().ok_or(Trap::TypeMismatch)? as u8)])?,
        StoreOp::I64_16 => memory.store(
            ea,
            &(v.as_i64().ok_or(Trap::TypeMismatch)? as u16).to_le_bytes(),
        )?,
        StoreOp::I64_32 => memory.store(
            ea,
            &(v.as_i64().ok_or(Trap::TypeMismatch)? as u32).to_le_bytes(),
        )?,
    }
    Ok(())
}

impl core::fmt::Display for Value {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Value::I32(v) => write!(f, "{v}"),
            Value::I64(v) => write!(f, "{v}"),
            Value::F32(bits) => write!(f, "{}", f32::from_bits(bits)),
            Value::F64(bits) => write!(f, "{}", f64::from_bits(bits)),
        }
    }
}

/// A convenient host that refuses everything, for modules without imports.
pub struct NoHost;

impl Host for NoHost {
    fn call(
        &mut self,
        _module: &str,
        _name: &str,
        _args: &[Value],
        _memory: &mut Memory,
    ) -> Result<Vec<Value>, Trap> {
        Err(Trap::UnsupportedImport)
    }
}

/// A string the tests compare: the first `len` bytes of memory at `ptr`.
pub fn read_str(memory: &Memory, ptr: u32, len: u32) -> Result<String, Trap> {
    let bytes = memory.read(ptr as usize, len as usize)?;
    core::str::from_utf8(bytes)
        .map(String::from)
        .map_err(|_| Trap::TypeMismatch)
}
