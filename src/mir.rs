//! Strict reader for the straight-line and diamond shapes in the test fixtures.
use crate::{Error, Function, Op, Policy, Program, Type};
use std::collections::BTreeMap;

struct Reader<'a> {
    lines: std::iter::Enumerate<std::str::Lines<'a>>,
    line: usize,
    types: BTreeMap<&'a str, Type>,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Result<&'a str, Error> {
        for (i, raw) in self.lines.by_ref() {
            self.line = i + 1;
            let s = raw.trim();
            if !s.is_empty() && !s.starts_with("//") {
                return Ok(s);
            }
        }
        Err(Error::Mir(self.line + 1))
    }

    fn require(&mut self, expected: &str) -> Result<(), Error> {
        if self.next()? == expected {
            Ok(())
        } else {
            Err(Error::Mir(self.line))
        }
    }

    fn header(&mut self) -> Result<(), Error> {
        let head = self.next()?;
        let name = head
            .strip_prefix("fn ")
            .and_then(|s| s.strip_suffix("(_1: u32, _2: u32) -> u32 {"))
            .ok_or(Error::Mir(self.line))?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(Error::Mir(self.line));
        }
        loop {
            let s = self.next()?;
            if s == "bb0: {" {
                return if self.types.get("_0") == Some(&Type::U32) {
                    Ok(())
                } else {
                    Err(Error::Mir(self.line))
                };
            }
            if s.starts_with("debug ") && s.ends_with(';') {
                continue;
            }
            let (id, ty) = s
                .strip_prefix("let mut ")
                .or_else(|| s.strip_prefix("let "))
                .and_then(|s| s.split_once(": "))
                .ok_or(Error::Mir(self.line))?;
            let ty = match ty {
                "u32;" => Type::U32,
                "bool;" => Type::Bool,
                _ => return Err(Error::Mir(self.line)),
            };
            if !id.starts_with('_')
                || id[1..].parse::<u32>().is_err()
                || self.types.insert(id, ty).is_some()
            {
                return Err(Error::Mir(self.line));
            }
        }
    }

    fn block(&mut self) -> Result<(Function, &'a str, &'a str), Error> {
        let mut f = Function::empty(Policy::Wrap);
        let mut ids = BTreeMap::from([("_1", 0), ("_2", 1)]);
        let mut last = "";
        loop {
            let s = self.next()?;
            let err = Error::Mir(self.line);
            if !s.starts_with('_') {
                if last.is_empty() {
                    return Err(err);
                }
                return Ok((f, last, s));
            }
            let (id, expr) = s
                .strip_suffix(';')
                .and_then(|s| s.split_once(" = "))
                .ok_or(Error::Mir(self.line))?;
            if ids.contains_key(id) {
                return Err(err);
            }
            let mut operand = |arg: &str| -> Result<u32, Error> {
                if let Some(n) = arg
                    .strip_prefix("const ")
                    .and_then(|s| s.strip_suffix("_u32"))
                {
                    return f.push(Op::Const, n.parse().map_err(|_| Error::Mir(self.line))?, 0);
                }
                arg.strip_prefix("copy ")
                    .or_else(|| arg.strip_prefix("move "))
                    .and_then(|key| ids.get(key))
                    .copied()
                    .ok_or(Error::Mir(self.line))
            };
            let value =
                if let Some((op, args)) = expr.strip_suffix(')').and_then(|s| s.split_once('(')) {
                    let op = match op {
                        "Lt" => Op::Lt,
                        "Eq" => Op::Eq,
                        "Add" => Op::Add,
                        "Sub" => Op::Sub,
                        "Mul" => Op::Mul,
                        _ => return Err(err),
                    };
                    let (x, y) = args.split_once(", ").ok_or(Error::Mir(self.line))?;
                    let (x, y) = (operand(x)?, operand(y)?);
                    f.push(op, x, y)?
                } else {
                    operand(expr)?
                };
            if self.types.get(id) != Some(&f.ty(value)) {
                return Err(Error::Mir(self.line));
            }
            ids.insert(id, value);
            f.result = value;
            last = id;
        }
    }

    fn arm(&mut self, label: &str) -> Result<Function, Error> {
        self.require(label)?;
        let (f, last, exit) = self.block()?;
        if last != "_0" || exit != "goto -> bb3;" {
            return Err(Error::Mir(self.line));
        }
        self.require("}")?;
        Ok(f)
    }
}

/// Import one rustc --emit=mir function compiled with overflow checks disabled.
/// Reject unknown instructions, unsupported control flow and trailing functions.
pub fn lower_mir(src: &str) -> Result<Program, Error> {
    if src.len() > 65536 {
        return Err(Error::Limit);
    }
    let mut r = Reader {
        lines: src.lines().enumerate(),
        line: 0,
        types: BTreeMap::from([("_1", Type::U32), ("_2", Type::U32)]),
    };
    r.header()?;
    let (test, id, exit) = r.block()?;
    let program = if exit == "return;" && id == "_0" {
        r.require("}")?;
        Program::Return(test)
    } else {
        if exit != format!("switchInt(move {id}) -> [0: bb2, otherwise: bb1];") {
            return Err(Error::Mir(r.line));
        }
        r.require("}")?;
        let yes = r.arm("bb1: {")?;
        let no = r.arm("bb2: {")?;
        r.require("bb3: {")?;
        r.require("return;")?;
        r.require("}")?;
        Program::Branch { test, yes, no }
    };
    r.require("}")?;
    if let Some((i, _)) = r.lines.find(|(_, s)| !s.trim().is_empty()) {
        return Err(Error::Mir(i + 1));
    }
    program.verify()?;
    Ok(program)
}
