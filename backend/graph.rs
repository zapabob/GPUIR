//! Mutable locals are kept across back edges. rustc has already checked lifetimes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    U8,
    U16,
    U64,
    U32,
    Usize,
    Result,
    Overflow,
    Slice(bool, Width),
    Record(bool),
    Tuple,
    Dyn,
    Never,
    Bool,
    Shared,
    Exclusive,
    SomePayload,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Width {
    Byte,
    Short,
    Word,
    Long,
}
impl Width {
    pub fn rust(self) -> &'static str {
        match self {
            Self::Byte => "u8",
            Self::Short => "u16",
            Self::Word => "u32",
            Self::Long => "u64",
        }
    }
}

impl Ty {
    pub fn c(self) -> &'static str {
        match self {
            Self::U32 | Self::SomePayload | Self::Result | Self::Overflow => "unsigned",
            Self::Bool | Self::Never | Self::U8 => "unsigned char",
            Self::U16 => "unsigned short",
            Self::Usize | Self::U64 => "unsigned long long",
            Self::Slice(false, Width::Word) => "const unsigned *",
            Self::Slice(true, Width::Word) => "unsigned *",
            Self::Slice(false, Width::Byte) | Self::Record(false) => "const unsigned char *",
            Self::Slice(true, Width::Byte) | Self::Record(true) => "unsigned char *",
            Self::Slice(false, Width::Short) => "const unsigned short *",
            Self::Slice(true, Width::Short) => "unsigned short *",
            Self::Slice(false, Width::Long) => "const unsigned long long *",
            Self::Slice(true, Width::Long) => "unsigned long long *",
            Self::Tuple => "unsigned",
            Self::Dyn => "const void *",
            Self::Shared => "const unsigned *",
            Self::Exclusive => "unsigned *",
        }
    }
}

pub enum Exit {
    Return,
    Jump(usize),
    Switch(String, Vec<(u64, usize)>, usize),
    Bounds {
        cond: String,
        expected: bool,
        len: String,
        index: String,
        next: usize,
    },
    Panic(String),
    Call {
        symbol: String,
        inputs: Vec<String>,
        destination: String,
        next: usize,
    },
    Guard(String, bool, usize, &'static str),
}

pub struct Block {
    pub assignments: Vec<(String, String)>,
    pub exit: Exit,
}

pub struct Graph {
    pub name: String,
    pub params: usize,
    pub locals: Vec<Ty>,
    pub blocks: Vec<Block>,
    pub forwards_failure: bool,
}

impl Graph {
    pub fn checked(&self) -> bool {
        self.forwards_failure
            || matches!(self.locals[0], Ty::SomePayload | Ty::Result)
            || self.blocks.iter().any(|b| {
                matches!(
                    b.exit,
                    Exit::Bounds { .. } | Exit::Panic(_) | Exit::Guard(..)
                )
            })
    }

    pub fn symbol(&self) -> String {
        if self.checked() {
            format!("gpuir_checked_{}", self.name)
        } else {
            self.name.clone()
        }
    }

    pub fn signature(&self) -> Result<String, String> {
        if self.blocks.is_empty()
            || self.blocks.len() > 4096
            || self.locals.len() > 4096
            || self.params >= self.locals.len()
            || !matches!(
                self.locals[0],
                Ty::U32 | Ty::Usize | Ty::U64 | Ty::SomePayload | Ty::Result
            )
        {
            return Err("unsupported function size or result".into());
        }
        let mut parts = Vec::new();
        for (i, &ty) in self.locals.iter().enumerate().take(self.params + 1).skip(1) {
            parts.push(format!("{} v{i}", ty.c()));
            match ty {
                Ty::Slice(..) => parts.push(format!("unsigned long long len{i}")),
                Ty::Tuple => parts.push(format!("unsigned second{i}")),
                Ty::Dyn => parts.push(format!("GpuMethod const *table{i}")),
                _ => (),
            }
        }
        if self.checked() {
            parts.push("unsigned long long *failure".into());
        }
        let mut args = parts.join(", ");
        if args.is_empty() {
            args.push_str("void");
        }
        Ok(format!("{} {}({args})", self.locals[0].c(), self.symbol()))
    }

    pub fn emit(
        &self,
        checked: &std::collections::BTreeSet<String>,
        base: usize,
    ) -> Result<String, String> {
        let mut out = format!("{} {{\n", self.signature()?);
        for (i, ty) in self.locals.iter().enumerate() {
            if (i == 0 || i > self.params) && *ty != Ty::Never {
                out.push_str(&format!("  {} v{i};\n", ty.c()));
                if *ty == Ty::Overflow {
                    out.push_str(&format!("  unsigned second{i};\n"));
                }
            }
        }
        let label = |id: usize| {
            if id < self.blocks.len() {
                Ok(format!("bb{id}"))
            } else {
                Err("invalid CFG target")
            }
        };
        for (id, bb) in self.blocks.iter().enumerate() {
            out.push_str(&format!("bb{id}:\n"));
            for (dst, expr) in &bb.assignments {
                out.push_str(&format!("  {dst} = {expr};\n"));
            }
            match &bb.exit {
                Exit::Return => out.push_str("  return v0;\n"),
                Exit::Bounds {
                    cond,
                    expected,
                    len,
                    index,
                    next,
                } => {
                    out.push_str(&format!("  if ({cond} == {}u) goto {};\n  failure[0]=1; failure[1]={len}; failure[2]={index}; return 0;\n",u8::from(*expected),label(*next)?));
                }
                Exit::Call {
                    symbol,
                    inputs,
                    destination,
                    next,
                } => {
                    if checked.contains(symbol) {
                        // Do not commit a call destination when its callee panics.
                        let mut args = inputs.clone();
                        args.push("failure".into());
                        out.push_str(&format!("  {{ unsigned long long tmp = gpuir_checked_{symbol}({});\n  if (failure[0]) return 0;\n  {destination} = tmp; }}\n",args.join(",")));
                    } else {
                        out.push_str(&format!(
                            "  {destination} = {symbol}({});\n",
                            inputs.join(",")
                        ));
                    }
                    out.push_str(&format!("  goto {};\n", label(*next)?));
                }
                Exit::Panic(_) => out.push_str(&format!("  failure[0]={}; return 0;\n", id + base)),
                Exit::Guard(cond, expected, next, _) => out.push_str(&format!(
                    "  if ({cond} == {}u) goto {};\n  failure[0]={}; return 0;\n",
                    u8::from(*expected),
                    label(*next)?,
                    id + base
                )),
                Exit::Jump(to) => out.push_str(&format!("  goto {};\n", label(*to)?)),
                Exit::Switch(expr, cases, other) => {
                    for (value, on) in cases {
                        out.push_str(&format!(
                            "  if ({expr} == {value}ULL) goto {};\n",
                            label(*on)?
                        ));
                    }
                    out.push_str(&format!("  goto {};\n", label(*other)?));
                }
            }
        }
        out.push_str("}\n");
        Ok(out)
    }
}
