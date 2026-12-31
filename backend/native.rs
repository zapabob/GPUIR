//! Prove leaf loop recurrences before requesting stackless code from CUDA.
//! An unrecognised operand, edge, or side effect leaves the whole function to gpucc.
use crate::graph::{Block, Exit, Graph, Ty};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

// SUB RSP,536 reserves 52 additional qwords above the fixed save area.
pub(crate) const SPILL_PROLOGUE: [u8; 7] = [0x48, 0x81, 0xec, 0x18, 2, 0, 0];
const WIDE_PROLOGUE: [u8; 7] = [0x48, 0x81, 0xec, 8, 4, 0, 0];
// Mirrored by code_limit in native.cu. The first 4 KiB are inline.
const CODE_LIMIT: usize = 32 * 1024;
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
    // V4 returns the aligned text, external function symbols and long names
    // together, followed by function lengths and site metadata.
    let header = batch.len() as u32 | 0xf000_0000;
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
    // Keep the CUDA context alive while rustc resolves locations and symbols.
    let mut pipe = child.stdout.take().ok_or(Error::other("CUDA stdout"))?;
    let mut size = [0; 4];
    pipe.read_exact(&mut size)?;
    let bytes = u32::from_le_bytes(size) as usize;
    if bytes > 12 + 0x400_0000 + batch.len() * (CODE_LIMIT + 18 + 200) {
        return Err(Error::other("excessive CUDA layout"));
    }
    let mut image = vec![0; bytes];
    pipe.read_exact(&mut image)?;
    let mut data = image.as_slice();
    fn word(data: &mut &[u8]) -> std::io::Result<usize> {
        let mut bytes = [0; 4];
        data.read_exact(&mut bytes)?;
        Ok(u32::from_le_bytes(bytes) as usize)
    }
    let text_size = word(&mut data)?;
    let names = word(&mut data)?;
    let invalid = || Error::other("invalid CUDA object layout");
    if text_size > CODE_LIMIT * batch.len() || names > 0x400_0000 {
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
    if let Some(longest) = batch
        .iter()
        .filter(|(_, p)| p[0] == 8)
        .map(|(_, p)| p[1])
        .max()
    {
        eprintln!("GPUIR CUDA wide_max_ops={longest}");
    }
    let mut frames = Vec::new();
    let mut sites = crate::panic_sites::Sites::default();
    for (index, (name, program)) in batch.iter().enumerate() {
        let len = word(&mut data)?;
        if !(1..=CODE_LIMIT).contains(&len) {
            return Err(invalid());
        }
        if len > 4096 {
            eprintln!("GPUIR CUDA extended_bytes={len}");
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
        let framed = program[0] == 8
            || program[0] == 6
                && program[5..]
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .any(|op| matches!(op[0], 38 | 40..=45 | 52));
        let spill_flag = match program[0] {
            6 if code.starts_with(&SPILL_PROLOGUE) => 1u32 << 31,
            8 if code.starts_with(&WIDE_PROLOGUE) => 1u32 << 30,
            _ => 0,
        };
        let spilled = spill_flag != 0;
        if framed && !spilled && !code.starts_with(&[0x48, 0x83, 0xec, 120]) {
            return Err(Error::other("missing Win64 prologue"));
        }
        let scope = sites.read(&mut data, program, base, code)?;
        if framed || spilled {
            frames.push((index as u32, len as u32, scope, spill_flag));
        }
    }
    if cursor != text.len() || !string_cursor.is_empty() || !data.is_empty() {
        return Err(Error::other("extra CUDA data"));
    }
    sites.finish(tcx, &mut text, &mut strings, batch.len() as u32)?;
    symbols.extend(sites.symbols);
    let info = (symbols.len() / 18) as u32;
    let mut handlers = 0u32;
    let mut ranges = Vec::new();
    let mut descriptors = Vec::new();
    let spills = frames.iter().filter(|f| f.3 != 0).count();
    let spill_kinds = frames
        .iter()
        .fold(0u32, |flags, f| flags | f.3)
        .count_ones() as usize;
    if spills > 0 {
        eprintln!("GPUIR CUDA spills={spills}");
    }
    for &(symbol, len, ref scope, spill_flag) in &frames {
        let end = if scope.thunk == 0 { len } else { scope.thunk };
        descriptors.push([symbol, end, scope.ranges.len() as u32 | spill_flag]);
        handlers += u32::from(scope.thunk != 0);
        for &(begin, end, index) in &scope.ranges {
            ranges.push([begin, end, scope.thunks[index]]);
        }
    }
    let xrefs = handlers as usize + 3 * ranges.len();
    if 3 * frames.len() >= 65535 || xrefs >= 65535 {
        return Err(Error::other("COFF relocation limit"));
    }
    if !frames.is_empty() {
        symbols.extend(b"$unwind\0");
        symbols.extend([0, 0, 0, 0, 3, 0, 0, 0, 3, 0]);
        if handlers != 0 {
            symbols.extend([0; 4]);
            symbols.extend((strings.len() as u32).to_le_bytes());
            strings.extend(b"__C_specific_handler\0");
            symbols.extend([0, 0, 0, 0, 0, 0, 0x20, 0, 2, 0]);
        }
    }
    let mut request = Vec::new();
    for v in [
        u32::try_from(text.len()).map_err(|_| Error::other("text section too large"))?,
        info,
        sites.calls.len() as u32,
        sites.panics.len() as u32,
        // Bit 31 requests three-word frames. CUDA scans the scope counts
        // to locate each frame's handler and range records.
        frames.len() as u32 | 0x8000_0000,
        handlers,
        ranges.len() as u32,
    ]
    .iter()
    .chain(sites.calls.as_flattened())
    .chain(sites.panics.as_flattened())
    .chain(descriptors.as_flattened())
    .chain(ranges.as_flattened())
    {
        request.extend(v.to_le_bytes());
    }
    input.write_all(&request)?;
    drop(input);
    child.stdout = Some(pipe);
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(Error::other("CUDA COFF generation failed"));
    }
    let tables = output.stdout.as_slice();
    let (header, sections, extra) = if frames.is_empty() {
        (64, 1, 0)
    } else {
        (
            144,
            3,
            42 * frames.len()
                + 8
                + 8 * spill_kinds
                + 16 * (handlers as usize + ranges.len())
                + 10 * xrefs,
        )
    };
    if tables.len() != header + 10 * (sites.calls.len() + 3 * sites.panics.len()) + extra
        || tables[..4] != [0x64, 0x86, sections, 0]
        || word(&mut &tables[8..])? != tables.len() + text.len()
        || word(&mut &tables[12..])? != symbols.len() / 18
        || word(&mut &tables[36..])? != text.len()
        || word(&mut &tables[40..])? != header
    {
        return Err(Error::other("invalid CUDA COFF tables"));
    }
    let size = strings.len() as u32;
    strings[..4].copy_from_slice(&size.to_le_bytes());
    let mut out = std::fs::File::create_new(path)?;
    for bytes in [
        &tables[..header],
        &text,
        &tables[header..],
        &symbols,
        &strings,
    ] {
        out.write_all(bytes)?;
    }
    eprintln!("GPUIR CUDA leaves={}", batch.len() - frames.len());
    if !frames.is_empty() {
        eprintln!("GPUIR CUDA frames={}", frames.len());
    }
    Ok(())
}
