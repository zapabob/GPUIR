//! Split only when explicitly requested. The query and GPU pass must agree on ownership.
use rustc_middle::{
    mono::{CodegenUnit, MonoItem},
    ty::{InstanceKind, TyCtxt},
};
use rustc_span::Symbol;

pub fn enabled() -> bool {
    std::env::var("GPUIR_SPLIT").as_deref() == Ok("1")
}

pub fn selected<'tcx>(tcx: TyCtxt<'tcx>, item: MonoItem<'tcx>) -> bool {
    let MonoItem::Fn(instance) = item else {
        return false;
    };
    let InstanceKind::Item(did) = instance.def else {
        return false;
    };
    did.is_local()
        && matches!(tcx.def_kind(did), rustc_hir::def::DefKind::Fn)
        && tcx.item_name(did).as_str().starts_with("gpu_")
}

pub fn host_unit<'tcx>(tcx: TyCtxt<'tcx>, name: Symbol) -> &'tcx CodegenUnit<'tcx> {
    let Some(original) = tcx
        .collect_and_partition_mono_items(())
        .codegen_units
        .iter()
        .find(|u| u.name() == name)
    else {
        tcx.sess.dcx().fatal("GPUIR: missing codegen unit")
    };
    if !original.items().keys().any(|item| selected(tcx, *item)) {
        return original;
    }
    let mut unit = CodegenUnit::new(name);
    unit.set_symbol_name(original.symbol_name());
    if original.is_primary() {
        unit.make_primary();
    }
    if original.is_code_coverage_dead_code_cgu() {
        unit.make_code_coverage_dead_code_cgu();
    }
    for (&item, &data) in original.items() {
        if !selected(tcx, item) {
            unit.items_mut().insert(item, data);
        }
    }
    unit.compute_size_estimate();
    tcx.arena.alloc(unit)
}
