//! Lower rustc's already transformed async MIR. Offsets come from the concrete
//! coroutine layout, including fields overlaid between suspension points.
use rustc_abi::{TagEncoding, Variants};
use rustc_middle::{
    mir::*,
    ty::{self, Ty, TyCtxt},
};
use rustc_target::callconv::PassMode;

pub enum Action {
    Identity,
    Emit(Vec<u32>),
    Forward(String),
}
type Value = (u32, u64);
const ZERO: Value = (255, 0);
fn imm(n: u64) -> Value {
    (255, n)
}
fn local(p: Place<'_>) -> Option<u32> {
    Some(p.as_local()?.index() as u32)
}
fn resolve<'t>(tcx: TyCtxt<'t>, f: &Operand<'t>) -> Option<ty::Instance<'t>> {
    let Operand::Constant(c) = f else { return None };
    let ty::FnDef(did, args) = c.const_.ty().kind() else {
        return None;
    };
    ty::Instance::try_resolve(
        tcx,
        ty::TypingEnv::fully_monomorphized(),
        did,
        args.skip_binder(),
    )
    .ok()?
}
fn pin<'t>(tcx: TyCtxt<'t>, t: Ty<'t>) -> Option<Ty<'t>> {
    let ty::Adt(def, args) = t.kind() else {
        return None;
    };
    if Some(def.did()) != tcx.lang_items().pin_type() {
        return None;
    }
    let ty::Ref(_, inner, m) = args.type_at(0).kind() else {
        return None;
    };
    m.is_mut().then_some(inner)
}
fn poll<'t>(tcx: TyCtxt<'t>, t: Ty<'t>) -> Option<Ty<'t>> {
    let ty::Adt(def, args) = t.kind() else {
        return None;
    };
    (Some(def.did()) == tcx.lang_items().poll()).then(|| args.type_at(0))
}
fn mem(offset: u64, width: u32) -> Option<u32> {
    (offset < 0x800000).then_some(0x80000001 | (offset as u32) << 8 | width)
}
fn width(t: Ty<'_>) -> Option<u32> {
    match t.kind() {
        ty::Uint(ty::UintTy::U32) => Some(16),
        ty::Ref(..) | ty::Uint(ty::UintTy::U64) => Some(32),
        ty::Bool | ty::Uint(ty::UintTy::U8) => Some(48),
        _ => None,
    }
}
fn word<'t>(tcx: TyCtxt<'t>, t: Ty<'t>) -> Option<u32> {
    if let Some(w) = width(t) {
        return Some(w);
    }
    if crate::cleanup::method(tcx, t).is_some() {
        return Some(32);
    }
    let ty::Adt(d, _) = t.kind() else { return None };
    if !d.is_struct() || d.destructor(tcx).is_some() || d.non_enum_variant().fields.len() != 1 {
        return None;
    }
    let f = d.non_enum_variant().fields.iter().next()?;
    let layout = tcx
        .layout_of(ty::TypingEnv::fully_monomorphized().as_query_input(t))
        .ok()?;
    (tcx.type_of(f.did).skip_binder().is_bool() && layout.size.bytes() == 1).then_some(48)
}
enum Kind {
    Construct,
    Resume,
    Child,
    Cancel,
}
pub fn lower<'t>(
    tcx: TyCtxt<'t>,
    inst: ty::Instance<'t>,
    internal: bool,
    targets: &[String],
    export: Option<&mut crate::device_future::Export<'t>>,
) -> Result<Option<Action>, String> {
    let lang = tcx.lang_items();
    let id = inst.def_id();
    let shim = match inst.def {
        ty::InstanceKind::Shim(ty::ShimKind::DropGlue(_, Some(t)))
            if matches!(t.kind(), ty::Coroutine(..)) =>
        {
            Some(t)
        }
        ty::InstanceKind::Item(_) => None,
        _ => return Ok(None),
    };
    if internal
        && !id.is_local()
        && (Some(id) == lang.new_unchecked_fn()
            || tcx
                .impl_of_assoc(id)
                .and_then(|i| tcx.impl_opt_trait_ref(i))
                .is_some_and(|tr| {
                    Some(tr.skip_binder().def_id)
                        == lang.into_future_fn().and_then(|d| tcx.trait_of_assoc(d))
                }))
    {
        return Ok(Some(Action::Identity));
    }
    if shim.is_none() && !id.is_local() {
        return Ok(None);
    }
    let env = ty::TypingEnv::fully_monomorphized();
    let abi = tcx
        .fn_abi_of_instance(env.as_query_input((inst, ty::List::empty())))
        .map_err(|_| "future ABI lookup")?;
    let ret = abi.ret.layout.ty;
    let first = abi.args.first().map(|a| a.layout.ty);
    let pinned = first.and_then(|t| pin(tcx, t));
    let (kind, frame) = if let Some(t) = shim {
        if !internal || !matches!(abi.ret.mode, PassMode::Ignore) {
            return Err("unsupported coroutine glue ABI".into());
        }
        (Kind::Cancel, t)
    } else if matches!(ret.kind(), ty::Coroutine(..)) {
        if !matches!(abi.ret.mode, PassMode::Indirect { .. }) || abi.args.len() > 3 {
            return Err("unsupported coroutine constructor ABI".into());
        }
        (Kind::Construct, ret)
    } else if let Some(inner) = pinned.filter(|_| poll(tcx, ret).is_some()) {
        if matches!(inner.kind(), ty::Coroutine(..))
            && poll(tcx, ret) == Some(tcx.types.u32)
            && matches!(abi.ret.mode, PassMode::Pair(..))
        {
            if !matches!(tcx.def_kind(id), rustc_hir::def::DefKind::Closure) {
                let body = tcx.instance_mir(inst.def);
                return crate::scalar::forwarded(tcx, body)
                    .map(|s| Some(Action::Forward(s)))
                    .ok_or("unsupported poll wrapper".into());
            }
            (Kind::Resume, inner)
        } else if poll(tcx, ret) == Some(tcx.types.unit)
            && word(tcx, inner) == Some(48)
            && matches!(abi.ret.mode, PassMode::Direct(_))
        {
            (Kind::Child, inner)
        } else {
            return Err("unsupported poll layout".into());
        }
    } else if let Some(ty::RawPtr(t, _)) = first.map(|t| t.kind()) {
        if !matches!(t.kind(), ty::Coroutine(..)) {
            return Ok(None);
        }
        let body = tcx.instance_mir(inst.def);
        let target = cancel_target(tcx, body).ok_or("unsupported pinned cancellation")?;
        return Ok(Some(Action::Forward(
            tcx.symbol_name(target).name.to_string(),
        )));
    } else {
        return Ok(None);
    };
    if abi
        .args
        .iter()
        .any(|a| !matches!(a.mode, PassMode::Direct(_)))
        || !matches!(abi.ret.mode, PassMode::Indirect { .. }) && abi.args.len() > 2
    {
        return Err("unsupported future arguments".into());
    }
    let b = tcx.instance_mir(inst.def);
    let normal;
    let b = if shim.is_none() && !inst.args.is_empty() {
        normal = inst
            .try_instantiate_mir_and_normalize_erasing_regions(
                tcx,
                env,
                ty::EarlyBinder::bind(tcx, b.clone()),
            )
            .map_err(|_| "future normalisation")?;
        &normal
    } else {
        b
    };
    let device_child = export.is_some() && matches!(kind, Kind::Child);
    if let Some(device) = export {
        let name = tcx.symbol_name(inst).name.to_string();
        match kind {
            Kind::Construct if abi.args.iter().all(|a| a.layout.ty == tcx.types.u32) => {
                let layout = tcx
                    .layout_of(env.as_query_input(frame))
                    .map_err(|_| "CUDA frame layout")?;
                // A coroutine has glue even if every saved value is trivial.
                let cx = ty::layout::LayoutCx::new(tcx, env);
                let Variants::Multiple { variants, .. } = &layout.variants else {
                    return Err("missing CUDA states".into());
                };
                for (v, _) in variants.iter_enumerated() {
                    let state = layout.for_variant(&cx, v);
                    for i in 0..state.fields.count() {
                        let t = state.field(&cx, i).ty;
                        if t.needs_drop(tcx, env) || !matches!(word(tcx, t), Some(16 | 48)) {
                            return Err(format!("unsupported saved CUDA field {t:?}"));
                        }
                    }
                }
                let bytes = layout.size.bytes();
                device.constructors.push((name, frame, bytes));
            }
            Kind::Cancel
                if !b.basic_blocks.iter().any(|bb| {
                    matches!(
                        bb.terminator.kind,
                        TerminatorKind::Drop { .. } | TerminatorKind::Call { .. }
                    )
                }) => {}
            Kind::Resume => device.polls.push((name, frame)),
            Kind::Child => device
                .children
                .insert(name)
                .then_some(())
                .ok_or("duplicate child")?,
            _ => return Err("CUDA futures require owned u32 inputs and no drop glue".into()),
        }
    }
    compile(tcx, b, kind, frame, targets, device_child)
        .map(|p| Some(Action::Emit(p)))
        .ok_or_else(|| format!("unsupported async MIR for {inst:?}"))
}
fn cancel_target<'t>(tcx: TyCtxt<'t>, b: &Body<'t>) -> Option<ty::Instance<'t>> {
    if b.arg_count != 1 || b.basic_blocks.len() != 2 || !b.return_ty().is_unit() {
        return None;
    }
    let first = &b.basic_blocks[START_BLOCK];
    let TerminatorKind::Call {
        func,
        args,
        target: Some(to),
        ..
    } = &first.terminator.kind
    else {
        return None;
    };
    let end = &b.basic_blocks[*to];
    let inst = resolve(tcx, func)?;
    if !matches!(inst.def,ty::InstanceKind::Shim(ty::ShimKind::DropGlue(_,Some(t))) if matches!(t.kind(),ty::Coroutine(..)))
        || args.len() != 1
        || !matches!(end.terminator.kind, TerminatorKind::Return)
    {
        return None;
    }
    let mut ptr = 1;
    for st in first.statements.iter().chain(&end.statements) {
        match &st.kind {
            StatementKind::StorageLive(_) | StatementKind::StorageDead(_) => {}
            StatementKind::Assign(a) => {
                let (dst, Rvalue::Ref(_, _, src)) = &**a else {
                    return None;
                };
                if src.local.index() != 1 || !matches!(src.projection[..], [ProjectionElem::Deref])
                {
                    return None;
                }
                ptr = local(*dst)?;
            }
            _ => return None,
        }
    }
    if !matches!(args[0].node,Operand::Copy(p)|Operand::Move(p) if local(p)==Some(ptr)) {
        return None;
    }
    Some(inst)
}
// Derive the saved guard from the exceptional edge of an awaited poll.
fn unwind_guard<'t>(b: &Body<'t>, mut bb: BasicBlock) -> Option<Place<'t>> {
    let mut guard = None;
    let mut poisoned = false;
    for _ in 0..b.basic_blocks.len() {
        let block = &b.basic_blocks[bb];
        if !block.is_cleanup {
            return None;
        }
        for st in &block.statements {
            match &st.kind {
                StatementKind::StorageDead(_)
                | StatementKind::StorageLive(_)
                | StatementKind::Nop => {}
                StatementKind::SetDiscriminant { variant_index, .. }
                    if variant_index.index() == 2 =>
                {
                    poisoned = true
                }
                _ => return None,
            }
        }
        match block.terminator.kind {
            TerminatorKind::Goto { target, .. } => bb = target,
            TerminatorKind::Drop {
                place,
                target,
                unwind: UnwindAction::Terminate(_),
                ..
            } if guard.is_none() => {
                guard = Some(place);
                bb = target;
            }
            TerminatorKind::UnwindResume if poisoned => return guard,
            _ => return None,
        }
    }
    None
}

// Read a pointer field through the layout of each projected record, including
// the nested RawWaker held by Context. The waker vtable order is not fixed here.
fn pointer_field<'t>(tcx: TyCtxt<'t>, b: &Body<'t>, p: Place<'t>) -> Option<u64> {
    let [ProjectionElem::Deref, rest @ ..] = &p.projection[..] else {
        return None;
    };
    let mut t = b.local_decls[p.local].ty.builtin_deref(true)?;
    if rest.is_empty() {
        return None;
    }
    let mut offset = 0;
    for elem in rest {
        let ProjectionElem::Field(f, inner) = *elem else {
            return None;
        };
        let l = tcx
            .layout_of(ty::TypingEnv::fully_monomorphized().as_query_input(t))
            .ok()?;
        offset += l.fields.offset(f.index()).bytes();
        t = inner;
    }
    let size = tcx
        .layout_of(ty::TypingEnv::fully_monomorphized().as_query_input(t))
        .ok()?
        .size
        .bytes();
    (size == 8
        && offset <= 0x7fffff
        && matches!(t.kind(), ty::Ref(..) | ty::RawPtr(..) | ty::FnPtr(..)))
    .then_some(offset)
}

// An indirect Rust call may only become a device notification if its
// inlining scope identifies core's inherent Waker::wake_by_ref method.
fn waker_method<'t>(tcx: TyCtxt<'t>, b: &Body<'t>, info: SourceInfo) -> Option<bool> {
    let (instance, _) = b.source_scopes[info.scope].inlined.as_ref()?;
    let id = instance.def_id();
    let owner = tcx.impl_of_assoc(id)?;
    if tcx.impl_opt_trait_ref(owner).is_some() || tcx.crate_name(id.krate).as_str() != "core" {
        return None;
    }
    let ty::Adt(def, _) = tcx.type_of(owner).skip_binder().kind() else {
        return None;
    };
    match (
        tcx.item_name(def.did()).as_str(),
        tcx.item_name(id).as_str(),
    ) {
        ("Context", "waker") => Some(false),
        ("Waker", "wake_by_ref") => Some(true),
        _ => None,
    }
}

fn compile<'t>(
    tcx: TyCtxt<'t>,
    b: &Body<'t>,
    kind: Kind,
    frame: Ty<'t>,
    targets: &[String],
    device_child: bool,
) -> Option<Vec<u32>> {
    let env = ty::TypingEnv::fully_monomorphized();
    let layout = tcx.layout_of(env.as_query_input(frame)).ok()?;
    let child = matches!(kind, Kind::Child);
    let ctor = matches!(kind, Kind::Construct);
    let resume = matches!(kind, Kind::Resume);
    let tag = if child {
        0
    } else {
        let Variants::Multiple {
            tag,
            tag_field,
            tag_encoding: TagEncoding::Direct,
            ..
        } = &layout.variants
        else {
            return None;
        };
        if tag.size(&tcx).bytes() != 1 {
            return None;
        }
        mem(layout.fields.offset(tag_field.index()).bytes(), 48)?
    };
    use crate::scalar::{MAX_LABELS, MAX_OPS};
    if b.local_decls.len() > 59 || b.basic_blocks.len() > MAX_OPS {
        return None;
    }
    let arg_count = b.arg_count + usize::from(ctor);
    let mut stream = vec![6, 0, arg_count as u32, b.basic_blocks.len() as u32, 0];
    let mut emit = |op: u32, d: u32, (a, x): Value, (c, y): Value| {
        stream.extend([
            op,
            d,
            a,
            c,
            x as u32,
            (x >> 32) as u32,
            y as u32,
            (y >> 32) as u32,
        ])
    };
    let target = |inst: ty::Instance<'t>| {
        Some(
            (targets
                .binary_search(&tcx.symbol_name(inst).name.to_string())
                .ok()? as u64)
                << 32,
        )
    };
    let field = |p: Place<'t>| {
        // Only saved fields of this frame can use the fast [argument 1 + offset] form.
        let base = b.local_decls[p.local].ty.builtin_deref(true)?;
        if tcx.erase_and_anonymize_regions(base) != tcx.erase_and_anonymize_regions(frame) {
            return None;
        }
        let (off, t) = match p.projection[..] {
            [ProjectionElem::Deref, ProjectionElem::Field(f, t)] => {
                (layout.fields.offset(f.index()).bytes(), t)
            }
            [ProjectionElem::Deref, ProjectionElem::Downcast(_, v), ProjectionElem::Field(f, t)] => {
                let Variants::Multiple { variants, .. } = &layout.variants else {
                    return None;
                };
                (variants.get(v)?.field_offsets.get(f)?.bytes(), t)
            }
            _ => return None,
        };
        let size = tcx.layout_of(env.as_query_input(t)).ok()?.size.bytes();
        if off.checked_add(size)? > layout.size.bytes() {
            return None;
        }
        Some((off, word(tcx, t)?))
    };
    let place = |p: Place<'t>| {
        if let Some(i) = local(p) {
            return Some(i + u32::from(ctor));
        }
        match p.projection[..] {
            [ProjectionElem::Field(f, _)] if f.index() == 0 => Some(p.local.index() as u32),
            _ => {
                let (off, w) = field(p)?;
                mem(off, w)
            }
        }
    };
    let value = |op: &Operand<'t>| match op {
        Operand::Move(p) | Operand::Copy(p) => Some((place(*p)?, 0)),
        Operand::Constant(c) => Some(imm(c
            .const_
            .try_eval_scalar_int(tcx, env)?
            .to_bits_unchecked()
            .try_into()
            .ok()?)),
        _ => None,
    };
    let mut handler = None;
    let mut constructed = false;
    for (id, block) in b.basic_blocks.iter().enumerate() {
        if block.is_cleanup {
            continue;
        }
        emit(0, id as u32, ZERO, ZERO);
        for st in &block.statements {
            match &st.kind {
                StatementKind::StorageDead(_)
                | StatementKind::StorageLive(_)
                | StatementKind::Nop => continue,
                StatementKind::SetDiscriminant {
                    place: p,
                    variant_index: v,
                } if resume && matches!(p.projection[..], [ProjectionElem::Deref]) => {
                    emit(1, tag, imm(v.index() as u64), ZERO);
                    continue;
                }
                StatementKind::Assign(a) => {
                    let (dst, rv) = &**a;
                    let t = dst.ty(&b.local_decls, tcx).ty;
                    if t.is_unit() {
                        continue;
                    }
                    if ctor {
                        let Rvalue::Aggregate(k, fields) = rv else {
                            return None;
                        };
                        if !matches!(**k, AggregateKind::Coroutine(..))
                            || dst.as_local() != Some(RETURN_PLACE)
                            || constructed
                        {
                            return None;
                        }
                        for (i, f) in fields.iter().enumerate() {
                            let w = width(f.ty(&b.local_decls, tcx))?;
                            emit(
                                if w == 32 { 257 } else { 1 },
                                mem(layout.fields.offset(i).bytes(), w)?,
                                value(f)?,
                                ZERO,
                            );
                        }
                        emit(1, tag, ZERO, ZERO);
                        constructed = true;
                        continue;
                    }
                    let d = place(*dst)?;
                    if child && matches!(rv, Rvalue::Use(Operand::Copy(_) | Operand::Move(_), _)) {
                        let Rvalue::Use(Operand::Copy(src) | Operand::Move(src), _) = rv else {
                            unreachable!()
                        };
                        // PinHelper is a transparent view of the pinned pointer.
                        // Its field is the pointer itself, not a load from the child.
                        if matches!(src.projection[..],[ProjectionElem::Deref,ProjectionElem::Field(f,inner)] if f.index()==0 && matches!(inner.kind(),ty::Ref(_,p,_) if p==frame))
                        {
                            emit(257, d, (1, 0), ZERO);
                            continue;
                        }
                        if let Some(offset) = pointer_field(tcx, b, *src) {
                            if device_child {
                                waker_method(tcx, b, st.source_info)?;
                            }
                            emit(47, d, (src.local.index() as u32, 0), imm(offset));
                            continue;
                        }
                    }
                    match rv {
                        Rvalue::Use(x, _) => {
                            let wide = tcx.layout_of(env.as_query_input(t)).ok()?.size.bytes() == 8;
                            emit(if wide { 257 } else { 1 }, d, value(x)?, ZERO);
                        }
                        Rvalue::Discriminant(p)
                            if matches!(p.projection[..], [ProjectionElem::Deref]) && !child =>
                        {
                            emit(1, d, (tag, 0), ZERO)
                        }
                        Rvalue::Discriminant(p)
                            if poll(tcx, p.ty(&b.local_decls, tcx).ty) == Some(tcx.types.unit) =>
                        {
                            emit(1, d, (place(*p)?, 0), ZERO)
                        }
                        Rvalue::Ref(_, _, p) => {
                            let (off, _) = field(*p)?;
                            emit(258, d, (1, 0), imm(off));
                        }
                        Rvalue::RawPtr(_, p) if child && local(*p) == Some(1) => {
                            emit(257, d, (1, 0), ZERO)
                        }
                        Rvalue::Cast(CastKind::Transmute | CastKind::PtrToPtr, x, _) => {
                            emit(257, d, value(x)?, ZERO)
                        }
                        Rvalue::Aggregate(k, fields) => {
                            let AggregateKind::Adt(def, v, ..) = **k else {
                                return None;
                            };
                            if Some(def) == tcx.lang_items().poll() && resume && d == 0 {
                                emit(1, 0, imm(v.index() as u64), ZERO);
                                emit(
                                    1,
                                    60,
                                    if fields.is_empty() {
                                        ZERO
                                    } else {
                                        value(&fields.raw[0])?
                                    },
                                    ZERO,
                                );
                            } else if fields.len() == 1 {
                                emit(
                                    if word(tcx, t) == Some(48) { 1 } else { 257 },
                                    d,
                                    value(&fields.raw[0])?,
                                    ZERO,
                                );
                            } else {
                                return None;
                            }
                        }
                        Rvalue::BinaryOp(op, args) if t == tcx.types.u32 => {
                            let code = match op {
                                BinOp::Add => 2,
                                BinOp::Sub => 3,
                                BinOp::Mul => 4,
                                BinOp::BitAnd => 5,
                                BinOp::BitOr => 6,
                                BinOp::BitXor => 7,
                                _ => return None,
                            };
                            emit(code, d, value(&args.0)?, value(&args.1)?);
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
        match &block.terminator.kind {
            TerminatorKind::SwitchInt {
                discr,
                targets: edges,
            } => {
                for (n, to) in edges.iter() {
                    emit(
                        21,
                        to.index() as u32,
                        value(discr)?,
                        imm(n.try_into().ok()?),
                    );
                }
                emit(20, edges.otherwise().index() as u32, ZERO, ZERO);
            }
            TerminatorKind::Goto { target: t, .. } => emit(20, t.index() as u32, ZERO, ZERO),
            TerminatorKind::Call {
                func,
                args,
                target: Some(to),
                unwind: UnwindAction::Continue | UnwindAction::Unreachable,
                ..
            } if child && args.len() == 1 => {
                if device_child && !waker_method(tcx, b, block.terminator.source_info)? {
                    return None;
                }
                let ty = func.ty(&b.local_decls, tcx);
                if !matches!(ty.kind(), ty::FnPtr(..)) {
                    return None;
                }
                let sig = ty.fn_sig(tcx).skip_binder();
                if sig.abi() != rustc_abi::ExternAbi::Rust
                    || !sig.output().is_unit()
                    || !sig.inputs()[0].is_raw_ptr()
                {
                    return None;
                }
                emit(39, 0, value(&args[0].node)?, ZERO);
                emit(38, 62, value(func)?, imm(1));
                emit(20, to.index() as u32, ZERO, ZERO);
            }
            TerminatorKind::Call {
                func,
                args,
                destination,
                target: Some(to),
                unwind,
                ..
            } if resume => {
                let Operand::Constant(c) = func else {
                    return None;
                };
                let ty::FnDef(did, _) = c.const_.ty().kind() else {
                    return None;
                };
                if Some(did) == tcx.lang_items().new_unchecked_fn()
                    || Some(did) == tcx.lang_items().into_future_fn()
                {
                    if args.len() != 1 {
                        return None;
                    }
                    emit(257, local(*destination)?, value(&args[0].node)?, ZERO);
                } else if Some(did) == tcx.lang_items().future_poll_fn() && args.len() == 2 {
                    let callee = resolve(tcx, func)?;
                    if !callee.def_id().is_local()
                        || poll(tcx, destination.ty(&b.local_decls, tcx).ty) != Some(tcx.types.unit)
                    {
                        return None;
                    }
                    if let UnwindAction::Cleanup(edge) = unwind {
                        let guard = unwind_guard(b, *edge)?;
                        let method = crate::cleanup::method(tcx, guard.ty(&b.local_decls, tcx).ty)?;
                        let (off, _) = field(guard)?;
                        let data = (off, target(method)?);
                        if handler.replace(data).is_some_and(|old| old != data) {
                            return None;
                        }
                        emit(44, 0, ZERO, ZERO);
                    } else if !matches!(unwind, UnwindAction::Unreachable) {
                        return None;
                    }
                    for (i, arg) in args.iter().enumerate() {
                        emit(39, 0, value(&arg.node)?, imm(i as u64));
                    }
                    emit(40, local(*destination)?, ZERO, imm(target(callee)? | 2));
                    if matches!(unwind, UnwindAction::Cleanup(_)) {
                        emit(45, 0, ZERO, ZERO);
                    }
                } else {
                    return None;
                }
                emit(20, to.index() as u32, ZERO, ZERO);
            }
            TerminatorKind::Drop {
                place: p,
                target: to,
                ..
            } if !child && !ctor => {
                let method = crate::cleanup::method(tcx, p.ty(&b.local_decls, tcx).ty)?;
                let (off, _) = field(*p)?;
                emit(258, 61, (1, 0), imm(off));
                emit(39, 0, (61, 0), ZERO);
                emit(40, 62, ZERO, imm(target(method)? | 1));
                emit(20, to.index() as u32, ZERO, ZERO);
            }
            TerminatorKind::Assert {
                msg,
                cond,
                target: to,
                expected: true,
                ..
            } if resume && value(cond)? == ZERO => {
                let panic = match &**msg {
                    AssertKind::ResumedAfterReturn(_) => 48,
                    AssertKind::ResumedAfterPanic(_) => 49,
                    _ => return None,
                };
                emit(
                    31,
                    0,
                    imm(block.terminator.source_info.span.lo().0 as u64),
                    imm(panic),
                );
                emit(26, to.index() as u32, ZERO, imm(1));
            }
            TerminatorKind::Unreachable => emit(22, 0, ZERO, ZERO),
            TerminatorKind::Return => {
                if resume {
                    emit(46, 0, (0, 0), (60, 0));
                } else if ctor && constructed {
                    emit(22, 0, (1, 0), ZERO);
                } else if child {
                    emit(22, 0, (0, 0), ZERO);
                } else if !ctor {
                    emit(22, 0, ZERO, ZERO);
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }
    if let Some((off, method)) = handler {
        emit(
            48,
            0,
            imm(((tag >> 8) & 0x7fffff) as u64 | off << 32),
            imm(method),
        );
    }
    // Exception-only blocks have become scope table entries. Compact the
    // remaining block numbers before CUDA builds its liveness graph.
    let mut labels = vec![None; b.basic_blocks.len()];
    let mut count = 0;
    for op in stream[5..].as_chunks::<8>().0 {
        if op[0] == 0 {
            *labels.get_mut(op[1] as usize)? = Some(count);
            count += 1;
        }
    }
    for op in stream[5..].as_chunks_mut::<8>().0 {
        if matches!(op[0], 0 | 20 | 21 | 26) {
            op[1] = (*labels.get(op[1] as usize)?)?;
        }
    }
    // Adjacent basic blocks can fall through, even after cleanup extraction.
    let ops = stream[5..].as_chunks_mut::<8>().0;
    let mut keep = 0;
    for i in 0..ops.len() {
        if ops[i][0] == 20
            && ops
                .get(i + 1)
                .is_some_and(|next| next[0] == 0 && next[1] == ops[i][1])
        {
            continue;
        }
        ops[keep] = ops[i];
        keep += 1;
    }
    // A fall-through label with no incoming branch consumes an instruction
    // without changing control flow. Preserve entry and every branch target.
    if keep > MAX_OPS || count as usize > MAX_LABELS {
        let mut used = vec![false; count as usize];
        used[0] = true;
        for op in &ops[..keep] {
            if matches!(op[0], 20 | 21 | 26) {
                used[op[1] as usize] = true;
            }
        }
        let mut remap = vec![0; used.len()];
        count = 0;
        for (i, &live) in used.iter().enumerate() {
            if live {
                remap[i] = count;
                count += 1;
            }
        }
        let mut next = 0;
        for i in 0..keep {
            let mut op = ops[i];
            if op[0] == 0 && !used[op[1] as usize] {
                continue;
            }
            if matches!(op[0], 0 | 20 | 21 | 26) {
                op[1] = remap[op[1] as usize];
            }
            ops[next] = op;
            next += 1;
        }
        keep = next;
    }
    stream.truncate(5 + keep * 8);
    stream[3] = count;
    stream[1] = ((stream.len() - 5) / 8) as u32;
    (stream[1] as usize <= MAX_OPS && count as usize <= MAX_LABELS).then_some(stream)
}
