//! A bounded, typed instruction stream for CUDA. All branch destinations are MIR block indices.
use rustc_middle::{
    mir::*,
    ty::{self, TyCtxt},
};

// Mirrored by the CUDA plan reader and exercised by the wire boundary tests.
pub(crate) const MAX_LABELS: usize = 128;
pub(crate) const MAX_OPS: usize = 512;
pub(crate) const MAX_SITES: usize = 48;
const MIR_BLOCK: u32 = 0x8000_0000;

pub fn required() -> bool {
    std::env::var("GPUIR_GPU_ONLY").as_deref() == Ok("1")
}

pub(crate) fn integer_intrinsic(tcx: TyCtxt<'_>, did: rustc_hir::def_id::DefId) -> Option<u32> {
    tcx.intrinsic(did)?;
    Some(match tcx.item_name(did).as_str() {
        "rotate_left" => 54,
        "rotate_right" => 55,
        "bswap" => 56,
        "ctlz" => 57,
        "cttz" => 58,
        "ctpop" => 59,
        "bitreverse" => 60,
        "saturating_add" => 61,
        "saturating_sub" => 62,
        _ => return None,
    })
}

pub(crate) fn flags(t: ty::Ty<'_>) -> Option<u32> {
    Some(match t.kind() {
        ty::Bool | ty::Uint(ty::UintTy::U32) => 0,
        ty::Uint(ty::UintTy::U8) => 0x800,
        ty::Uint(ty::UintTy::U16) => 0x1000,
        ty::Int(ty::IntTy::I32) => 0x200,
        ty::Uint(ty::UintTy::U64 | ty::UintTy::Usize) => 0x100,
        ty::Int(ty::IntTy::I64 | ty::IntTy::Isize) => 0x300,
        ty::Float(ty::FloatTy::F32) => 0x400,
        ty::Float(ty::FloatTy::F64) => 0x500,
        _ => return None,
    })
}

// Narrow scalar slots carry the low bits. Widening casts consult the
// original Rust type for signedness, independently of the memory ABI.
fn scalar_mode(t: ty::Ty<'_>) -> Option<u32> {
    match t.kind() {
        ty::Int(ty::IntTy::I8) => Some(0x800),
        ty::Int(ty::IntTy::I16) => Some(0x1000),
        _ => flags(t),
    }
}

pub(crate) fn memory_width(t: ty::Ty<'_>) -> Option<u32> {
    Some(match flags(t)? {
        0x800 => 48,
        0x1000 => 64,
        m if m & 256 != 0 => 32,
        _ => 16,
    })
}
fn slot(p: Place<'_>) -> Option<u32> {
    p.projection.is_empty().then_some(p.local.index() as u32)
}
fn operand(x: &Operand<'_>) -> Option<(u32, u64)> {
    match x {
        Operand::Copy(p) | Operand::Move(p) => Some((slot(*p)?, 0)),
        Operand::Constant(c) => Some((
            255,
            c.const_
                .try_to_scalar_int()?
                .to_bits_unchecked()
                .try_into()
                .ok()?,
        )),
        _ => None,
    }
}

// A forwarding wrapper has exactly the callee's argument order and no other effects.
pub fn forwarded<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>) -> Option<String> {
    if body.basic_blocks.len() != 2 || body.arg_count > 4 {
        return None;
    }
    let first = &body.basic_blocks[START_BLOCK];
    let TerminatorKind::Call {
        func: Operand::Constant(func),
        args,
        destination,
        target: Some(to),
        unwind,
        ..
    } = &first.terminator.kind
    else {
        return None;
    };
    let end = &body.basic_blocks[*to];
    if !first.statements.is_empty()
        || !end.statements.is_empty()
        || !matches!(end.terminator.kind, TerminatorKind::Return)
        || matches!(unwind, UnwindAction::Cleanup(_))
        || slot(*destination)? != 0
        || args.len() != body.arg_count
    {
        return None;
    }
    for (i, arg) in args.iter().enumerate() {
        if operand(&arg.node)?.0 != i as u32 + 1 {
            return None;
        }
    }
    let ty::FnDef(did, types) = func.const_.ty().kind() else {
        return None;
    };
    if !did.is_local() && Some(did) != tcx.lang_items().future_poll_fn() {
        return None;
    }
    let callee = ty::Instance::try_resolve(
        tcx,
        ty::TypingEnv::fully_monomorphized(),
        did,
        types.skip_binder(),
    )
    .ok()??;
    Some(tcx.symbol_name(callee).name.to_string())
}

pub fn pair(body: &Body<'_>, pos: usize) -> bool {
    pos > 0
        && pos <= body.arg_count
        && match body.local_decls[Local::from_usize(pos)].ty.kind() {
            ty::Tuple(f) => {
                f.len() == 2
                    && f.iter()
                        .all(|t| matches!(t.kind(), ty::Uint(ty::UintTy::U32)))
            }
            ty::Ref(_, t, _) => {
                matches!(t.kind(), ty::Dynamic(..))
                    || matches!(t.kind(),ty::Slice(elem) if !elem.is_bool() && flags(elem).is_some())
            }
            _ => false,
        }
}

fn pair_component(body: &Body<'_>, p: Place<'_>) -> bool {
    p.projection.is_empty() && pair(body, p.local.index())
}
fn index(p: Place<'_>, body: &Body<'_>) -> Option<u32> {
    match p.projection[..] {
        [ProjectionElem::Deref, ProjectionElem::Index(i)] if pair(body, p.local.index()) => {
            Some(i.index() as u32)
        }
        _ => None,
    }
}

// Accept only the compiler's checked division graph. In particular, never
// discard an unrelated assertion or an unwind cleanup on the way to the result.
fn wide_division(body: &Body<'_>) -> Option<Vec<u32>> {
    let signed = matches!(body.return_ty().kind(), ty::Int(_));
    let last = if signed { 2 } else { 1 };
    if body.arg_count != 2
        || body.local_decls[Local::from_usize(2)].ty != body.return_ty()
        || body.basic_blocks.len() != last + 1
    {
        return None;
    }
    let end = &body.basic_blocks[BasicBlock::from_usize(last)];
    let [result] = end.statements.as_slice() else {
        return None;
    };
    let StatementKind::Assign(a) = &result.kind else {
        return None;
    };
    let (dst, Rvalue::BinaryOp(op, args)) = &**a else {
        return None;
    };
    if !matches!(end.terminator.kind, TerminatorKind::Return)
        || slot(*dst)? != 0
        || operand(&args.0)?.0 != 1
        || operand(&args.1)?.0 != 2
        || !matches!(op, BinOp::Div | BinOp::Rem)
    {
        return None;
    }
    let rem = *op == BinOp::Rem;
    let mut plan = vec![7, 10 + 2 * signed as u32 + rem as u32, 2, 0, 0, 0, 0, 0, 0];
    for i in 0..last {
        let bb = &body.basic_blocks[BasicBlock::from_usize(i)];
        let TerminatorKind::Assert {
            cond,
            expected: false,
            msg,
            target,
            unwind: UnwindAction::Continue | UnwindAction::Unreachable,
            ..
        } = &bb.terminator.kind
        else {
            return None;
        };
        if target.index() != i + 1 {
            return None;
        }
        match (i, &**msg) {
            (0, AssertKind::DivisionByZero(x)) if !rem && operand(x)?.0 == 1 => {}
            (0, AssertKind::RemainderByZero(x)) if rem && operand(x)?.0 == 1 => {}
            (1, AssertKind::Overflow(k, x, y))
                if k == op && operand(x)?.0 == 1 && operand(y)?.0 == 2 => {}
            _ => return None,
        }
        let eq = |stmt: &Statement<'_>, arg, value| {
            let StatementKind::Assign(a) = &stmt.kind else {
                return None;
            };
            let (dst, Rvalue::BinaryOp(BinOp::Eq, pair)) = &**a else {
                return None;
            };
            let Operand::Constant(c) = &pair.1 else {
                return None;
            };
            let d = slot(*dst)?;
            (d > 2
                && operand(&pair.0)?.0 == arg
                && c.const_.try_to_scalar_int()?.to_bits_unchecked() == value)
                .then_some(d)
        };
        let guard = match (i, bb.statements.as_slice()) {
            (0, [s]) => eq(s, 2, 0)?,
            (1, [s, t, u]) => {
                let StatementKind::Assign(a) = &u.kind else {
                    return None;
                };
                let (dst, Rvalue::BinaryOp(BinOp::BitAnd, pair)) = &**a else {
                    return None;
                };
                if operand(&pair.0)?.0 != eq(s, 2, u128::MAX)?
                    || operand(&pair.1)?.0 != eq(t, 1, 1u128 << 127)?
                {
                    return None;
                }
                slot(*dst)?
            }
            _ => return None,
        };
        if operand(cond)?.0 != guard {
            return None;
        }
        plan[5 + i] = bb.terminator.source_info.span.source_callsite().lo().0;
    }
    Some(plan)
}

// Rust on the pinned Win64 target passes each 128-bit integer in two GPRs.
pub fn wide_integer<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>) -> Option<Vec<u32>> {
    let t = body.return_ty();
    if !(1..=63).contains(&body.arg_count)
        || !body.local_decls.iter().any(|d| wide_type(d.ty) == Some(0))
    {
        return None;
    }
    if body.arg_count > 2 || wide_type(t)? != 0 || body.local_decls[Local::from_usize(1)].ty != t {
        return wide_sequence(tcx, body);
    }
    if body.basic_blocks.len() != 1 {
        return wide_division(body).or_else(|| wide_sequence(tcx, body));
    }
    let bb = &body.basic_blocks[START_BLOCK];
    if !matches!(bb.terminator.kind, TerminatorKind::Return) {
        return None;
    }
    wide_leaf(body, bb).or_else(|| wide_sequence(tcx, body))
}

fn wide_op(op: BinOp, signed: bool) -> Option<u32> {
    Some(match op {
        BinOp::Add | BinOp::AddUnchecked => 1,
        BinOp::Sub | BinOp::SubUnchecked => 2,
        BinOp::BitAnd => 3,
        BinOp::BitOr => 4,
        BinOp::BitXor => 5,
        BinOp::Mul | BinOp::MulUnchecked => 6,
        BinOp::Shl | BinOp::ShlUnchecked => 7,
        BinOp::Shr | BinOp::ShrUnchecked if signed => 9,
        BinOp::Shr | BinOp::ShrUnchecked => 8,
        _ => return None,
    })
}

// Win64 integer widths. Zero denotes a full pair, 1..4 unsigned and 5..8 signed.
fn wide_type(t: ty::Ty<'_>) -> Option<u32> {
    use ty::{IntTy::*, UintTy::*};
    Some(match t.kind() {
        ty::Uint(U128) | ty::Int(I128) => 0,
        ty::Bool | ty::Uint(U8) => 1,
        ty::Uint(U16) => 2,
        ty::Uint(U32) => 3,
        ty::Uint(U64 | Usize) => 4,
        ty::Int(I8) => 5,
        ty::Int(I16) => 6,
        ty::Int(I32) => 7,
        ty::Int(I64 | Isize) => 8,
        _ => return None,
    })
}

fn extend_literal(bits: u128, code: u32) -> u128 {
    if code <= 4 {
        return bits;
    }
    let shift = 128 - (8 << (code - 5));
    (((bits << shift) as i128) >> shift) as u128
}

fn wide_source(x: &Operand<'_>) -> Option<(u32, u128)> {
    match x {
        Operand::Constant(c) => Some((
            255,
            extend_literal(
                c.const_.try_to_scalar_int()?.to_bits_unchecked(),
                wide_type(c.const_.ty())?,
            ),
        )),
        _ => Some((operand(x)?.0, 0)),
    }
}

// Keep MIR locals virtual. The CUDA thread computes live ranges and allocates
// pairs of machine words after the whole expression is available.
fn wide_sequence<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>) -> Option<Vec<u32>> {
    if body.local_decls.len() > 64 || body.basic_blocks.len() > MAX_OPS {
        return None;
    }
    let mut types = Vec::new();
    let mut flags = [None; 64];
    let mut next = body.local_decls.len();
    for (i, d) in body.local_decls.iter().enumerate() {
        if i > body.arg_count && d.ty.is_unit() {
            types.push(1);
        } else if i > body.arg_count
            && matches!(d.ty.kind(),ty::Tuple(f) if f.len()==2 && wide_type(f[0])==Some(0) && f[1].is_bool())
        {
            if next >= 64 {
                return None;
            }
            flags[i] = Some(next as u32);
            next += 1;
            types.push(0);
        } else {
            types.push(wide_type(d.ty)?);
        }
    }
    // Checked MIR pairs share the value slot with their first field.
    // The flag has its own live interval and can outlive the value.
    let source = |x: &Operand<'tcx>| {
        if let Operand::Copy(p) | Operand::Move(p) = x {
            if let Some(flag) = flags[p.local.index()] {
                let [ProjectionElem::Field(f, _)] = p.projection[..] else {
                    return None;
                };
                return Some((
                    if f.index() == 0 {
                        p.local.index() as u32
                    } else {
                        flag
                    },
                    0u128,
                ));
            }
        }
        wide_source(x)
    };
    // Keep the compact one- and two-argument format. Larger signatures
    // carry one validated type per argument following the instruction stream.
    let abi = if body.arg_count > 2 {
        2
    } else {
        body.args_iter()
            .fold(1, |word, a| word | (types[a.index()] << (8 * a.index())))
    } | MIR_BLOCK;
    let mut plan = vec![8, 0, body.arg_count as u32, abi, 0];
    let mut checks = 0;
    for bb in body.basic_blocks.iter() {
        let block_start = plan.len();
        for stmt in &bb.statements {
            let a = match &stmt.kind {
                StatementKind::StorageLive(_)
                | StatementKind::StorageDead(_)
                | StatementKind::StorageAlloc(_) => continue,
                StatementKind::Assign(a) => a,
                _ => return None,
            };
            let dst = slot(a.0)? | (types[a.0.local.index()] << 8);
            if let Some(flag) = flags[a.0.local.index()] {
                let Rvalue::BinaryOp(op, args) = &a.1 else {
                    return None;
                };
                let lhs = args.0.ty(&body.local_decls, tcx);
                if wide_type(lhs)? != 0 || plan[1] as usize + 2 > MAX_OPS {
                    return None;
                }
                let signed = u32::from(matches!(lhs.kind(), ty::Int(_)));
                let (check, arith) = match op {
                    BinOp::AddWithOverflow => (35 + 2 * signed, 1),
                    BinOp::SubWithOverflow => (36 + 2 * signed, 2),
                    BinOp::MulWithOverflow => (33 + signed, 6),
                    _ => return None,
                };
                let (l, x) = source(&args.0)?;
                let (r, y) = source(&args.1)?;
                for (code, out) in [(check, flag), (arith, dst)] {
                    plan.extend([code, out, l, r]);
                    for value in [x, y] {
                        plan.extend((0..4).map(|j| (value >> (32 * j)) as u32));
                    }
                    plan[1] += 1;
                }
                continue;
            }
            let signed = matches!(body.local_decls[a.0.local].ty.kind(), ty::Int(_));
            let (op, (left, x), (right, y)) = match &a.1 {
                Rvalue::BinaryOp(op, args) => (
                    match op {
                        BinOp::Div => {
                            if signed {
                                12
                            } else {
                                10
                            }
                        }
                        BinOp::Rem => {
                            if signed {
                                13
                            } else {
                                11
                            }
                        }
                        BinOp::Eq => 14,
                        BinOp::Ne => 17,
                        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                            let relation = match op {
                                BinOp::Lt => 18,
                                BinOp::Le => 19,
                                BinOp::Gt => 20,
                                _ => 21,
                            };
                            let lhs = match &args.0 {
                                Operand::Constant(c) => c.const_.ty(),
                                _ => {
                                    body.local_decls
                                        [Local::from_usize(operand(&args.0)?.0 as usize)]
                                    .ty
                                }
                            };
                            let is_signed = matches!(lhs.kind(), ty::Int(_));
                            relation + 4 * u32::from(is_signed)
                        }
                        _ => wide_op(*op, signed)?,
                    },
                    wide_source(&args.0)?,
                    wide_source(&args.1)?,
                ),
                Rvalue::UnaryOp(UnOp::Not, v) => (
                    5,
                    source(v)?,
                    (
                        255,
                        if body.local_decls[a.0.local].ty.is_bool() {
                            1
                        } else {
                            u128::MAX
                        },
                    ),
                ),
                Rvalue::UnaryOp(UnOp::Neg, v) => (2, (255, 0), wide_source(v)?),
                Rvalue::Use(v, _) | Rvalue::Cast(CastKind::IntToInt, v, _) => {
                    (1, source(v)?, (255, 0))
                }
                _ => return None,
            };
            if plan[1] as usize >= MAX_OPS {
                return None;
            }
            plan.extend([op, dst, left, right]);
            for value in [x, y] {
                plan.extend((0..4).map(|i| (value >> (32 * i)) as u32));
            }
            plan[1] += 1;
        }
        match &bb.terminator.kind {
            TerminatorKind::Return => {
                plan.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
                plan[1] += 1;
            }
            TerminatorKind::Goto { target, .. } => {
                plan.extend([
                    26,
                    0,
                    255,
                    255,
                    target.index() as u32 | MIR_BLOCK,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ]);
                plan[1] += 1;
            }
            TerminatorKind::Call {
                func: Operand::Constant(f),
                args,
                destination,
                target: Some(to),
                unwind: UnwindAction::Unreachable,
                ..
            } => {
                let ty::FnDef(did, _) = f.const_.ty().kind() else {
                    return None;
                };
                tcx.intrinsic(did)?;
                let t = destination.ty(&body.local_decls, tcx).ty;
                if !(tcx.item_name(did).as_str() == "cold_path" && args.is_empty() && t.is_unit()) {
                    let input = args.first()?.node.ty(&body.local_decls, tcx);
                    if wide_type(input)? != 0 {
                        return None;
                    }
                    let intrinsic = integer_intrinsic(tcx, did)?;
                    // The wide stream maps scalar bit ops 54..=60 to 39..=45.
                    // Saturation occupies 29..=30, then 31..=32 for signed pairs.
                    let rhs = || args[1].node.ty(&body.local_decls, tcx);
                    let code = match (intrinsic, args.len()) {
                        (61 | 62, 2) if t == input && rhs() == input => {
                            intrinsic - 32 + 2 * u32::from(matches!(t.kind(), ty::Int(_)))
                        }
                        (54 | 55, 2) if t == input && rhs() == tcx.types.u32 => intrinsic - 15,
                        (56 | 60, 1) if t == input => intrinsic - 15,
                        (57..=59, 1) if t == tcx.types.u32 => intrinsic - 15,
                        _ => return None,
                    };
                    let (l, x) = source(&args[0].node)?;
                    let (r, y) = if args.len() == 2 {
                        source(&args[1].node)?
                    } else {
                        (255, 0)
                    };
                    plan.extend([code, slot(*destination)?, l, r]);
                    for value in [x, y] {
                        plan.extend((0..4).map(|j| (value >> (32 * j)) as u32));
                    }
                    plan[1] += 1;
                }
                plan.extend([
                    26,
                    0,
                    255,
                    255,
                    to.index() as u32 | MIR_BLOCK,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ]);
                plan[1] += 1;
            }
            TerminatorKind::SwitchInt { discr, targets } => {
                let source = source(discr)?.0;
                if source >= 64 {
                    return None;
                }
                // A miss tries the next case. The last miss jumps to otherwise.
                let first = plan[1];
                for (value, target) in targets.iter() {
                    let value = extend_literal(value, wide_type(discr.ty(&body.local_decls, tcx))?);
                    if plan[1] as usize >= MAX_OPS {
                        return None;
                    }
                    plan.extend([
                        27,
                        0,
                        source,
                        255,
                        target.index() as u32 | MIR_BLOCK,
                        plan[1] + 1,
                        0,
                        0,
                    ]);
                    plan.extend((0..4).map(|i| (value >> (32 * i)) as u32));
                    plan[1] += 1;
                }
                if first == plan[1] {
                    return None;
                }
                let last = plan.len() - 7;
                plan[last] = targets.otherwise().index() as u32 | MIR_BLOCK;
            }
            TerminatorKind::Assert {
                cond,
                expected: false,
                msg,
                target,
                unwind: UnwindAction::Continue | UnwindAction::Unreachable,
                ..
            } => {
                let kind = match &**msg {
                    AssertKind::DivisionByZero(_) => 26,
                    AssertKind::RemainderByZero(_) => 27,
                    AssertKind::Overflow(BinOp::Add, ..) => 40,
                    AssertKind::Overflow(BinOp::Sub, ..) => 41,
                    AssertKind::Overflow(BinOp::Mul, ..) => 42,
                    AssertKind::OverflowNeg(..) => 45,
                    AssertKind::Overflow(BinOp::Div, ..) => 43,
                    AssertKind::Overflow(BinOp::Rem, ..) => 44,
                    _ => return None,
                };
                let flag = source(cond)?.0;
                checks += 1;
                if flag >= 64 || checks > MAX_SITES || plan[1] as usize + 2 > MAX_OPS {
                    return None;
                }
                let pos = bb.terminator.source_info.span.source_callsite().lo().0;
                plan.extend([15, flag, flag, 255, 0, 0, 0, 0, kind, pos, 0, 0]);
                plan.extend([
                    26,
                    0,
                    255,
                    255,
                    target.index() as u32 | MIR_BLOCK,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ]);
                plan[1] += 2;
            }
            _ => return None,
        }
        plan[block_start + 1] |= MIR_BLOCK;
        if plan[1] as usize > MAX_OPS {
            return None;
        }
    }
    if abi == (2 | MIR_BLOCK) {
        plan.extend_from_slice(&types[1..=body.arg_count]);
    }
    Some(plan)
}

fn wide_leaf(body: &Body<'_>, bb: &BasicBlockData<'_>) -> Option<Vec<u32>> {
    let t = body.return_ty();
    let mut stmts = bb.statements.iter().filter(|s| {
        !matches!(
            s.kind,
            StatementKind::StorageLive(_) | StatementKind::StorageDead(_)
        )
    });
    let first = stmts.next()?;
    let (mask, stmt) = match stmts.next() {
        Some(last) => (Some(first), last),
        None => (None, first),
    };
    if stmts.next().is_some() {
        return None;
    }
    let StatementKind::Assign(assign) = &stmt.kind else {
        return None;
    };
    let (dst, Rvalue::BinaryOp(op, args)) = &**assign else {
        return None;
    };
    if slot(*dst)? != 0 || operand(&args.0)?.0 != 1 {
        return None;
    }
    let kind = wide_op(*op, matches!(t.kind(), ty::Int(_)))?;
    let mut source = 2;
    if body.arg_count == 2 {
        let rhs = body.local_decls[Local::from_usize(2)].ty;
        if rhs != t && !(kind >= 7 && matches!(rhs.kind(), ty::Uint(ty::UintTy::U32))) {
            return None;
        }
    }
    // wrapping_shl/shr inline a mask before the unchecked operation.
    if let Some(mask) = mask {
        let StatementKind::Assign(pre) = &mask.kind else {
            return None;
        };
        let (tmp, Rvalue::BinaryOp(BinOp::BitAnd, pair)) = &**pre else {
            return None;
        };
        source = slot(*tmp)?;
        if kind < 7
            || body.arg_count != 2
            || source <= 2
            || operand(&pair.0)?.0 != 2
            || operand(&pair.1)? != (255, 127)
        {
            return None;
        }
    }
    let value = match &args.1 {
        Operand::Constant(c) if body.arg_count == 1 => {
            c.const_.try_to_scalar_int()?.to_bits_unchecked()
        }
        rhs if body.arg_count == 2 && operand(rhs)?.0 == source => 0,
        _ => return None,
    };
    let mut plan = vec![7, kind, body.arg_count as u32, 0, 0];
    plan.extend((0..4).map(|i| (value >> (32 * i)) as u32));
    Some(plan)
}

// Only flatten an explicit ABI guarantee. A wrapper with drop glue or a
// second field needs the full aggregate and ownership paths.
fn word_base<'tcx>(tcx: TyCtxt<'tcx>, t: ty::Ty<'tcx>) -> ty::Ty<'tcx> {
    if let ty::Adt(def, _) = t.kind() {
        if def.is_struct() && def.repr().transparent() && def.destructor(tcx).is_none() {
            let fields = &def.non_enum_variant().fields;
            if fields.len() == 1 {
                let env = ty::TypingEnv::fully_monomorphized();
                let Ok(layout) = tcx.layout_of(env.as_query_input(t)) else {
                    return t;
                };
                let inner = layout.field(&ty::layout::LayoutCx::new(tcx, env), 0).ty;
                if inner.is_integral() && matches!(flags(inner), Some(0 | 0x100 | 0x200 | 0x300)) {
                    return inner;
                }
            }
        }
    }
    t
}

fn integer_word<'tcx>(tcx: TyCtxt<'tcx>, t: ty::Ty<'tcx>) -> bool {
    let t = word_base(tcx, t);
    t.is_integral() && matches!(flags(t), Some(0 | 0x100 | 0x200 | 0x300))
}

pub fn tagged_word<'tcx>(tcx: TyCtxt<'tcx>, t: ty::Ty<'tcx>) -> bool {
    let ty::Adt(def, args) = t.kind() else {
        return false;
    };
    let word = |i| integer_word(tcx, args.type_at(i));
    (tcx.is_diagnostic_item(rustc_span::sym::Option, def.did()) && word(0))
        || (tcx.is_diagnostic_item(rustc_span::sym::Result, def.did()) && word(0) && word(1))
}

// The residual of Result<T, E> has only one inhabited variant, Err(E).
// In a local it needs just the payload. Its discriminant is always one.
fn residual<'tcx>(tcx: TyCtxt<'tcx>, t: ty::Ty<'tcx>) -> bool {
    matches!(t.kind(),ty::Adt(def,args)
        if tcx.is_diagnostic_item(rustc_span::sym::Result,def.did())
        && args.type_at(0).is_never() && integer_word(tcx,args.type_at(1)))
}

// Folded enum constants may leave the payload of None uninitialised.
// Inspect only the active variant, never the raw allocation.
fn tagged_constant<'tcx>(tcx: TyCtxt<'tcx>, c: &ConstOperand<'tcx>) -> Option<(u64, u64)> {
    let Const::Val(val, t) = c.const_ else {
        return None;
    };
    let parts = tcx.try_destructure_mir_constant_for_user_output(val, t)?;
    match (parts.variant?.index(), parts.fields) {
        (0, []) => Some((0, 0)),
        (v @ 0..=1, [(x, _)]) => Some((
            v as u64,
            x.try_to_scalar_int()?.to_bits_unchecked().try_into().ok()?,
        )),
        _ => None,
    }
}

pub fn lower<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>, targets: &[String]) -> Option<Vec<u32>> {
    translate(tcx, body, 0, targets, false, &[None; 5])
}

// Field descriptors omit the argument number until the ABI slots are assigned.
// Layout is tag, Ok payload, Err payload. Padding is never copied.
type Indirect = [Option<[u32; 3]>; 5];

pub fn indirect_results<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    targets: &[String],
    modes: &[&rustc_target::callconv::PassMode],
) -> Option<Vec<u32>> {
    use rustc_abi::{TagEncoding, Variants};
    use rustc_target::callconv::PassMode;
    let mut fields: Indirect = [None; 5];
    if modes.len() != body.arg_count + 1 || modes.len() > fields.len() {
        return None;
    }
    let env = ty::TypingEnv::fully_monomorphized();
    let cx = ty::layout::LayoutCx::new(tcx, env);
    for (i, mode) in modes.iter().enumerate() {
        let t = body.local_decls[Local::from_usize(i)].ty;
        match mode {
            PassMode::Direct(_) if integer_word(tcx, t) || t.is_bool() => continue,
            PassMode::Pair(..) if tagged_word(tcx, t) => continue,
            PassMode::Indirect { .. } if tagged_word(tcx, t) => {}
            _ => return None,
        }
        let ty::Adt(def, args) = t.kind() else {
            return None;
        };
        if !tcx.is_diagnostic_item(rustc_span::sym::Result, def.did()) {
            return None;
        }
        let l = tcx.layout_of(env.as_query_input(t)).ok()?;
        let Variants::Multiple {
            tag,
            tag_field,
            tag_encoding: TagEncoding::Direct,
            variants,
        } = &l.variants
        else {
            return None;
        };
        if variants.len() != 2 || tag.size(&tcx).bytes() != 4 || l.size.bytes() != 16 {
            return None;
        }
        let mut slots = [0x80000000u32; 3];
        slots[0] |= 16 | (l.fields.offset(tag_field.index()).bytes() as u32) << 8;
        for (v, _) in variants.iter_enumerated() {
            let offset = l.for_variant(&cx, v).fields.offset(0).bytes();
            slots[v.index() + 1] |=
                memory_width(word_base(tcx, args.type_at(v.index())))? | (offset as u32) << 8;
        }
        fields[i] = Some(slots);
    }
    if !fields.iter().any(Option::is_some) {
        return None;
    }
    translate(tcx, body, 0, targets, false, &fields)
}
pub fn destructor<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    targets: &[String],
) -> Option<Vec<u32>> {
    if body.arg_count != 1 || !body.return_ty().is_unit() {
        return None;
    }
    crate::cleanup::non_unwinding(tcx, body, targets)?;
    translate(tcx, body, 0, targets, true, &[None; 5])
}
fn translate<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    depth: u8,
    targets: &[String],
    dropping: bool,
    indirect: &Indirect,
) -> Option<Vec<u32>> {
    if depth > 3 {
        return None;
    }
    let mut next_label = body.basic_blocks.len() as u32;
    if body.arg_count > 4 || body.local_decls.len() > 59 || body.basic_blocks.len() > MAX_LABELS {
        return None;
    }
    // Reserve slots 60..63 for the second components of ABI pairs.
    let paired = (1..=body.arg_count).any(|i| pair(body, i));
    let mut locals = body.local_decls.len() as u32;
    let tagged_arg = |i: usize| {
        depth == 0
            && i > 0
            && i <= body.arg_count
            && tagged_word(tcx, body.local_decls[Local::from_usize(i)].ty)
    };
    let return_tag = if depth == 0 && tagged_word(tcx, body.return_ty()) {
        // Local 0 carries the payload. Reserve a second virtual local for RAX.
        locals = locals.max(5);
        let tag = locals;
        locals += 1;
        Some(tag)
    } else {
        None
    };
    let sret = if indirect[0].is_some() {
        if locals >= 60 {
            return None;
        }
        let saved = locals;
        locals += 1;
        Some(saved)
    } else {
        None
    };
    let mut overflow = [None; 63];
    let mut flow = [None; 64];
    // After inlining Try::branch the selected path often consumes the payload
    // directly. Keep a tag write only if a discriminant read survives.
    let mut read_tag = [false; 64];
    for stmt in body.basic_blocks.iter().flat_map(|bb| &bb.statements) {
        if let StatementKind::Assign(a) = &stmt.kind {
            if let Rvalue::Discriminant(p) = &a.1 {
                read_tag[p.local.index()] = true;
            }
        }
    }
    let mut guards = Vec::new();
    let mut aliases = [false; 64];
    for (i, decl) in body.local_decls.iter().enumerate() {
        if ((body.return_ty().is_unit() || return_tag.is_some()) && i == 0)
            || tagged_arg(i)
            || (i > body.arg_count && decl.ty.is_unit())
        {
            continue;
        }
        if i > body.arg_count && residual(tcx, decl.ty) {
            continue;
        }
        if let ty::Adt(def, args) = decl.ty.kind() {
            if i > body.arg_count
                && def.is_enum()
                && def.variants().len() == 2
                && tcx.lang_items().cf_continue_variant()
                    == Some(def.variants().iter().next()?.def_id)
            {
                let br = args.type_at(0);
                if locals >= 60
                    || !integer_word(tcx, args.type_at(1))
                    || !(residual(tcx, br)
                        || matches!(br.kind(),ty::Adt(d,a)
                    if tcx.is_diagnostic_item(rustc_span::sym::Option,d.did()) && a.type_at(0).is_never()))
                {
                    return None;
                }
                flow[i] = Some(locals);
                locals += 1;
                continue;
            }
        }
        if dropping && i > 1 && decl.ty.is_ref() {
            aliases[i] = true;
            continue;
        }
        if i > body.arg_count
            && matches!(decl.ty.kind(),ty::Adt(def,_) if def.is_struct() && def.destructor(tcx).is_some())
        {
            if guards.len() == 3 || depth != 0 || dropping {
                return None;
            }
            let method = crate::cleanup::method(tcx, decl.ty)?;
            guards.push((
                Local::from_usize(i),
                targets
                    .binary_search(&tcx.symbol_name(method).name.to_string())
                    .ok()? as u64,
            ));
            continue;
        }
        if i > body.arg_count
            && matches!(decl.ty.kind(),ty::Tuple(f) if f.len()==2 && f[0].is_integral() && scalar_mode(f[0]).is_some() && f[1].is_bool())
        {
            if locals >= 59 {
                return None;
            }
            overflow[i] = Some(locals);
            locals += 1;
            continue;
        }
        if i > 0 && i <= body.arg_count && matches!(decl.ty.kind(), ty::FnPtr(..)) {
            continue;
        }
        if (pair(body, i)) || (i > body.arg_count && decl.ty.is_never()) {
            continue;
        }
        if let ty::Ref(_, t, m) = decl.ty.kind() {
            if i == 0 || (i > body.arg_count && m.is_mut()) || t.is_bool() {
                return None;
            }
            if i <= body.arg_count
                && matches!(t.kind(),ty::Adt(def,_) if def.is_struct() && !def.repr().packed())
            {
                continue;
            }
            flags(t)?;
        } else if i > body.arg_count
            && matches!(decl.ty.kind(),ty::Adt(def,args)
            if tcx.is_diagnostic_item(rustc_span::sym::Option,def.did()) && args.type_at(0)==tcx.types.u32)
        {
            // Optimised Range::next can retain a Some payload without a tag test.
            continue;
        } else {
            scalar_mode(word_base(tcx, decl.ty))?;
        }
    }
    if dropping {
        let ty::Ref(_, record, _) = body.local_decls[Local::from_usize(1)].ty.kind() else {
            return None;
        };
        crate::cleanup::element(tcx, record)?;
    }
    let mode = |x: &Operand<'tcx>| scalar_mode(word_base(tcx, x.ty(&body.local_decls, tcx)));
    let place = |p: Place<'tcx>| {
        let i = p.local.index();
        match p.projection[..] {
            [] if !tagged_arg(i) && flow[i].is_none() => Some(i as u32),
            [ProjectionElem::Field(f, _)]
                if f.index() == 0
                    && word_base(tcx, body.local_decls[p.local].ty)
                        != body.local_decls[p.local].ty =>
            {
                Some(i as u32)
            }
            [ProjectionElem::Downcast(_, _), ProjectionElem::Field(f, _)]
                if flow[i].is_some() && f.index() == 0 =>
            {
                Some(i as u32)
            }
            [ProjectionElem::Downcast(_, _), ProjectionElem::Field(f, _)]
                if tagged_arg(i) && f.index() == 0 =>
            {
                Some(64 - i as u32)
            }
            [ProjectionElem::Field(f, _)] if overflow[i].is_some() => {
                if f.index() == 0 {
                    Some(i as u32)
                } else {
                    overflow[i]
                }
            }
            [ProjectionElem::Field(f, _)] if pair(body, i) && f.index() < 2 => {
                Some(if f.index() == 0 {
                    i as u32
                } else {
                    64 - i as u32
                })
            }
            [ProjectionElem::Deref, ProjectionElem::Field(field, t)]
                if i > 0 && i <= body.arg_count =>
            {
                let ty::Ref(_, record, _) = body.local_decls[p.local].ty.kind() else {
                    return None;
                };
                if !matches!(record.kind(),ty::Adt(def,_) if def.is_struct() && !def.repr().packed())
                    || t.is_bool()
                {
                    return None;
                }
                let layout = tcx
                    .layout_of(ty::TypingEnv::fully_monomorphized().as_query_input(record))
                    .ok()?;
                let offset = layout.fields.offset(field.index()).bytes();
                if offset > 0x7fffff {
                    return None;
                }
                let width = if dropping && t.is_ref() {
                    32
                } else {
                    memory_width(t)?
                };
                Some(0x80000000 | (offset as u32) << 8 | width | i as u32)
            }
            [ProjectionElem::Deref] if aliases[i] => {
                // The allocator tracks the local pointer through both reads and stores.
                let wide = match memory_width(p.ty(&body.local_decls, tcx).ty)? {
                    16 => 0,
                    32 => 64,
                    _ => return None,
                };
                Some(0x40000000 | wide | i as u32)
            }
            [ProjectionElem::Deref]
                if i > 0 && i <= body.arg_count && body.local_decls[p.local].ty.is_ref() =>
            {
                let width = memory_width(p.ty(&body.local_decls, tcx).ty)?;
                Some(0x80000000 | i as u32 | width)
            }
            [ProjectionElem::Downcast(_, v), ProjectionElem::Field(f, _)]
                if v.index() == 1 && f.index() == 0 =>
            {
                Some(i as u32)
            }
            _ => None,
        }
    };
    let value = |x: &Operand<'tcx>| match x {
        Operand::Copy(p) | Operand::Move(p) => Some((place(*p)?, 0)),
        _ => operand(x),
    };
    let mut params = 0u32;
    let mut incoming = Vec::new();
    incoming.extend(sret);
    for i in 1..=body.arg_count {
        if incoming.len() < 4
            && body.local_decls[Local::from_usize(i)]
                .ty
                .is_floating_point()
        {
            params |= 1 << (8 + incoming.len());
        }
        incoming.push(i as u32);
        if pair(body, i) || (tagged_arg(i) && indirect[i].is_none()) {
            incoming.push(64 - i as u32);
        }
    }
    params |= incoming.len().min(4) as u32;
    let mut words = vec![6, 0, params, body.basic_blocks.len() as u32, 0];
    let mut emit = |op: u32, d: u32, (a, x): (u32, u64), (b, y): (u32, u64)| {
        words.extend([
            op,
            d,
            a,
            b,
            x as u32,
            (x >> 32) as u32,
            y as u32,
            (y >> 32) as u32,
        ]);
    };
    let zero = (255, 0);
    // Consume each incoming slot before overwriting it with a later argument.
    for (i, dst) in incoming.into_iter().enumerate() {
        let src = i as u32 + 1;
        if src > 8 {
            return None;
        }
        if let Some([tag, ok, err]) = indirect.get(dst as usize).copied().flatten() {
            // Read only the active arm before replacing its pointer with the tag.
            let src = if src > 4 {
                emit(37, dst, (255, src as u64), zero);
                dst
            } else {
                src
            };
            let payload = 64 - dst;
            emit(21, next_label, (tag | src, 0), (255, 1));
            emit(257, payload, (ok | src, 0), zero);
            emit(20, next_label + 1, zero, zero);
            emit(0, next_label, zero, zero);
            emit(257, payload, (err | src, 0), zero);
            emit(0, next_label + 1, zero, zero);
            next_label += 2;
            emit(1, dst, (tag | src, 0), zero);
        } else if src > 4 {
            emit(37, dst, (255, src as u64), zero);
        } else if src != dst {
            emit(257, dst, (src, 0), zero);
        }
    }
    for a in body.args_iter() {
        if body.local_decls[a].ty.is_bool() || tagged_arg(a.index()) {
            emit(5, a.index() as u32, (a.index() as u32, 0), (255, 1));
        } else if let Some(width @ (0x800 | 0x1000)) = scalar_mode(body.local_decls[a].ty) {
            emit(1 | width, a.index() as u32, (a.index() as u32, 0), zero);
        }
    }
    let mut protected = false;
    let mut needs_handler = false;
    for (id, bb) in body.basic_blocks.iter().enumerate() {
        if protected {
            emit(45, 0, zero, zero);
            protected = false;
        }
        emit(0, id as u32, zero, zero);
        if bb.is_cleanup {
            if guards.is_empty() {
                return None;
            }
            continue;
        }
        let mut refs = [None; 63];
        for stmt in &bb.statements {
            if let Some(tag) = return_tag {
                match &stmt.kind {
                    StatementKind::Assign(a) if a.0.local == RETURN_PLACE => {
                        if a.0.as_local() != Some(RETURN_PLACE) {
                            return None;
                        }
                        let (variant, payload) = match &a.1 {
                            Rvalue::Use(Operand::Constant(c), _) => {
                                let (v, bits) = tagged_constant(tcx, c)?;
                                (v, (255, bits))
                            }
                            Rvalue::Use(Operand::Copy(p) | Operand::Move(p), _)
                                if p.as_local().is_some() && tagged_arg(p.local.index()) =>
                            {
                                let src = p.local.index() as u32;
                                emit(257, 0, (64 - src, 0), zero);
                                emit(257, tag, (src, 0), zero);
                                continue;
                            }
                            Rvalue::Aggregate(k, fields) => {
                                let AggregateKind::Adt(_, v, ..) = **k else {
                                    return None;
                                };
                                match (v.index(), fields.raw.as_slice()) {
                                    (0, []) => (0, zero),
                                    (n @ 0..=1, [v]) => (n as u64, value(v)?),
                                    _ => return None,
                                }
                            }
                            _ => return None,
                        };
                        emit(257, 0, payload, zero);
                        emit(1, tag, (255, variant), zero);
                        continue;
                    }
                    StatementKind::SetDiscriminant {
                        place,
                        variant_index,
                    } if place.as_local() == Some(RETURN_PLACE) && variant_index.index() == 0 => {
                        emit(257, 0, zero, zero);
                        emit(1, tag, zero, zero);
                        continue;
                    }
                    _ => {}
                }
            }
            let pair = match &stmt.kind {
                StatementKind::Assign(pair) => pair,
                StatementKind::Intrinsic(intrinsic)
                    if matches!(**intrinsic, NonDivergingIntrinsic::Assume(_)) =>
                {
                    continue
                }
                StatementKind::StorageLive(_)
                | StatementKind::StorageDead(_)
                | StatementKind::StorageAlloc(_)
                | StatementKind::Nop => continue,
                _ => return None,
            };
            if body.return_ty().is_unit()
                && pair.0.as_local() == Some(RETURN_PLACE)
                && matches!(pair.1, Rvalue::Use(Operand::Constant(_), _))
            {
                continue;
            }
            if dropping && pair.0.local.index() == 1 {
                return None;
            }
            if dropping && pair.0.as_local().is_some_and(|l| aliases[l.index()]) {
                let Rvalue::Use(Operand::Copy(src) | Operand::Move(src), _) = &pair.1 else {
                    return None;
                };
                if !((src.local.index() == 1
                    && matches!(
                        src.projection[..],
                        [ProjectionElem::Deref, ProjectionElem::Field(..)]
                    ))
                    || src.as_local().is_some_and(|l| aliases[l.index()]))
                {
                    return None;
                }
                emit(257, pair.0.local.index() as u32, (place(*src)?, 0), zero);
                continue;
            }
            if let Some(index) = guards.iter().position(|g| pair.0.as_local() == Some(g.0)) {
                let Rvalue::Aggregate(_, fields) = &pair.1 else {
                    return None;
                };
                if fields.len() != 1 {
                    return None;
                }
                emit(41, 0, operand(&fields.raw[0])?, (255, index as u64));
                continue;
            }
            if paired {
                if let Some(idx) = index(pair.0, body) {
                    let Rvalue::Use(x, _) = &pair.1 else {
                        return None;
                    };
                    emit(
                        24 | mode(x)? | (pair.0.local.index() as u32) << 16,
                        0,
                        (idx, 0),
                        value(x)?,
                    );
                    continue;
                }
            }
            if let Some(tag) = flow[pair.0.local.index()] {
                pair.0.as_local()?;
                let Rvalue::Aggregate(kind, fields) = &pair.1 else {
                    return None;
                };
                let AggregateKind::Adt(_, v, ..) = **kind else {
                    return None;
                };
                let [x] = fields.raw.as_slice() else {
                    return None;
                };
                emit(257, pair.0.local.index() as u32, value(x)?, zero);
                if read_tag[pair.0.local.index()] {
                    emit(257, tag, (255, v.index() as u64), zero);
                }
                continue;
            }
            let d = place(pair.0)?;
            if residual(tcx, pair.0.ty(&body.local_decls, tcx).ty) {
                let x = match &pair.1 {
                    Rvalue::Aggregate(_, fields) if fields.len() == 1 => &fields.raw[0],
                    Rvalue::Use(x, _) => x,
                    _ => return None,
                };
                emit(257, d, value(x)?, zero);
                continue;
            }
            match &pair.1 {
                Rvalue::Discriminant(p)
                    if p.as_local().is_some() && residual(tcx, body.local_decls[p.local].ty) =>
                {
                    emit(257, d, (255, 1), zero);
                }
                Rvalue::Discriminant(p)
                    if p.as_local().is_some() && flow[p.local.index()].is_some() =>
                {
                    emit(257, d, (flow[p.local.index()]?, 0), zero);
                }
                Rvalue::Discriminant(p)
                    if p.as_local().is_some() && tagged_arg(p.local.index()) =>
                {
                    emit(257, d, (p.local.index() as u32, 0), zero);
                }
                Rvalue::UnaryOp(UnOp::PtrMetadata, Operand::Copy(p) | Operand::Move(p))
                    if pair_component(body, *p) =>
                {
                    emit(257, d, (64 - slot(*p)?, 0), zero);
                }
                Rvalue::Use(x @ (Operand::Copy(p) | Operand::Move(p)), _)
                    if paired && index(*p, body).is_some() =>
                {
                    if d >= 59 {
                        return None;
                    }
                    emit(
                        23 | mode(x)? | (p.local.index() as u32) << 16,
                        d,
                        (index(*p, body)?, 0),
                        zero,
                    );
                }
                Rvalue::Aggregate(kind, fields) if fields.len() == 1 => {
                    let t = pair.0.ty(&body.local_decls, tcx).ty;
                    if word_base(tcx, t) != t {
                        let x = &fields.raw[0];
                        emit(1 | mode(x)?, d, value(x)?, zero);
                        continue;
                    }
                    let AggregateKind::Adt(def, v, ..) = **kind else {
                        return None;
                    };
                    if !tcx.is_diagnostic_item(rustc_span::sym::Option, def) || v.index() != 1 {
                        return None;
                    }
                    emit(1, d, value(&fields.raw[0])?, zero);
                }
                Rvalue::Ref(_, BorrowKind::Shared, src) => {
                    if d <= body.arg_count as u32 || d >= 59 {
                        return None;
                    }
                    refs[d as usize] =
                        Some((slot(*src)?, flags(src.ty(&body.local_decls, tcx).ty)?));
                }
                Rvalue::Use(x, _) => emit(1 | mode(x)?, d, value(x)?, zero),
                Rvalue::Cast(CastKind::IntToInt, x, t) => {
                    let src = mode(x)?;
                    let dst = scalar_mode(*t)?;
                    if src >= 0x800
                        && matches!(x.ty(&body.local_decls, tcx).kind(), ty::Int(_))
                        && (dst < 0x800 || dst > src)
                    {
                        emit(30 | src, d, value(x)?, zero);
                        if dst == 0x1000 {
                            emit(1 | dst, d, (d, 0), zero);
                        }
                        continue;
                    }
                    if dst >= 0x800 {
                        emit(1 | dst, d, value(x)?, zero);
                        continue;
                    }
                    let sign_extend = src == 0x200 && dst & 0x100 != 0;
                    emit(
                        if sign_extend {
                            30
                        } else {
                            1 | (src & dst & 0x100)
                        },
                        d,
                        value(x)?,
                        zero,
                    );
                }
                Rvalue::UnaryOp(op, x) => {
                    let code = match op {
                        UnOp::Neg => 11,
                        UnOp::Not if x.ty(&body.local_decls, tcx).is_bool() => 12,
                        UnOp::Not => 10,
                        _ => return None,
                    };
                    emit(code | mode(x)?, d, value(x)?, zero);
                }
                Rvalue::BinaryOp(op, args) => {
                    let mut m = mode(&args.0)?;
                    // Slots hold zero-extended bits. Only operations which
                    // interpret the sign need the signed instruction flag.
                    if m >= 0x800 && matches!(args.0.ty(&body.local_decls, tcx).kind(), ty::Int(_))
                    {
                        m |= 0x200;
                    }
                    if matches!(
                        op,
                        BinOp::AddWithOverflow | BinOp::SubWithOverflow | BinOp::MulWithOverflow
                    ) {
                        let flag = overflow[pair.0.local.index()]?;
                        let operation = match op {
                            BinOp::AddWithOverflow => 2,
                            BinOp::SubWithOverflow => 3,
                            _ => 4,
                        };
                        let (a, b) = (value(&args.0)?, value(&args.1)?);
                        emit((operation + 32) | m, flag, a, b);
                        emit(operation | m, d, a, b);
                        continue;
                    }
                    let code = binary(*op, m)?;
                    emit(code | m, d, value(&args.0)?, value(&args.1)?);
                }
                _ => return None,
            }
        }
        if let TerminatorKind::Call {
            unwind: UnwindAction::Cleanup(edge),
            ..
        }
        | TerminatorKind::Assert {
            unwind: UnwindAction::Cleanup(edge),
            ..
        } = bb.terminator.kind
        {
            for index in crate::cleanup::edge(body, edge, &guards)? {
                emit(44, 0, zero, (255, index as u64));
            }
            protected = true;
            needs_handler = true;
        }
        if return_tag.is_some()
            && matches!(&bb.terminator.kind,TerminatorKind::Call{destination,..} if destination.local==RETURN_PLACE)
        {
            return None;
        }
        // A trait declaration can be external while its concrete implementation
        // belongs to this crate. Dispatch on the resolved item, not the trait name.
        let env = ty::TypingEnv::fully_monomorphized();
        let local_call = match &bb.terminator.kind {
            TerminatorKind::Call {
                func: Operand::Constant(f),
                target: Some(_),
                ..
            } => match f.const_.ty().kind() {
                ty::FnDef(did, types)
                    if matches!(tcx.def_kind(did), rustc_hir::def::DefKind::AssocFn)
                        || (did.is_local()
                            && matches!(tcx.def_kind(did), rustc_hir::def::DefKind::Fn)) =>
                {
                    ty::Instance::try_resolve(tcx, env, did, types.skip_binder())
                        .ok()
                        .flatten()
                        .filter(|inst| {
                            inst.def_id().is_local()
                                && matches!(inst.def, ty::InstanceKind::Item(_))
                        })
                }
                _ => None,
            },
            _ => None,
        };
        match &bb.terminator.kind {
            TerminatorKind::Drop {
                place,
                target,
                unwind:
                    UnwindAction::Continue | UnwindAction::Unreachable | UnwindAction::Cleanup(_),
                ..
            } => {
                let index = guards.iter().position(|g| Some(g.0) == place.as_local())?;
                emit(42, 0, zero, (255, (guards[index].1 << 32) | index as u64));
                emit(20, target.index() as u32, zero, zero);
            }
            TerminatorKind::Return if body.return_ty().is_unit() => emit(22, 0, zero, zero),
            TerminatorKind::Call {
                func: Operand::Constant(f),
                args,
                destination,
                target: Some(to),
                unwind: UnwindAction::Unreachable,
                ..
            } if matches!(f.const_.ty().kind(), ty::FnDef(did, _) if tcx.intrinsic(did).is_some()) =>
            {
                let ty::FnDef(did, _) = f.const_.ty().kind() else {
                    return None;
                };
                // The overflow arm of saturating_mul can carry a branch hint.
                if tcx.item_name(did).as_str() == "cold_path"
                    && args.is_empty()
                    && destination.ty(&body.local_decls, tcx).ty.is_unit()
                {
                    emit(20, to.index() as u32, zero, zero);
                    continue;
                }
                let code = integer_intrinsic(tcx, did)?;
                let x = &args.first()?.node;
                let ty = x.ty(&body.local_decls, tcx);
                if !ty.is_integral() {
                    return None;
                }
                let mut width = scalar_mode(ty)? & 0x1900;
                let rhs = match (code, args.len()) {
                    (54 | 55, 2) if args[1].node.ty(&body.local_decls, tcx) == tcx.types.u32 => {
                        value(&args[1].node)?
                    }
                    (56..=60, 1) => zero,
                    (61 | 62, 2) if args[1].node.ty(&body.local_decls, tcx) == ty => {
                        if matches!(ty.kind(), ty::Int(_)) {
                            width |= 0x200;
                        }
                        value(&args[1].node)?
                    }
                    _ => return None,
                };
                emit(code | width, slot(*destination)?, value(x)?, rhs);
                emit(20, to.index() as u32, zero, zero);
            }
            TerminatorKind::Call {
                func: Operand::Constant(f),
                args,
                destination,
                target: Some(to),
                unwind,
                ..
            } if args.first().is_some_and(|a| {
                matches!(a.node.ty(&body.local_decls,tcx).kind(),
                    ty::Ref(_,t,_) if matches!(t.kind(),ty::Dynamic(..)))
            }) && !matches!(unwind, UnwindAction::Terminate(_)) =>
            {
                let ty::FnDef(did, types) = f.const_.ty().kind() else {
                    return None;
                };
                let inst = ty::Instance::try_resolve(
                    tcx,
                    ty::TypingEnv::fully_monomorphized(),
                    did,
                    types.skip_binder(),
                )
                .ok()??;
                let ty::InstanceKind::Virtual(_, entry) = inst.def else {
                    return None;
                };
                let sig = tcx.fn_sig(did).skip_binder().skip_binder();
                let receiver = operand(&args[0].node)?.0 as usize;
                if !pair(body, receiver)
                    || args.len() > 4
                    || sig.c_variadic()
                    || sig.inputs().len() != args.len()
                    || !matches!(
                        sig.abi(),
                        rustc_abi::ExternAbi::Rust | rustc_abi::ExternAbi::C { unwind: false }
                    )
                    || !matches!(
                        flags(destination.ty(&body.local_decls, tcx).ty),
                        Some(0 | 256 | 512 | 768)
                    )
                    || args[1..]
                        .iter()
                        .any(|a| !matches!(mode(&a.node), Some(0 | 256 | 512 | 768)))
                    || entry == 0
                    || entry > i32::MAX as usize / 8
                {
                    return None;
                }
                for (i, arg) in args.iter().enumerate() {
                    emit(39, 0, value(&arg.node)?, (255, i as u64));
                }
                emit(
                    38,
                    slot(*destination)?,
                    (64 - receiver as u32, 0),
                    (255, ((entry as u64) << 32) | args.len() as u64),
                );
                emit(20, to.index() as u32, zero, zero);
            }
            TerminatorKind::Call {
                func,
                args,
                destination,
                target: Some(to),
                unwind,
                ..
            } if matches!(func.ty(&body.local_decls, tcx).kind(), ty::FnPtr(..))
                && !matches!(unwind, UnwindAction::Terminate(_)) =>
            {
                let sig = func.ty(&body.local_decls, tcx).fn_sig(tcx).skip_binder();
                if sig.abi() != rustc_abi::ExternAbi::Rust
                    || sig.c_variadic()
                    || args.len() > 4
                    || args.len() != sig.inputs().len()
                    || sig
                        .inputs()
                        .iter()
                        .any(|t| !matches!(flags(*t), Some(0 | 256 | 512 | 768)))
                    || !(sig.output().is_unit()
                        || matches!(flags(sig.output()), Some(0 | 256 | 512 | 768)))
                {
                    return None;
                }
                for (i, arg) in args.iter().enumerate() {
                    emit(39, 0, value(&arg.node)?, (255, i as u64));
                }
                emit(
                    38,
                    slot(*destination)?,
                    operand(func)?,
                    (255, args.len() as u64),
                );
                emit(20, to.index() as u32, zero, zero);
            }
            TerminatorKind::Call {
                func: Operand::Constant(f),
                args,
                target: None,
                unwind,
                ..
            } if args.len() == 1 && !matches!(unwind, UnwindAction::Terminate(_)) => {
                let ty::FnDef(did, _) = f.const_.ty().kind() else {
                    return None;
                };
                if Some(did) != tcx.lang_items().panic_fn() {
                    return None;
                }
                let Operand::Constant(msg) = &args[0].node else {
                    return None;
                };
                let Const::Val(val, _) = msg.const_ else {
                    return None;
                };
                let text = val.try_get_slice_bytes_for_diagnostics(tcx)?;
                if text.len() > 512 {
                    return None;
                }
                let pos = bb.terminator.source_info.span.source_callsite().lo().0;
                emit(31, 0, (255, pos as u64), zero);
                emit(28, 0, (255, text.len() as u64), zero);
                for chunk in text.chunks(8) {
                    let mut bytes = [0; 8];
                    bytes[..chunk.len()].copy_from_slice(chunk);
                    emit(
                        29,
                        0,
                        (255, u64::from_le_bytes(bytes)),
                        (255, chunk.len() as u64),
                    );
                }
            }
            TerminatorKind::Call {
                func: Operand::Constant(f),
                args,
                destination,
                target: Some(to),
                unwind,
                ..
            } if !matches!(unwind, UnwindAction::Terminate(_)) && local_call.is_some() => {
                let ty::FnDef(did, _) = f.const_.ty().kind() else {
                    return None;
                };
                let inst = local_call?;
                if !matches!(
                    tcx.fn_sig(did).skip_binder().skip_binder().abi(),
                    rustc_abi::ExternAbi::Rust
                ) {
                    return None;
                }
                let callee = inst
                    .try_instantiate_mir_and_normalize_erasing_regions(
                        tcx,
                        env,
                        ty::EarlyBinder::bind(tcx, tcx.instance_mir(inst.def).clone()),
                    )
                    .ok()?;
                if callee.arg_count != args.len() {
                    return None;
                }
                // A real call handles recursion and keeps the code size bounded.
                let target = tcx.symbol_name(inst).name.to_string();
                if let Ok(index) = targets.binary_search(&target) {
                    if args.len() <= 4
                        && (callee.return_ty().is_unit() || matches!(
                            flags(word_base(tcx, callee.return_ty())),
                            Some(0 | 256 | 512 | 768)
                        ))
                        && callee.args_iter().all(|a| {
                            let t=callee.local_decls[a].ty;
                            matches!(flags(word_base(tcx,t)),Some(0|256|512|768))
                            || matches!(t.kind(),ty::Ref(_,v,_) if matches!(flags(v),Some(0|256|512|768)) && !v.is_bool())
                        })
                    {
                        for (i, arg) in args.iter().enumerate() {
                            emit(39, 0, value(&arg.node)?, (255, i as u64));
                        }
                        emit(
                            40,
                            slot(*destination)?,
                            zero,
                            (255, ((index as u64) << 32) | args.len() as u64),
                        );
                        emit(20, to.index() as u32, zero, zero);
                        continue;
                    }
                }
                if dropping
                    || callee
                        .args_iter()
                        .any(|a| flags(word_base(tcx, callee.local_decls[a].ty)).is_none())
                {
                    return None;
                }
                let sub = translate(tcx, &callee, depth + 1, targets, false, &[None; 5])?;
                let base = locals;
                let remap = |id: u32| {
                    if id == 255 {
                        Some(id)
                    } else if id + base < 59 {
                        Some(id + base)
                    } else {
                        None
                    }
                };
                if (next_label + sub[3]) as usize > MAX_LABELS {
                    return None;
                }
                for (i, arg) in args.iter().enumerate() {
                    emit(
                        1 | mode(&arg.node)?,
                        remap(i as u32 + 1)?,
                        value(&arg.node)?,
                        zero,
                    );
                }
                for t in sub[5..].as_chunks::<8>().0 {
                    let op = t[0] & 255;
                    if op == 22 {
                        emit(
                            1 | flags(word_base(tcx, callee.return_ty()))?,
                            place(*destination)?,
                            (base, 0),
                            zero,
                        );
                        emit(20, to.index() as u32, zero, zero);
                        continue;
                    }
                    let d = match op {
                        0 | 20 | 21 | 25..=27 => t[1] + next_label,
                        28 | 29 | 31 | 39 => 0,
                        23 | 24 => return None,
                        _ => remap(t[1])?,
                    };
                    emit(
                        t[0],
                        d,
                        (remap(t[2])?, t[4] as u64 | ((t[5] as u64) << 32)),
                        (remap(t[3])?, t[6] as u64 | ((t[7] as u64) << 32)),
                    );
                }
                next_label += sub[3];
            }
            TerminatorKind::Assert {
                cond,
                expected,
                msg,
                target,
                unwind,
                ..
            } if !matches!(unwind, UnwindAction::Terminate(_)) => {
                let pos = bb.terminator.source_info.span.source_callsite().lo().0;
                let kind = match &**msg {
                    AssertKind::Overflow(BinOp::Add, ..) => 40,
                    AssertKind::Overflow(BinOp::Sub, ..) => 41,
                    AssertKind::Overflow(BinOp::Mul, ..) => 42,
                    AssertKind::Overflow(BinOp::Div, ..) => 43,
                    AssertKind::Overflow(BinOp::Rem, ..) => 44,
                    AssertKind::OverflowNeg(..) => 45,
                    AssertKind::Overflow(BinOp::Shl, ..) => 46,
                    AssertKind::Overflow(BinOp::Shr, ..) => 47,
                    _ => 0,
                };
                emit(31, 0, (255, pos as u64), (255, kind));
                let to = target.index() as u32;
                match &**msg {
                    _ if kind != 0 => emit(26, to, value(cond)?, (255, *expected as u64)),
                    AssertKind::BoundsCheck { len, index } if *expected => {
                        emit(25, to, value(index)?, value(len)?)
                    }
                    AssertKind::DivisionByZero(_) => {
                        emit(26, to, value(cond)?, (255, *expected as u64))
                    }
                    AssertKind::RemainderByZero(_) => {
                        emit(27, to, value(cond)?, (255, *expected as u64))
                    }
                    _ => return None,
                }
            }
            TerminatorKind::Call {
                func: Operand::Constant(f),
                args,
                destination,
                target: Some(to),
                unwind,
                ..
            } if args.len() == 2 && !matches!(unwind, UnwindAction::Cleanup(_)) => {
                let ty::FnDef(did, _) = f.const_.ty().kind() else {
                    return None;
                };
                let tr = tcx.trait_of_assoc(did)?;
                if Some(tr) != tcx.lang_items().partial_ord_trait()
                    && Some(tr) != tcx.lang_items().eq_trait()
                {
                    return None;
                }
                let code = match tcx.item_name(did).as_str() {
                    "eq" => 13,
                    "ne" => 14,
                    "lt" => 15,
                    "le" => 16,
                    "gt" => 17,
                    "ge" => 18,
                    _ => return None,
                };
                let (a, m) = refs.get(operand(&args[0].node)?.0 as usize).copied()??;
                let (b, n) = refs.get(operand(&args[1].node)?.0 as usize).copied()??;
                if m != n {
                    return None;
                }
                emit(code | m, slot(*destination)?, (a, 0), (b, 0));
                emit(20, to.index() as u32, zero, zero);
            }
            TerminatorKind::Goto { target, .. } => emit(20, target.index() as u32, zero, zero),
            TerminatorKind::Return => {
                if let Some(tag) = return_tag {
                    if let Some([field, ok, err]) = indirect[0] {
                        // Restore the hidden pointer after the last use of argument one.
                        emit(257, 1, (sret?, 0), zero);
                        emit(1, field | 1, (tag, 0), zero);
                        emit(21, next_label, (tag, 0), (255, 1));
                        emit(257, ok | 1, (0, 0), zero);
                        emit(22, 0, (1, 0), zero);
                        emit(0, next_label, zero, zero);
                        emit(257, err | 1, (0, 0), zero);
                        emit(22, 0, (1, 0), zero);
                        next_label += 1;
                    } else {
                        emit(49, 0, (tag, 0), (0, 0));
                    }
                } else {
                    emit(
                        22 | scalar_mode(word_base(tcx, body.return_ty()))?,
                        0,
                        (0, 0),
                        zero,
                    )
                }
            }
            TerminatorKind::Unreachable => emit(50, 0, zero, zero),
            TerminatorKind::SwitchInt { discr, targets } => {
                for (n, to) in targets.iter() {
                    emit(
                        21 | mode(discr)?,
                        to.index() as u32,
                        value(discr)?,
                        (255, n.try_into().ok()?),
                    );
                }
                emit(20, targets.otherwise().index() as u32, zero, zero);
            }
            _ => return None,
        }
    }
    if protected {
        emit(45, 0, zero, zero);
    }
    if needs_handler {
        for (index, (_, idx)) in guards.iter().enumerate() {
            emit(43, 0, zero, (255, (idx << 32) | index as u64));
        }
    }
    words[3] = next_label;
    words[1] = ((words.len() - 5) / 8) as u32;
    (words[1] as usize <= MAX_OPS && next_label as usize <= MAX_LABELS).then_some(words)
}

pub(crate) fn binary(op: BinOp, m: u32) -> Option<u32> {
    Some(match op {
        BinOp::Add | BinOp::AddUnchecked => 2,
        BinOp::Sub | BinOp::SubUnchecked => 3,
        BinOp::Mul | BinOp::MulUnchecked => 4,
        BinOp::Div if m & 0x400 != 0 => 19,
        BinOp::Div if m & 0x400 == 0 => 32,
        BinOp::Rem if m & 0x400 == 0 => 33,
        BinOp::BitAnd => 5,
        BinOp::BitOr => 6,
        BinOp::BitXor => 7,
        BinOp::Shl | BinOp::ShlUnchecked => 8,
        BinOp::Shr | BinOp::ShrUnchecked => 9,
        BinOp::Eq => 13,
        BinOp::Ne => 14,
        BinOp::Lt => 15,
        BinOp::Le => 16,
        BinOp::Gt => 17,
        BinOp::Ge => 18,
        _ => return None,
    })
}
