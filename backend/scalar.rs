//! A bounded, typed instruction stream for CUDA. All branch destinations are MIR block indices.
use rustc_middle::{
    mir::*,
    ty::{self, TyCtxt},
};

pub fn required() -> bool {
    std::env::var("GPUIR_GPU_ONLY").as_deref() == Ok("1")
}

fn flags(t: ty::Ty<'_>) -> Option<u32> {
    Some(match t.kind() {
        ty::Bool | ty::Uint(ty::UintTy::U32) => 0,
        ty::Int(ty::IntTy::I32) => 0x200,
        ty::Uint(ty::UintTy::U64 | ty::UintTy::Usize) => 0x100,
        ty::Int(ty::IntTy::I64 | ty::IntTy::Isize) => 0x300,
        ty::Float(ty::FloatTy::F32) => 0x400,
        ty::Float(ty::FloatTy::F64) => 0x500,
        _ => return None,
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
    if !did.is_local() {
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

pub fn pair(body: &Body<'_>) -> bool {
    body.arg_count > 0
        && match body.local_decls[Local::from_usize(1)].ty.kind() {
            ty::Tuple(f) => {
                f.len() == 2
                    && f.iter()
                        .all(|t| matches!(t.kind(), ty::Uint(ty::UintTy::U32)))
            }
            ty::Ref(_, t, _) => {
                matches!(t.kind(),ty::Slice(elem) if !elem.is_bool() && flags(elem).is_some())
            }
            _ => false,
        }
}

fn index(p: Place<'_>) -> Option<u32> {
    match p.projection[..] {
        [ProjectionElem::Deref, ProjectionElem::Index(i)] if p.local.index() == 1 => {
            Some(i.index() as u32)
        }
        _ => None,
    }
}

pub fn lower<'tcx>(tcx: TyCtxt<'tcx>, body: &Body<'tcx>) -> Option<Vec<u32>> {
    if body.arg_count > 4 || body.local_decls.len() > 14 || body.basic_blocks.len() > 32 {
        return None;
    }
    // XMM4 and XMM5 are scratch for floating-point operations. Reserve XMM3
    // for the second ABI component of the first argument when it is a pair.
    let paired = pair(body);
    if paired && (body.local_decls.len() > 11 || body.arg_count > 3) {
        return None;
    }
    for (i, decl) in body.local_decls.iter().enumerate() {
        if paired && i == 1 {
            continue;
        }
        if let ty::Ref(_, t, m) = decl.ty.kind() {
            if i == 0 || (i > body.arg_count && m.is_mut()) || t.is_bool() {
                return None;
            }
            flags(t)?;
        } else if i > body.arg_count
            && matches!(decl.ty.kind(),ty::Adt(def,args)
            if tcx.is_diagnostic_item(rustc_span::sym::Option,def.did()) && args.type_at(0)==tcx.types.u32)
        {
            // Optimised Range::next can retain a Some payload without a tag test.
            continue;
        } else {
            flags(decl.ty)?;
        }
        if i <= body.arg_count && decl.ty.is_bool() {
            return None;
        }
    }
    let mode = |x: &Operand<'tcx>| flags(x.ty(&body.local_decls, tcx));
    let place = |p: Place<'tcx>| {
        let i = p.local.index();
        match p.projection[..] {
            [] => Some(i as u32),
            [ProjectionElem::Field(f, _)] if paired && i == 1 && f.index() < 2 => {
                Some(if f.index() == 0 { 1 } else { 11 })
            }
            [ProjectionElem::Deref]
                if i > 0 && i <= body.arg_count && body.local_decls[p.local].ty.is_ref() =>
            {
                let wide = flags(p.ty(&body.local_decls, tcx).ty)? & 256 != 0;
                Some(i as u32 + if wide { 32 } else { 16 })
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
    let mut params = (body.arg_count + usize::from(paired)) as u32;
    for i in 1..=body.arg_count {
        if body.local_decls[Local::from_usize(i)]
            .ty
            .is_floating_point()
        {
            params |= 1 << (7 + i + usize::from(paired));
        }
    }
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
    if paired {
        emit(257, 11, (2, 0), zero);
        for i in 2..=body.arg_count as u32 {
            emit(257, i, (i + 1, 0), zero);
        }
    }
    for (id, bb) in body.basic_blocks.iter().enumerate() {
        emit(0, id as u32, zero, zero);
        let mut refs = [None; 14];
        for stmt in &bb.statements {
            let pair = match &stmt.kind {
                StatementKind::Assign(pair) => pair,
                StatementKind::StorageLive(_)
                | StatementKind::StorageDead(_)
                | StatementKind::Nop => continue,
                _ => return None,
            };
            if paired {
                if let Some(idx) = index(pair.0) {
                    let Rvalue::Use(x, _) = &pair.1 else {
                        return None;
                    };
                    emit(24 | mode(x)?, 0, (idx, 0), value(x)?);
                    continue;
                }
            }
            let d = place(pair.0)?;
            match &pair.1 {
                Rvalue::UnaryOp(UnOp::PtrMetadata, Operand::Copy(p) | Operand::Move(p))
                    if paired && slot(*p)? == 1 =>
                {
                    emit(257, d, (11, 0), zero);
                }
                Rvalue::Use(x @ (Operand::Copy(p) | Operand::Move(p)), _)
                    if paired && index(*p).is_some() =>
                {
                    if d >= 14 {
                        return None;
                    }
                    emit(23 | mode(x)?, d, (index(*p)?, 0), zero);
                }
                Rvalue::Aggregate(kind, fields) if fields.len() == 1 => {
                    let AggregateKind::Adt(def, v, ..) = **kind else {
                        return None;
                    };
                    if !tcx.is_diagnostic_item(rustc_span::sym::Option, def) || v.index() != 1 {
                        return None;
                    }
                    emit(1, d, value(&fields.raw[0])?, zero);
                }
                Rvalue::Ref(_, BorrowKind::Shared, src) => {
                    if d <= body.arg_count as u32 || d >= 14 {
                        return None;
                    }
                    refs[d as usize] =
                        Some((slot(*src)?, flags(src.ty(&body.local_decls, tcx).ty)?));
                }
                Rvalue::Use(x, _) => emit(1 | mode(x)?, d, value(x)?, zero),
                Rvalue::Cast(CastKind::IntToInt, x, t) => {
                    let sign_extend = mode(x)? == 0x200 && flags(*t)? & 0x100 != 0;
                    emit(
                        if sign_extend {
                            30
                        } else {
                            1 | (mode(x)? & flags(*t)? & 0x100)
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
                    let code = match op {
                        BinOp::Add | BinOp::AddUnchecked => 2,
                        BinOp::Sub | BinOp::SubUnchecked => 3,
                        BinOp::Mul | BinOp::MulUnchecked => 4,
                        BinOp::Div if mode(&args.0)? & 0x400 != 0 => 19,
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
                    };
                    emit(code | mode(&args.0)?, d, value(&args.0)?, value(&args.1)?);
                }
                _ => return None,
            }
        }
        match &bb.terminator.kind {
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
            TerminatorKind::Return => emit(22 | flags(body.return_ty())?, 0, (0, 0), zero),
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
    if body.local_decls.len() > 12
        && words[5..]
            .as_chunks::<8>()
            .0
            .iter()
            .any(|op| op[0] & 0x400 != 0)
    {
        return None;
    }
    words[1] = ((words.len() - 5) / 8) as u32;
    (words[1] <= 96).then_some(words)
}
