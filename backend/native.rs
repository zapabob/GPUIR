//! Prove leaf loop recurrences before requesting stackless code from CUDA.
//! An unrecognised operand, edge, or side effect leaves the whole function to gpucc.
use crate::graph::{Block, Exit, Graph, Ty};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

pub type Plan = [u32; 5];
pub type Batch = Vec<(String, Vec<u32>)>;
type Plans = BTreeMap<String, Plan>;

// Compose the effects of a chain of total, non-escaping updates of one exclusive
// reference. The original entry points remain available to external callers.
pub fn compose(g: &Graph, known: &Plans) -> Option<Plan> {
    use Ty::*;
    if g.locals.get(..=g.params)? != [U32, Exclusive, Shared, U32] || g.checked() {
        return None;
    }
    let mut result = [2, 0u32, 0, 0, 0];
    let mut block = 0;
    let mut last = false;
    for _ in 0..g.blocks.len() {
        let b = g.blocks.get(block)?;
        if !b.assignments.is_empty() {
            return None;
        }
        match &b.exit {
            Exit::Return if last => return Some(result),
            Exit::Call {
                symbol,
                inputs,
                destination,
                next,
            } => {
                let p = known.get(symbol)?;
                if !((p[0] == 1 && inputs == &["v1", "v3"])
                    || (p[0] == 2 && inputs == &["v1", "v2", "v3"]))
                {
                    return None;
                }
                let id = destination.strip_prefix('v')?.parse::<usize>().ok()?;
                if id != 0 && (id <= g.params || g.locals.get(id) != Some(&U32)) {
                    return None;
                }
                for i in 1..4 {
                    result[i] = result[i].wrapping_add(p[i]);
                }
                last = id == 0;
                block = *next;
            }
            _ => return None,
        }
    }
    None
}

fn condition(op: &str) -> Option<u32> {
    Some(match op {
        "<" => 2,
        ">=" => 3,
        "==" => 4,
        "!=" => 5,
        "<=" => 6,
        ">" => 7,
        _ => return None,
    })
}

// This pinned Rust ABI returns the discriminant in EAX and payload in EDX.
pub fn enum_plan(g: &Graph) -> Option<Plan> {
    use Ty::*;
    if !matches!(g.locals.get(..=g.params)?, [SomePayload | Result, U32, U32])
        || g.blocks.len() != 4
        || g.locals.iter().skip(3).any(|t| !matches!(t, U32 | Bool))
    {
        return None;
    }
    let mut s = State::default();
    s.0.insert("v1", Value::Lin(X));
    s.0.insert("v2", Value::Lin(Y));
    let (Value::Op(X, cmp, Y), yes, no) = s.branch(g.blocks.first()?)? else {
        return None;
    };
    let arm = |idx: usize| {
        let block = g.blocks.get(idx)?;
        let end = g.blocks.get(jump(block)?)?;
        if !matches!(end.exit, Exit::Return) || !end.assignments.is_empty() {
            return None;
        }
        let mut state = s.clone();
        let mut tag = None;
        for (dst, expr) in &block.assignments {
            if dst == "failure[1]" {
                tag = Some(match expr.as_str() {
                    "0" => 0,
                    "1" => 1,
                    _ => return None,
                });
            } else {
                let mut parts = expr.split_ascii_whitespace();
                let x = state.lin(parts.next()?)?;
                let val = if let Some(op) = parts.next() {
                    let y = state.lin(parts.next()?)?;
                    if parts.next().is_some() || x != X || y != Y {
                        return None;
                    }
                    match op {
                        "-" => [1, u32::MAX, 0, 0, 0],
                        "+" => [1, 1, 0, 0, 0],
                        _ => return None,
                    }
                } else {
                    x
                };
                dst.strip_prefix('v')?.parse::<usize>().ok()?;
                state.0.insert(dst, Value::Lin(val));
            }
        }
        Some(
            tag? | match state.lin("v0")? {
                ZERO => 0,
                X => 2,
                Y => 4,
                [1, u32::MAX, 0, 0, 0] => 6,
                [1, 1, 0, 0, 0] => 8,
                _ => return None,
            },
        )
    };
    Some([4, arm(yes)?, arm(no)?, condition(cmp)?, 0])
}
type Linear = [u32; 5];
const X: Linear = [1, 0, 0, 0, 0];
const Y: Linear = [0, 1, 0, 0, 0];
const I: Linear = [0, 0, 1, 0, 0];
const N: Linear = [0, 0, 0, 1, 0];
const ZERO: Linear = [0; 5];

#[derive(Clone, Copy, PartialEq)]
enum Value<'a> {
    Lin(Linear),
    Op(Linear, &'a str, Linear),
}
#[derive(Clone, Default)]
struct State<'a>(BTreeMap<&'a str, Value<'a>>);
impl<'a> State<'a> {
    fn get(&self, s: &str) -> Option<Value<'a>> {
        if let Some(v) = self.0.get(s) {
            return Some(*v);
        }
        Some(Value::Lin([0, 0, 0, 0, s.strip_suffix('u')?.parse().ok()?]))
    }
    fn lin(&self, s: &str) -> Option<Linear> {
        if let Value::Lin(v) = self.get(s)? {
            Some(v)
        } else {
            None
        }
    }
    fn run(&mut self, block: &'a Block) -> Option<()> {
        for (dst, expr) in &block.assignments {
            if dst != "(*v1)" && dst != "(*v2)" {
                dst.strip_prefix('v')?.parse::<usize>().ok()?;
            }
            let mut words = expr.split_ascii_whitespace();
            let first = words.next()?;
            let val = if let Some(op) = words.next() {
                let a = self.lin(first)?;
                let b = self.lin(words.next()?)?;
                if words.next().is_some() {
                    return None;
                }
                match op {
                    "+" => Value::Lin(std::array::from_fn(|k| a[k].wrapping_add(b[k]))),
                    "-" => Value::Lin(std::array::from_fn(|k| a[k].wrapping_sub(b[k]))),
                    "*" if b[..4] == ZERO[..4] => Value::Lin(a.map(|x| x.wrapping_mul(b[4]))),
                    "*" if a[..4] == ZERO[..4] => Value::Lin(b.map(|x| x.wrapping_mul(a[4]))),
                    _ => Value::Op(a, op, b),
                }
            } else {
                self.get(first)?
            };
            self.0.insert(dst, val);
        }
        Some(())
    }
    fn branch(&mut self, block: &'a Block) -> Option<(Value<'a>, usize, usize)> {
        self.run(block)?;
        let Exit::Switch(test, cases, yes) = &block.exit else {
            return None;
        };
        let [(0, no)] = cases[..] else { return None };
        Some((self.get(test)?, *yes, no))
    }
}
fn jump(b: &Block) -> Option<usize> {
    if let Exit::Jump(i) = b.exit {
        Some(i)
    } else {
        None
    }
}

pub fn plan(g: &Graph) -> Option<Plan> {
    use Ty::*;
    if !g.checked()
        && g.params == 2
        && g.locals.get(..3)? == [U32, U32, U32]
        && g.locals
            .iter()
            .skip(3)
            .all(|t| matches!(t, U32 | Exclusive | Shared))
        && g.blocks.len() == 1
        && matches!(g.blocks[0].exit, Exit::Return)
    {
        let mut s = State::default();
        s.0.insert("v1", Value::Lin(X));
        s.0.insert("v2", Value::Lin(Y));
        s.run(&g.blocks[0])?;
        let [a, b, 0, 0, c] = s.lin("v0")? else {
            return None;
        };
        return Some([5, a, b, c, 0]);
    }
    if g.checked()
        || g.locals
            .iter()
            .skip(g.params + 1)
            .any(|t| !matches!(t, U32 | Bool | SomePayload))
    {
        return None;
    }
    let b = &g.blocks;
    let entry = b.first()?;
    let head = jump(entry)?;
    let mut state = State::default();
    state.0.insert("(*v1)", Value::Lin(X));
    state.0.insert("(*v2)", Value::Lin(Y));
    let args = g.locals.get(..=g.params)?;
    let counter = if g.params == 2 { "v2" } else { "v3" };
    state.0.insert(counter, Value::Lin(N));
    if matches!(args, [U32, Exclusive, U32] | [U32, Exclusive, Shared, U32]) && b.len() == 4 {
        let [(idx, init)] = entry.assignments.as_slice() else {
            return None;
        };
        if init != "0u" || idx.strip_prefix('v')?.parse::<usize>().ok()? <= g.params {
            return None;
        }
        state.0.insert(idx, Value::Lin(I));
        let (cond, body, end) = state.branch(b.get(head)?)?;
        if !matches!(cond, Value::Op(N, ">", I) | Value::Op(I, "<", N))
            || state.lin("(*v1)")? != X
            || state.lin("(*v2)")? != Y
            || state.lin(counter)? != N
            || state.lin(idx)? != I
        {
            return None;
        }
        let mut done = state.clone();
        done.run(b.get(end)?)?;
        if !matches!(b[end].exit, Exit::Return) || done.lin("v0")? != X || done.lin("(*v1)")? != X {
            return None;
        }
        state.run(b.get(body)?)?;
        let [1, step, slope, 0, bias] = state.lin("(*v1)")? else {
            return None;
        };
        if jump(&b[body])? != head
            || state.lin(idx)? != [0, 0, 1, 0, 1]
            || state.lin(counter)? != N
            || state.lin("(*v2)")? != Y
            || (g.params == 2 && step != 0)
        {
            return None;
        }
        return Some([g.params as u32 - 1, slope, step, bias, 0]);
    }
    if args != [U32, Exclusive, Exclusive, U32] || b.len() != 7 || !entry.assignments.is_empty() {
        return None;
    }
    let (count, body, end) = state.branch(b.get(head)?)?;
    if count != Value::Lin(N)
        || state.lin("(*v1)")? != X
        || state.lin("(*v2)")? != Y
        || state.lin(counter)? != N
    {
        return None;
    }
    let mut done = state.clone();
    done.run(b.get(end)?)?;
    if !matches!(b[end].exit, Exit::Return) || done.lin("(*v1)")? != X || done.lin("(*v2)")? != Y {
        return None;
    }
    let op = match done.get("v0")? {
        Value::Op(X, "^", Y) | Value::Op(Y, "^", X) => 0x31,
        Value::Op(X, "|", Y) | Value::Op(Y, "|", X) => 0x09,
        Value::Op(X, "&", Y) | Value::Op(Y, "&", X) => 0x21,
        Value::Lin([1, 1, 0, 0, 0]) => 0x01,
        _ => return None,
    };
    let (cond, yes, no) = state.branch(b.get(body)?)?;
    let Value::Op(X, cmp, Y) = cond else {
        return None;
    };
    let cc = condition(cmp)?;
    let tail = jump(b.get(yes)?)?;
    if jump(b.get(no)?)? != tail || jump(b.get(tail)?)? != head {
        return None;
    }
    let mut other = state.clone();
    state.run(&b[yes])?;
    state.run(&b[tail])?;
    other.run(&b[no])?;
    other.run(&b[tail])?;
    for path in [&state, &other] {
        if path.lin(counter)? != [0, 0, 0, 1, u32::MAX] {
            return None;
        }
    }
    let [1, a, 0, 0, 0] = state.lin("(*v1)")? else {
        return None;
    };
    let [1, k, 0, 0, 0] = other.lin("(*v2)")? else {
        return None;
    };
    if state.lin("(*v2)")? != Y || other.lin("(*v1)")? != X {
        return None;
    }
    Some([3, a, k, cc, op])
}

// Stackless functions may tail-jump to the Rust panic runtime.
pub fn compile(
    tcx: rustc_middle::ty::TyCtxt<'_>,
    batch: &Batch,
    path: &Path,
) -> std::io::Result<()> {
    use std::io::Error;
    let exe = std::env::var_os("GPUIR_NATIVE").ok_or(Error::other("missing CUDA generator"))?;
    if !Path::new(&exe).is_absolute() || batch.is_empty() || batch.len() > 65535 {
        return Err(Error::other("invalid native batch"));
    }
    let mut child = Command::new(exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().ok_or(Error::other("CUDA stdin"))?;
    // V3 returns the aligned text, external function symbols and long names
    // together, followed by function lengths and site metadata.
    let header = batch.len() as u32 | 0xe000_0000;
    input.write_all(&header.to_le_bytes())?;
    for (_, p) in batch {
        for v in p {
            input.write_all(&v.to_le_bytes())?;
        }
    }
    for (name, _) in batch {
        input.write_all(
            &u32::try_from(name.len())
                .map_err(|_| Error::other("symbol too long"))?
                .to_le_bytes(),
        )?;
        input.write_all(name.as_bytes())?;
    }
    drop(input);
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(Error::other("CUDA generation failed"));
    }
    let mut data = output.stdout.as_slice();
    fn word(data: &mut &[u8]) -> std::io::Result<usize> {
        let mut bytes = [0; 4];
        data.read_exact(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes) as usize)
    }
    let text_size = word(&mut data)?;
    let names = word(&mut data)?;
    let invalid = || Error::other("invalid CUDA object layout");
    if text_size > 4096 * batch.len() || names > 0x400_0000 {
        return Err(invalid());
    }
    let mut text = data.split_off(..text_size).ok_or_else(invalid)?.to_vec();
    let mut symbols = data
        .split_off(..18 * batch.len())
        .ok_or_else(invalid)?
        .to_vec();
    let mut strings = data.split_off(..names + 4).ok_or_else(invalid)?.to_vec();
    let mut string_cursor = strings.as_slice();
    if word(&mut string_cursor)? != strings.len() {
        return Err(invalid());
    }
    let mut cursor = 0usize;
    let mut frames = Vec::new();
    let mut sites = crate::panic_sites::Sites::default();
    for (index, (name, program)) in batch.iter().enumerate() {
        let len = word(&mut data)?;
        if !(1..=4096).contains(&len) {
            return Err(invalid());
        }
        let base = cursor as u32;
        let code = text.get(cursor..cursor + len).ok_or_else(invalid)?;
        cursor += len;
        let end = cursor.next_multiple_of(16);
        if code.last() != Some(&0xc3)
            || !text
                .get(cursor..end)
                .ok_or_else(invalid)?
                .iter()
                .all(|&x| x == 0xcc)
        {
            return Err(invalid());
        }
        cursor = end;
        let sym = &symbols[18 * index..][..18];
        if sym[8..12] != base.to_le_bytes() || sym[12..] != [1, 0, 0x20, 0, 2, 0] {
            return Err(invalid());
        }
        if name.len() <= 8 {
            if !sym.starts_with(name.as_bytes()) || sym[name.len()..8].iter().any(|&b| b != 0) {
                return Err(invalid());
            }
        } else {
            if sym[..4] != [0; 4] || word(&mut &sym[4..])? != strings.len() - string_cursor.len() {
                return Err(invalid());
            }
            string_cursor = string_cursor
                .strip_prefix(name.as_bytes())
                .and_then(|s| s.strip_prefix(&[0]))
                .ok_or_else(invalid)?;
        }
        let calls = program[0] == 6
            && program[5..]
                .as_chunks::<8>()
                .0
                .iter()
                .any(|op| matches!(op[0], 38 | 40..=45));
        if calls && !code.starts_with(&[0x48, 0x83, 0xec, 120]) {
            return Err(Error::other("missing Win64 prologue"));
        }
        let scope = sites.read(&mut data, program, base, code)?;
        if calls {
            frames.push((index as u32, len as u32, scope));
        }
    }
    if cursor != text.len() || !string_cursor.is_empty() || !data.is_empty() {
        return Err(Error::other("extra CUDA data"));
    }
    sites.finish(tcx, &mut text, &mut strings, batch.len() as u32)?;
    symbols.extend(sites.symbols);
    let reloc = sites.relocations;
    let mut pdata = Vec::new();
    let mut fixups = Vec::new();
    // One UNWIND_INFO covers the common four-byte SUB RSP,120 prologue.
    // UWOP_ALLOC_SMALL stores (120-8)/8 in the upper nibble.
    let mut xdata = vec![1, 4, 1, 0, 4, 0xe2, 0, 0];
    let mut xrel = Vec::new();
    let mut sections = vec![(
        b".text".as_slice(),
        text.as_slice(),
        reloc.as_slice(),
        0x60500020u32,
    )];
    if !frames.is_empty() {
        let info = (symbols.len() / 18) as u32;
        symbols.extend(b"$unwind\0");
        symbols.extend([0, 0, 0, 0, 3, 0, 0, 0, 3, 0]);
        let handler = info + 1;
        if frames.iter().any(|(_, _, s)| s.thunk != 0) {
            symbols.extend([0; 4]);
            symbols.extend((strings.len() as u32).to_le_bytes());
            strings.extend(b"__C_specific_handler\0");
            symbols.extend([0, 0, 0, 0, 0, 0, 0x20, 0, 2, 0]);
        }
        for &(symbol, mut len, ref scope) in &frames {
            let mut unwind = 0;
            if scope.thunk != 0 {
                len = scope.thunk;
                unwind = xdata.len() as u32;
                // UNW_FLAG_UHANDLER followed by the Windows termination scope table.
                xdata.extend([0x11, 4, 1, 0, 4, 0xe2, 0, 0]);
                let mut entry = |target: u32, addend: u32, next: u32| {
                    xrel.extend((xdata.len() as u32).to_le_bytes());
                    xrel.extend(target.to_le_bytes());
                    xrel.extend(3u16.to_le_bytes());
                    xdata.extend(addend.to_le_bytes());
                    if next != u32::MAX {
                        xdata.extend(next.to_le_bytes());
                    }
                };
                entry(handler, 0, scope.ranges.len() as u32);
                for &(begin, end, index) in &scope.ranges {
                    entry(symbol, begin, u32::MAX);
                    entry(symbol, end, u32::MAX);
                    entry(symbol, scope.thunks[index], 0);
                }
            }
            for (target, addend) in [(symbol, 0), (symbol, len), (info, unwind)] {
                fixups.extend((pdata.len() as u32).to_le_bytes());
                fixups.extend(target.to_le_bytes());
                fixups.extend(3u16.to_le_bytes()); // IMAGE_REL_AMD64_ADDR32NB
                pdata.extend(addend.to_le_bytes());
            }
        }
        sections.push((b".pdata", &pdata, &fixups, 0x40300040));
        sections.push((b".xdata", &xdata, &xrel, 0x40300040));
    }
    let mut header = vec![0u8; (20 + 40 * sections.len()).next_multiple_of(16)];
    header[..4].copy_from_slice(&[0x64, 0x86, sections.len() as u8, 0]);
    header[12..16].copy_from_slice(&((symbols.len() / 18) as u32).to_le_bytes());
    let mut pos = header.len() as u32;
    for (h, &(name, bytes, relocs, flags)) in header[20..]
        .as_chunks_mut::<40>()
        .0
        .iter_mut()
        .zip(&sections)
    {
        h[..name.len()].copy_from_slice(name);
        h[16..20].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        h[20..24].copy_from_slice(&pos.to_le_bytes());
        pos += bytes.len() as u32;
        if !relocs.is_empty() {
            let count = u16::try_from(relocs.len() / 10)
                .ok()
                .filter(|&n| n != u16::MAX)
                .ok_or(Error::other("COFF relocation limit"))?;
            h[24..28].copy_from_slice(&pos.to_le_bytes());
            h[32..34].copy_from_slice(&count.to_le_bytes());
            pos += relocs.len() as u32;
        }
        h[36..40].copy_from_slice(&flags.to_le_bytes());
    }
    header[8..12].copy_from_slice(&pos.to_le_bytes());
    let size = strings.len() as u32;
    strings[..4].copy_from_slice(&size.to_le_bytes());
    let mut out = std::fs::File::create_new(path)?;
    out.write_all(&header)?;
    for (_, bytes, relocs, _) in sections {
        out.write_all(bytes)?;
        out.write_all(relocs)?;
    }
    out.write_all(&symbols)?;
    out.write_all(&strings)?;
    eprintln!("GPUIR CUDA leaves={}", batch.len() - frames.len());
    if !frames.is_empty() {
        eprintln!("GPUIR CUDA frames={}", frames.len());
    }
    Ok(())
}
