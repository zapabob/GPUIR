use crate::{Error, Function, Type};

/// Structured CFG. Every block has its own SSA namespace with the same two inputs.
#[derive(Debug, PartialEq, Eq)]
pub enum Program {
    /// A single return block.
    Return(Function),
    /// The predicate selects exactly one return block.
    Branch {
        /// Boolean exit value.
        test: Function,
        /// Executed if true.
        yes: Function,
        /// Executed if false.
        no: Function,
    },
}

impl Program {
    /// Verify all edges, even those that will not be taken.
    pub fn verify(&self) -> Result<(), Error> {
        let require = |block: &Function, ty| {
            if block.result_type()? == ty {
                Ok(())
            } else {
                Err(Error::Type)
            }
        };
        match self {
            Self::Return(f) => require(f, Type::U32),
            Self::Branch { test, yes, no } => {
                require(test, Type::Bool)?;
                require(yes, Type::U32)?;
                require(no, Type::U32)
            }
        }
    }

    /// Evaluate only the taken branch so unused overflow checks cannot fire.
    pub fn eval(&self, a: u32, b: u32) -> Result<u32, Error> {
        self.verify()?;
        match self {
            Self::Return(f) => f.eval(a, b),
            Self::Branch { test, yes, no } => {
                if test.eval(a, b)? != 0 {
                    yes.eval(a, b)
                } else {
                    no.eval(a, b)
                }
            }
        }
    }

    /// Emit a Win64 C function for gpucc. Status 0 leaves the output untouched.
    pub fn c(&self) -> Result<String, Error> {
        self.source("int", "gpuir")
    }

    /// Emit a CUDA device function using the same arithmetic and branch lowering.
    pub fn cuda(&self) -> Result<String, Error> {
        self.source("__device__ bool", "gpuir")
    }

    /// Pack independent functions into a single gpucc translation unit.
    /// Symbols are gpuir_0, gpuir_1, ... in input order.
    pub fn batch(functions: &[Self]) -> Result<String, Error> {
        if functions.is_empty() || functions.len() > 128 {
            return Err(Error::Limit);
        }
        let mut unit = String::new();
        for (i, f) in functions.iter().enumerate() {
            unit.push_str(&f.source("int", &format!("gpuir_{i}"))?);
        }
        Ok(unit)
    }

    fn source(&self, prefix: &str, name: &str) -> Result<String, Error> {
        self.verify()?;
        let mut s = format!("{prefix} {name}(unsigned v0, unsigned v1, unsigned *out) {{\n");
        let ret = |block: &Function, dst: &mut String| {
            block.emit(dst);
            dst.push_str(&format!("  *out = v{};\n  return 1;\n", block.result));
        };
        match self {
            Self::Return(f) => ret(f, &mut s),
            Self::Branch { test, yes, no } => {
                s.push_str("  unsigned take;\n  {\n");
                test.emit(&mut s);
                s.push_str(&format!(
                    "  take = v{};\n  }}\n  if (take) {{\n",
                    test.result
                ));
                ret(yes, &mut s);
                s.push_str("  } else {\n");
                ret(no, &mut s);
                s.push_str("  }\n");
            }
        }
        s.push_str("}\n");
        Ok(s)
    }
}
