//! Relocations for diverging calls emitted by CUDA. Location data and the file name
//! share one aligned, read-only allocation in the COFF section.
use rustc_middle::ty::{self, TyCtxt};
use std::{
    collections::BTreeMap,
    io::{self, Error, Read},
};

#[derive(Default)]
pub struct Cleanup {
    pub ranges: Vec<(u32, u32, usize)>,
    pub thunks: [u32; 3],
    pub thunk: u32,
}
#[derive(Default)]
pub struct Sites {
    pub calls: Vec<[u32; 2]>,
    pub panics: Vec<[u32; 4]>,
    pub symbols: Vec<u8>,
    targets: BTreeMap<String, u32>,
    runtime: Vec<(u32, u32)>,
    pub locations: Vec<(u32, u32, u32)>,
}

fn read_word(data: &mut &[u8]) -> io::Result<u32> {
    let mut bytes = [0; 4];
    data.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

impl Sites {
    fn external(&mut self, name: String, first: u32, strings: &mut Vec<u8>) -> u32 {
        if let Some(&index) = self.targets.get(&name) {
            return index;
        }
        let target = first + (self.symbols.len() / 18) as u32;
        self.symbols.extend([0u8; 4]);
        self.symbols.extend((strings.len() as u32).to_le_bytes());
        strings.extend(name.bytes());
        strings.push(0);
        self.symbols.extend([0, 0, 0, 0, 0, 0, 0x20, 0, 2, 0]);
        self.targets.insert(name, target);
        target
    }
    pub fn read(
        &mut self,
        data: &mut &[u8],
        program: &[u32],
        base: u32,
        code: &[u8],
    ) -> io::Result<Cleanup> {
        let mut scope = Cleanup::default();
        let mut begin = Vec::new();
        let mut count = read_word(data)?;
        if count as usize > crate::scalar::MAX_SITES {
            return Err(Error::other("too many CUDA panic sites"));
        }
        if program[0] == 8 || (program[0] == 7 && (10..=13).contains(&program[1])) {
            let framed = program[0] == 8;
            let branch = if framed { 0xe8 } else { 0xe9 };
            let checks: Vec<_> = if framed {
                program
                    .get(5..5 + 12 * program[1] as usize)
                    .ok_or(Error::other("truncated wide sequence"))?
                    .as_chunks::<12>()
                    .0
                    .iter()
                    .filter(|s| s[0] == 15)
                    .map(|s| (s[8], s[9]))
                    .collect()
            } else {
                let n = if program[1] >= 12 { 2 } else { 1 };
                (0..n)
                    .map(|i| ([26, 43][i] + (program[1] & 1), program[5 + i]))
                    .collect()
            };
            if count as usize != checks.len() {
                return Err(Error::other("missing wide division panic"));
            }
            let mut previous = 0;
            for (kind, pos) in checks {
                let off = read_word(data)? as usize;
                if off < previous + 8
                    || code.get(off - 8..off + 4)
                        != Some(&[0x48, 0x8d, 0x0d, 0, 0, 0, 0, branch, 0, 0, 0, 0])
                {
                    return Err(Error::other("invalid wide panic fixup"));
                }
                previous = off + 4;
                self.locations.push((base + off as u32, kind, pos));
            }
            return Ok(scope);
        }
        for pair in program[5..].as_chunks::<8>().0.windows(2) {
            let op = pair[1][0];
            if matches!(op, 44 | 45) {
                let pos = read_word(data)?;
                if count == 0 || pos as usize >= code.len() {
                    return Err(Error::other("invalid cleanup boundary"));
                }
                count -= 1;
                if op == 44 {
                    begin.push((pos, pair[1][6] as usize));
                } else {
                    if begin.is_empty() {
                        return Err(Error::other("missing cleanup start"));
                    }
                    for (start, index) in begin.drain(..) {
                        if start >= pos {
                            return Err(Error::other("bad cleanup range"));
                        }
                        scope.ranges.push((start, pos, index));
                    }
                }
                continue;
            }
            if matches!(op, 40 | 42 | 43 | 48 | 52) {
                let off = read_word(data)? as usize;
                let opcode = if op == 43 || op == 48 { 0xe9 } else { 0xe8 };
                if op == 48 {
                    if off < 22 || code.get(off - 22..off - 19) != Some(&[0x48, 0x8b, 0x8a]) {
                        return Err(Error::other("bad coroutine cleanup handler"));
                    }
                    scope.thunk = off as u32 - 22;
                    scope.thunks[0] = scope.thunk;
                }
                if op == 43 {
                    let index = pair[1][6] as usize;
                    if index >= 3
                        || off < 5
                        || code.get(off - 5..off - 1)
                            != Some(&[0x48, 0x8d, 0x4a, 96 + 8 * index as u8])
                    {
                        return Err(Error::other("missing cleanup thunk"));
                    }
                    scope.thunks[index] = off as u32 - 5;
                    if index == 0 {
                        scope.thunk = off as u32 - 5;
                    }
                }
                if count == 0
                    || off < 1
                    || code.get(off - 1..off + 4) != Some(&[opcode, 0, 0, 0, 0])
                {
                    return Err(Error::other("invalid direct call"));
                }
                if op == 52 {
                    self.runtime.push((base + off as u32, pair[1][7]));
                } else {
                    self.calls.push([base + off as u32, pair[1][7]]);
                }
                count -= 1;
                continue;
            }
            if !(25..=28).contains(&op) {
                continue;
            }
            if pair[0][0] != 31 || count == 0 {
                return Err(Error::other("missing CUDA panic site"));
            }
            let off = read_word(data)? as usize;
            let branch = if code.starts_with(&crate::native::SPILL_PROLOGUE)
                || code.starts_with(&[0x48, 0x83, 0xec, 120])
            {
                0xe8
            } else {
                0xe9
            };
            if off < 8 || code.get(off - 5..off + 4) != Some(&[0, 0, 0, 0, branch, 0, 0, 0, 0]) {
                return Err(Error::other("invalid CUDA panic fixup"));
            }
            let kind = if pair[0][6] != 0 { pair[0][6] } else { op };
            self.locations.push((base + off as u32, kind, pair[0][4]));
            count -= 1;
        }
        if count != 0 {
            return Err(Error::other("extra CUDA panic site"));
        }
        if !begin.is_empty()
            || scope.ranges.is_empty() != (scope.thunk == 0)
            || scope
                .ranges
                .iter()
                .any(|r| r.1 > scope.thunk || r.2 >= 3 || scope.thunks[r.2] == 0)
        {
            return Err(Error::other("incomplete cleanup metadata"));
        }
        Ok(scope)
    }
    pub fn finish(
        &mut self,
        tcx: TyCtxt<'_>,
        text: &mut Vec<u8>,
        strings: &mut Vec<u8>,
        first: u32,
    ) -> io::Result<()> {
        for (offset, kind) in std::mem::take(&mut self.runtime) {
            let name =
                match kind {
                    0 | 1 => rustc_symbol_mangling::mangle_internal_symbol(
                        tcx,
                        if kind == 0 {
                            "__rust_no_alloc_shim_is_unstable_v2"
                        } else {
                            "__rust_alloc"
                        },
                    )
                    .to_string(),
                    2 => {
                        let mut did = tcx
                            .crates(())
                            .iter()
                            .find(|&&c| tcx.crate_name(c).as_str() == "alloc")
                            .ok_or(Error::other("missing alloc crate"))?
                            .as_def_id();
                        for part in ["raw_vec", "handle_error"] {
                            did = tcx
                                .module_children(did)
                                .iter()
                                .find(|c| c.ident.name.as_str() == part)
                                .and_then(|c| c.res.opt_def_id())
                                .ok_or(Error::other("missing allocation error handler"))?;
                        }
                        tcx.symbol_name(ty::Instance::mono(tcx, did))
                            .name
                            .to_string()
                    }
                    3 => rustc_symbol_mangling::mangle_internal_symbol(tcx, "__rust_dealloc")
                        .to_string(),
                    4 => rustc_symbol_mangling::mangle_internal_symbol(tcx, "__rust_realloc")
                        .to_string(),
                    _ => return Err(Error::other("invalid runtime symbol")),
                };
            let target = self.external(name, first, strings);
            self.calls.push([offset, target]);
        }
        if self.locations.len() * 3 + self.calls.len() >= u16::MAX as usize {
            return Err(Error::other("COFF relocation limit"));
        }
        for (offset, op, pos) in std::mem::take(&mut self.locations) {
            let lang = tcx.lang_items();
            let did = match op {
                25 => lang.panic_bounds_check_fn(),
                26 => lang.panic_const_div_by_zero(),
                27 => lang.panic_const_rem_by_zero(),
                28 => lang.panic_fn(),
                40 => lang.panic_const_add_overflow(),
                41 => lang.panic_const_sub_overflow(),
                42 => lang.panic_const_mul_overflow(),
                43 => lang.panic_const_div_overflow(),
                44 => lang.panic_const_rem_overflow(),
                45 => lang.panic_const_neg_overflow(),
                46 => lang.panic_const_shl_overflow(),
                47 => lang.panic_const_shr_overflow(),
                48 => lang.panic_const_async_fn_resumed(),
                49 => lang.panic_const_async_fn_resumed_panic(),
                _ => None,
            }
            .ok_or(Error::other("missing panic lang item"))?;
            let name = tcx
                .symbol_name(ty::Instance::mono(tcx, did))
                .name
                .to_string();
            let target = self.external(name, first, strings);
            let loc = tcx
                .sess
                .source_map()
                .lookup_char_pos(rustc_span::BytePos(pos));
            let filename = loc.file.name.prefer_remapped_unconditionally().to_string();
            text.resize(text.len().next_multiple_of(8), 0);
            let start = text.len() as u32;
            let local = first + (self.symbols.len() / 18) as u32;
            self.symbols.extend(*b".loc\0\0\0\0");
            self.symbols.extend(start.to_le_bytes());
            self.symbols.extend([1, 0, 0, 0, 3, 0]);
            // Location { file: &str, line: u32, col: u32 } for the pinned nightly.
            text.extend(24u64.to_le_bytes());
            text.extend((filename.len() as u64).to_le_bytes());
            text.extend((loc.line as u32).to_le_bytes());
            text.extend((loc.col.0 as u32 + 1).to_le_bytes());
            text.extend(filename.bytes());
            self.panics.push([offset, target, local, start]);
        }
        Ok(())
    }
}
