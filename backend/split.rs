//! Split only when explicitly requested. The query and GPU pass must agree on ownership.
use rustc_middle::{
    mono::{CodegenUnit, MonoItem},
    ty::{InstanceKind, TyCtxt},
};
use rustc_span::Symbol;

pub fn enabled() -> bool {
    matches!(std::env::var("GPUIR_SPLIT").as_deref(), Ok("1" | "native"))
}

pub fn native() -> bool {
    std::env::var("GPUIR_SPLIT").as_deref() == Ok("native")
}

pub fn requested() -> Result<std::collections::BTreeSet<String>, String> {
    let mut names = std::collections::BTreeSet::new();
    if native() {
        let list = std::env::var("GPUIR_FUNCTIONS")
            .map_err(|_| "native split requires GPUIR_FUNCTIONS")?;
        for path in list.split(',').map(str::trim) {
            if path.is_empty() || !names.insert(path.to_owned()) {
                return Err("empty or duplicate GPUIR_FUNCTIONS entry".into());
            }
        }
    }
    Ok(names)
}

pub fn selected<'tcx>(
    tcx: TyCtxt<'tcx>,
    item: MonoItem<'tcx>,
    names: &std::collections::BTreeSet<String>,
) -> bool {
    let MonoItem::Fn(instance) = item else {
        return false;
    };
    let InstanceKind::Item(did) = instance.def else {
        return false;
    };
    did.is_local()
        && matches!(tcx.def_kind(did), rustc_hir::def::DefKind::Fn)
        && if !names.is_empty() {
            let path = rustc_middle::ty::print::with_no_trimmed_paths!(tcx.def_path_str(did));
            names.contains(&path)
        } else {
            tcx.item_name(did).as_str().starts_with("gpu_")
        }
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
    let names = requested().unwrap_or_else(|e| tcx.sess.dcx().fatal(e));
    if !original
        .items()
        .keys()
        .any(|item| selected(tcx, *item, &names))
    {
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
        if !selected(tcx, item, &names) {
            unit.items_mut().insert(item, data);
        }
    }
    unit.compute_size_estimate();
    tcx.arena.alloc(unit)
}
