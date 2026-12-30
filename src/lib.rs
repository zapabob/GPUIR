//! Typed expression blocks shared by C, Rust and rustc textual MIR.
mod flow;
mod mir;
pub use flow::Program;
pub use mir::lower_mir;
mod parse;
pub use parse::{lower, lower_program, Language};

/// Arithmetic policy is part of the program, independent of host build flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// Reduce every result modulo 2^32.
    Wrap,
    /// Report the first overflowing operation.
    Check,
}

/// Input, validation and evaluation failures.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Invalid operand, branch condition or return type.
    Type,
    /// Unsupported MIR at a one-based line number.
    Mir(usize),
    /// Unexpected token at a zero-based byte offset.
    Syntax(usize),
    /// Source length, nesting depth or instruction budget exceeded.
    Limit,
    /// The instruction columns have unequal lengths.
    Shape,
    /// Invalid operand or return ID at this instruction index.
    Reference(usize),
    /// Unsigned arithmetic overflowed at this instruction index.
    Overflow(usize),
}

/// Scalar types carried by SSA values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    /// Unsigned 32-bit integer.
    U32,
    /// Predicate used by a branch.
    Bool,
}

/// IDs 0 and 1 denote the u32 parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Op {
    /// Immediate in lhs, zero in rhs.
    Const = 0,
    /// Unsigned addition.
    Add = 1,
    /// Unsigned subtraction.
    Sub = 2,
    /// Unsigned multiplication.
    Mul = 3,
    /// Unsigned comparison.
    Lt = 4,
    /// Integer equality.
    Eq = 5,
}

/// Parallel columns for a single function. Consumers validate before use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// One opcode per definition.
    pub ops: Vec<Op>,
    /// First operand or immediate.
    pub lhs: Vec<u32>,
    /// Second operand or zero.
    pub rhs: Vec<u32>,
    /// Returned value ID.
    pub result: u32,
    /// Overflow policy for arithmetic.
    pub policy: Policy,
}

const MAX_OPS: usize = 1024;

impl Function {
    fn empty(policy: Policy) -> Self {
        Self {
            ops: vec![],
            lhs: vec![],
            rhs: vec![],
            result: 0,
            policy,
        }
    }

    fn ty(&self, id: u32) -> Type {
        if id >= 2 && matches!(self.ops[id as usize - 2], Op::Lt | Op::Eq) {
            Type::Bool
        } else {
            Type::U32
        }
    }

    fn push(&mut self, op: Op, a: u32, b: u32) -> Result<u32, Error> {
        if self.ops.len() >= MAX_OPS {
            return Err(Error::Limit);
        }
        let id = self.ops.len() as u32 + 2;
        self.ops.push(op);
        self.lhs.push(a);
        self.rhs.push(b);
        Ok(id)
    }

    /// Check column lengths, dominance and return validity.
    pub fn verify(&self) -> Result<(), Error> {
        let n = self.ops.len();
        if n > MAX_OPS {
            return Err(Error::Limit);
        }
        if self.lhs.len() != n || self.rhs.len() != n {
            return Err(Error::Shape);
        }
        for (i, op) in self.ops.iter().enumerate() {
            let limit = i as u32 + 2;
            let invalid = match op {
                Op::Const => self.rhs[i] != 0,
                _ => self.lhs[i] >= limit || self.rhs[i] >= limit,
            };
            if invalid {
                return Err(Error::Reference(i));
            }
            if *op != Op::Const
                && (self.ty(self.lhs[i]) != Type::U32 || self.ty(self.rhs[i]) != Type::U32)
            {
                return Err(Error::Type);
            }
        }
        if self.result >= n as u32 + 2 {
            return Err(Error::Reference(n));
        }
        Ok(())
    }

    /// Verify before querying the type of a block's exit value.
    pub fn result_type(&self) -> Result<Type, Error> {
        self.verify()?;
        Ok(self.ty(self.result))
    }

    /// Reference interpreter with explicit overflow semantics. Predicates yield 0 or 1.
    pub fn eval(&self, a: u32, b: u32) -> Result<u32, Error> {
        self.verify()?;
        let mut values = vec![a, b];
        for (i, op) in self.ops.iter().enumerate() {
            let x = self.lhs[i];
            let y = values[self.rhs[i] as usize];
            let (value, overflow) = match op {
                Op::Const => (x, false),
                Op::Add => values[x as usize].overflowing_add(y),
                Op::Sub => values[x as usize].overflowing_sub(y),
                Op::Mul => values[x as usize].overflowing_mul(y),
                Op::Lt => (u32::from(values[x as usize] < y), false),
                Op::Eq => (u32::from(values[x as usize] == y), false),
            };
            if overflow && self.policy == Policy::Check {
                return Err(Error::Overflow(i));
            }
            values.push(value);
        }
        Ok(values[self.result as usize])
    }

    /// Emit a CUDA device function. Returns false on overflow, leaving output intact.
    pub fn cuda(&self) -> Result<String, Error> {
        self.verify()?;
        Program::Return(self.clone()).cuda()
    }

    fn emit(&self, s: &mut String) {
        for (i, op) in self.ops.iter().enumerate() {
            let (x, y, id) = (self.lhs[i], self.rhs[i], i + 2);
            let expr = match op {
                Op::Const => format!("{x}u"),
                Op::Add => format!("v{x} + v{y}"),
                Op::Sub => format!("v{x} - v{y}"),
                Op::Mul => format!("v{x} * v{y}"),
                Op::Lt => format!("v{x} < v{y}"),
                Op::Eq => format!("v{x} == v{y}"),
            };
            if matches!(op, Op::Add | Op::Sub | Op::Mul) && self.policy == Policy::Check {
                s.push_str(&format!(
                    "  if ((unsigned long long){expr} > 0xffffffffULL) return 0;\n"
                ));
            }
            s.push_str(&format!("  const unsigned v{id} = {expr};\n"));
        }
    }
}
