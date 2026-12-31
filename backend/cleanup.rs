//! Validate destructor receivers and their exceptional drop order.
use rustc_middle::{
    mir::*,
    ty::{self, TyCtxt},
};

pub fn method<'tcx>(tcx: TyCtxt<'tcx>, t: ty::Ty<'tcx>) -> Option<ty::Instance<'tcx>> {
    // Stack guards and coroutine state save exactly one pointer.
    let layout = tcx
        .layout_of(ty::TypingEnv::fully_monomorphized().as_query_input(t))
        .ok()?;
    if layout.size.bytes() != 8 || layout.align.bytes() > 8 {
        return None;
    }
    element(tcx, t)
}

// Vector elements can contain multiple mutable references. No field
// may require further drop glue after the method returns.
pub fn element<'tcx>(tcx: TyCtxt<'tcx>, t: ty::Ty<'tcx>) -> Option<ty::Instance<'tcx>> {
    let ty::Adt(def, args) = t.kind() else {
        return None;
    };
    if !def.is_struct() || !def.did().is_local() || def.repr().packed() {
        return None;
    }
    let env = ty::TypingEnv::fully_monomorphized();
    let layout = tcx.layout_of(env.as_query_input(t)).ok()?;
    let cx = ty::layout::LayoutCx::new(tcx, env);
    let mut has_reference = false;
    for index in 0..def.non_enum_variant().fields.len() {
        let field = layout.field(&cx, index).ty;
        match field.kind() {
            ty::Ref(_, v, m)
                if m.is_mut()
                    && matches!(v.kind(), ty::Uint(ty::UintTy::U32 | ty::UintTy::U64)) =>
            {
                has_reference = true;
            }
            ty::Uint(ty::UintTy::U32 | ty::UintTy::U64)
            | ty::Int(ty::IntTy::I32 | ty::IntTy::I64) => {}
            _ => return None,
        }
    }
    if !has_reference {
        return None;
    }
    let did = def.destructor(tcx)?.did;
    ty::Instance::try_resolve(tcx, env, did, args).ok()?
}

// A call from a termination handler must not unwind. Check the complete
// monomorphised call graph, including helpers shared by multiple paths.
pub fn non_unwinding<'t>(tcx: TyCtxt<'t>, root: &Body<'t>, targets: &[String]) -> Option<()> {
    let env = ty::TypingEnv::fully_monomorphized();
    let mut seen = std::collections::HashSet::new();
    let mut pending = Vec::new();
    let mut check = |body: &Body<'t>, pending: &mut Vec<ty::Instance<'t>>| -> Option<()> {
        let mut returns = false;
        for bb in body.basic_blocks.iter() {
            if bb.is_cleanup {
                return None;
            }
            match &bb.terminator.kind {
                TerminatorKind::Return => returns = true,
                TerminatorKind::Goto { .. } | TerminatorKind::SwitchInt { .. } => (),
                TerminatorKind::Call {
                    func: Operand::Constant(f),
                    target: Some(_),
                    unwind: UnwindAction::Continue | UnwindAction::Unreachable,
                    ..
                } => {
                    let ty::FnDef(did, args) = f.const_.ty().kind() else {
                        return None;
                    };
                    let instance =
                        ty::Instance::try_resolve(tcx, env, did, args.skip_binder()).ok()??;
                    if !instance.def_id().is_local()
                        || !matches!(instance.def, ty::InstanceKind::Item(_))
                    {
                        return None;
                    }
                    if seen.insert(instance) {
                        let name = tcx.symbol_name(instance).name;
                        targets.binary_search_by(|s| s.as_str().cmp(name)).ok()?;
                        pending.push(instance);
                    }
                }
                _ => return None,
            }
        }
        returns.then_some(())
    };
    check(root, &mut pending)?;
    while let Some(inst) = pending.pop() {
        let body = tcx.instance_mir(inst.def);
        if inst.args.is_empty() {
            check(body, &mut pending)?;
        } else {
            let specialized = inst
                .try_instantiate_mir_and_normalize_erasing_regions(
                    tcx,
                    env,
                    ty::EarlyBinder::bind(tcx, body.clone()),
                )
                .ok()?;
            check(&specialized, &mut pending)?;
        }
    }
    Some(())
}

// Follow rustc's order, rejecting any cleanup whose effects we cannot reproduce.
pub fn edge(body: &Body<'_>, mut bb: BasicBlock, guards: &[(Local, u64)]) -> Option<Vec<usize>> {
    let mut order = Vec::new();
    loop {
        let block = &body.basic_blocks[bb];
        if !block.is_cleanup || !block.statements.is_empty() {
            return None;
        }
        match block.terminator.kind {
            TerminatorKind::Drop {
                place,
                target,
                unwind: UnwindAction::Terminate(_),
                ..
            } => {
                let index = guards.iter().position(|g| Some(g.0) == place.as_local())?;
                if order.contains(&index) {
                    return None;
                }
                order.push(index);
                bb = target;
            }
            TerminatorKind::UnwindResume if !order.is_empty() => return Some(order),
            _ => return None,
        }
    }
}
