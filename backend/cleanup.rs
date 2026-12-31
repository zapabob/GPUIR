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
    Some(element(tcx, t)?.0)
}

// Vector elements live at their full layout. Only scalar fields may
// accompany the unique mutable reference, so no field needs drop glue.
pub fn element<'tcx>(tcx: TyCtxt<'tcx>, t: ty::Ty<'tcx>) -> Option<(ty::Instance<'tcx>, usize)> {
    let ty::Adt(def, args) = t.kind() else {
        return None;
    };
    if !def.is_struct() || !def.did().is_local() || def.repr().packed() {
        return None;
    }
    let env = ty::TypingEnv::fully_monomorphized();
    let layout = tcx.layout_of(env.as_query_input(t)).ok()?;
    let cx = ty::layout::LayoutCx::new(tcx, env);
    let mut reference = None;
    for index in 0..def.non_enum_variant().fields.len() {
        let field = layout.field(&cx, index).ty;
        match field.kind() {
            ty::Ref(_, v, m)
                if m.is_mut()
                    && matches!(v.kind(), ty::Uint(ty::UintTy::U32 | ty::UintTy::U64)) =>
            {
                if reference.replace(index).is_some() {
                    return None;
                }
            }
            ty::Uint(ty::UintTy::U32 | ty::UintTy::U64)
            | ty::Int(ty::IntTy::I32 | ty::IntTy::I64) => {}
            _ => return None,
        }
    }
    let did = def.destructor(tcx)?.did;
    Some((
        ty::Instance::try_resolve(tcx, env, did, args).ok()??,
        reference?,
    ))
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
