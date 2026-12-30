use crate::{Error, Function, Op, Policy, Program};

/// Accepted source dialect. Both require two u32 parameters named a and b.
#[derive(Clone, Copy)]
pub enum Language {
    /// C with 32-bit unsigned int.
    C,
    /// Rust with caller-selected overflow checks.
    Rust(Policy),
}

struct Parser<'a> {
    c: bool,
    src: &'a str,
    pos: usize,
    ir: Function,
}

/// Lower a single function in the documented expression subset.
pub fn lower(src: &str, lang: Language) -> Result<Function, Error> {
    match lower_program(src, lang)? {
        Program::Return(f) => Ok(f),
        Program::Branch { .. } => Err(Error::Type),
    }
}

/// Accept a single expression or a top-level if/else with two return arms.
pub fn lower_program(src: &str, lang: Language) -> Result<Program, Error> {
    if src.len() > 65536 {
        return Err(Error::Limit);
    }
    let (start, args, policy) = match lang {
        Language::C => ("unsigned", "( unsigned a , unsigned b ) {", Policy::Wrap),
        Language::Rust(p) => ("fn", "( a : u32 , b : u32 ) -> u32 {", p),
    };
    let mut p = Parser {
        c: matches!(lang, Language::C),
        src,
        pos: 0,
        ir: Function::empty(policy),
    };
    if !p.c && p.token()? == "pub" {
        p.require("pub")?;
    }
    p.require(start)?;
    let name = p.token()?;
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return Err(Error::Syntax(p.pos));
    }
    p.pos += name.len();
    p.require(args)?;
    let program = if p.token()? == "if" {
        p.require(if p.c { "if (" } else { "if" })?;
        let lhs = p.expr(0, 0)?;
        let op = match p.token()? {
            "<" => Op::Lt,
            "==" => Op::Eq,
            _ => return Err(Error::Syntax(p.pos)),
        };
        p.pos += p.token()?.len();
        let rhs = p.expr(0, 0)?;
        p.ir.result = p.ir.push(op, lhs, rhs)?;
        let test = std::mem::replace(&mut p.ir, Function::empty(policy));
        p.require(if p.c { ") {" } else { "{" })?;
        let yes = p.arm()?;
        p.require("else {")?;
        let no = p.arm()?;
        p.require("}")?;
        Program::Branch { test, yes, no }
    } else {
        Program::Return(p.arm()?)
    };
    if !p.token()?.is_empty() {
        return Err(Error::Syntax(p.pos));
    }
    program.verify()?;
    Ok(program)
}

impl<'a> Parser<'a> {
    fn arm(&mut self) -> Result<Function, Error> {
        if self.c {
            self.require("return")?;
        }
        self.ir.result = self.expr(0, 0)?;
        self.require(if self.c { "; }" } else { "}" })?;
        let policy = self.ir.policy;
        Ok(std::mem::replace(&mut self.ir, Function::empty(policy)))
    }

    fn token(&mut self) -> Result<&'a str, Error> {
        let s = self.src[self.pos..].trim_start_matches(|c: char| c.is_ascii_whitespace());
        self.pos = self.src.len() - s.len();
        if s.is_empty() {
            return Ok("");
        }
        if s.starts_with("->") || s.starts_with("==") {
            return Ok(&s[..2]);
        }
        let n = s
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == b'_')
            .count();
        if n != 0 {
            return Ok(&s[..n]);
        }
        if b"(){}:;,+-*<".contains(&s.as_bytes()[0]) {
            return Ok(&s[..1]);
        }
        Err(Error::Syntax(self.pos))
    }

    fn require(&mut self, pattern: &str) -> Result<(), Error> {
        for expected in pattern.split_ascii_whitespace() {
            if self.token()? != expected {
                return Err(Error::Syntax(self.pos));
            }
            self.pos += expected.len();
        }
        Ok(())
    }

    fn expr(&mut self, min: u8, depth: usize) -> Result<u32, Error> {
        if depth > 64 {
            return Err(Error::Limit);
        }
        let atom = self.token()?;
        let offset = self.pos;
        self.pos += atom.len();
        let mut lhs = match atom {
            "a" => 0,
            "b" => 1,
            "(" => {
                let id = self.expr(0, depth + 1)?;
                self.require(")")?;
                id
            }
            _ => {
                // Restrict literals to the common nonnegative decimal int range.
                let n = atom.parse::<i32>().map_err(|_| Error::Syntax(offset))?;
                if atom.len() > 1 && atom.starts_with('0') {
                    return Err(Error::Syntax(offset));
                }
                self.ir.push(Op::Const, n as u32, 0)?
            }
        };
        loop {
            let (prec, op) = match self.token()? {
                "+" => (1, Op::Add),
                "-" => (1, Op::Sub),
                "*" => (2, Op::Mul),
                _ => break,
            };
            if prec < min {
                break;
            }
            self.pos += 1;
            let rhs = self.expr(prec + 1, depth + 1)?;
            // Two C int literals would compute in signed int before conversion.
            let literal = |id: u32| id >= 2 && self.ir.ops[id as usize - 2] == Op::Const;
            if self.c && literal(lhs) && literal(rhs) {
                return Err(Error::Syntax(self.pos));
            }
            lhs = self.ir.push(op, lhs, rhs)?;
        }
        Ok(lhs)
    }
}
