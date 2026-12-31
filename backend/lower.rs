//! Convert rustc's optimized, borrow-checked MIR to GPUIR control-flow graphs.
use crate::graph::{Block, Exit, Graph, Ty, Width};
use rustc_abi::ExternAbi;
use rustc_middle::{
    mir::*,
    mono::MonoItem,
    ty::{self, TyCtxt},
};
use rustc_session::output::OutputType;
use rustc_span::sym;
use rustc_structures::CrateType;
use rustc_target::callconv::PassMode;

pub fn unit(tcx: TyCtxt<'_>) -> Result<crate::bridge::Unit, String> {
    let mut device = crate::device_future::Export::default();
    let destination = std::env::var_os("GPUIR_CUDA_FUTURE");
    if destination.is_some() && !crate::scalar::required() {
        return Err("CUDA future export requires GPUIR_GPU_ONLY=1".into());
    }
    let split = crate::split::enabled();
    let native_split = crate::split::native();
    let requested = crate::split::requested()?;
    let mut missing = requested.clone();
    let strict = crate::scalar::required() || native_split;
    if native_split
        && (std::env::var_os("GPUIR_NATIVE").is_none() || tcx.sess.codegen_units().as_usize() != 1)
    {
        return Err("native split needs GPUIR_NATIVE and -Ccodegen-units=1".into());
    }
    if crate::scalar::required()
        && (split
            || tcx.sess.opts.output_types.contains_key(&OutputType::Object)
            || std::env::var_os("GPUIR_NATIVE").is_none())
    {
        return Err("GPU-only mode needs GPUIR_NATIVE and an unsplit rlib".into());
    }
    let mut programs = Vec::new();
    let mut helpers = Vec::new();
    let mut forwards = Vec::new();
    if split
        && (tcx.sess.opts.incremental.is_some()
            || tcx.sess.opts.output_types.contains_key(&OutputType::Object))
    {
        return Err("split mode requires non-incremental final linking".into());
    }
    if tcx.sess.target.llvm_target != "x86_64-pc-windows-msvc"
        || !(tcx.crate_types() == [CrateType::Rlib]
            || (split && tcx.crate_types() == [CrateType::Executable]))
    {
        return Err("GPU path requires an x86_64-pc-windows-msvc rlib crate".into());
    }
    if tcx.sess.opts.output_types.keys().any(|kind| {
        !matches!(
            kind,
            OutputType::Object
                | OutputType::Exe
                | OutputType::Metadata
                | OutputType::DepInfo
                | OutputType::Mir
        )
    }) {
        return Err("unsupported output type".into());
    }
    if !matches!(tcx.sess.lto(), rustc_session::config::Lto::No) {
        return Err("use -Clto=off for GPU codegen".into());
    }
    let mut targets = Vec::new();
    if strict {
        for cgu in tcx.collect_and_partition_mono_items(()).codegen_units {
            for (item, _) in cgu.items() {
                if native_split && !crate::split::selected(tcx, *item, &requested) {
                    continue;
                }
                let MonoItem::Fn(instance) = item else {
                    continue;
                };
                if instance.def_id().is_local() && matches!(instance.def, ty::InstanceKind::Item(_))
                {
                    targets.push(tcx.symbol_name(*instance).name.to_string());
                }
            }
        }
        targets.sort_unstable();
    }
    let mut graphs = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    let mut called = std::collections::BTreeSet::new();
    let mut allocation_helpers = Vec::new();
    let mut lowered_buffer_helper = false;
    for cgu in tcx.collect_and_partition_mono_items(()).codegen_units {
        for (item, data) in cgu.items() {
            if split && !crate::split::selected(tcx, *item, &requested) {
                continue;
            }
            let MonoItem::Fn(instance) = item else {
                return Err("static or global assembly".into());
            };
            let did = instance.def_id();
            if strict
                && !did.is_local()
                && matches!(data.linkage, rustc_attr_ir::Linkage::External)
                && tcx.crate_name(did.krate).as_str() == "alloc"
            {
                let path = ty::print::with_no_trimmed_paths!(tcx.def_path_str(did));
                if path != "alloc::raw_vec::RawVec::<T, A>::grow_one" {
                    return Err(format!("unsupported external helper {path}"));
                }
                let plan = crate::aggregate::grow_one(tcx, *instance)
                    .ok_or("unsupported RawVec layout")?;
                let name = tcx.symbol_name(*instance).name.to_string();
                if !names.insert(name.clone()) {
                    return Err("duplicate growth symbol".into());
                }
                programs.push((name, plan));
                continue;
            }
            if native_split {
                let path = rustc_middle::ty::print::with_no_trimmed_paths!(tcx.def_path_str(did));
                missing.remove(&path);
                eprintln!("GPUIR CUDA selected={path}");
            }
            if strict {
                let internal = matches!(data.linkage, rustc_attr_ir::Linkage::Internal);
                if let Some(action) = crate::future::lower(
                    tcx,
                    *instance,
                    internal,
                    &targets,
                    destination.as_ref().map(|_| &mut device),
                )? {
                    let name = tcx.symbol_name(*instance).name.to_string();
                    match action {
                        crate::future::Action::Identity => {}
                        crate::future::Action::Emit(plan) => programs.push((name, plan)),
                        crate::future::Action::Forward(target) => forwards.push((name, target)),
                    }
                    continue;
                }
            }
            if strict
                && matches!(data.linkage, rustc_attr_ir::Linkage::Internal)
                && matches!(instance.def,ty::InstanceKind::Shim(ty::ShimKind::DropGlue(_,Some(t))) if crate::cleanup::element(tcx,t).is_some())
            {
                // No field needs destruction after the direct method call.
                continue;
            }
            let destructor = strict
                && did.is_local()
                && matches!(tcx.def_kind(did), rustc_hir::def::DefKind::AssocFn)
                && tcx
                    .impl_of_assoc(did)
                    .and_then(|id| tcx.impl_opt_trait_ref(id))
                    .is_some_and(|tr| {
                        Some(tr.skip_binder().def_id) == tcx.lang_items().drop_trait()
                    });
            // Primitive comparison calls are now instructions. Only discard internal
            // copies of those methods, never a public symbol or a user implementation.
            if strict
                && !did.is_local()
                && matches!(data.linkage, rustc_attr_ir::Linkage::Internal)
                && matches!(tcx.def_kind(did), rustc_hir::def::DefKind::AssocFn)
                && tcx.impl_of_assoc(did).is_some_and(|id| {
                    let tr = tcx.impl_opt_trait_ref(id).map(|r| r.skip_binder().def_id);
                    tr.is_some()
                        && (tr == tcx.lang_items().partial_ord_trait()
                            || tr == tcx.lang_items().eq_trait())
                        && (tcx.type_of(id).skip_binder().is_integral()
                            || tcx.type_of(id).skip_binder().is_floating_point())
                })
            {
                continue;
            }
            if strict
                && !did.is_local()
                && matches!(data.linkage, rustc_attr_ir::Linkage::Internal)
                && matches!(tcx.crate_name(did.krate).as_str(), "alloc" | "core")
            {
                // Direct integer intrinsics become scalar instructions. No call to
                // the monomorphised fallback body remains in the object.
                if matches!(tcx.def_kind(did), rustc_hir::def::DefKind::Fn)
                    && (crate::scalar::integer_intrinsic(tcx, did).is_some()
                        || (tcx.intrinsic(did).is_some()
                            && tcx.item_name(did).as_str() == "cold_path"))
                {
                    continue;
                }
                let path = ty::print::with_no_trimmed_paths!(tcx.def_path_str(did));
                if let ty::InstanceKind::Shim(ty::ShimKind::DropGlue(_, Some(t))) = instance.def {
                    // The generated buffer loop consumes the corresponding slice glue.
                    let t = if let ty::Slice(element) = t.kind() {
                        if crate::cleanup::element(tcx, element).is_some() {
                            allocation_helpers.push(path);
                            continue;
                        }
                        element
                    } else {
                        t
                    };
                    if let ty::Adt(d, _) = t.kind() {
                        if !d.did().is_local()
                            && matches!(
                                ty::print::with_no_trimmed_paths!(tcx.def_path_str(d.did()))
                                    .as_str(),
                                "alloc::vec::Vec"
                                    | "alloc::string::String"
                                    | "alloc::raw_vec::RawVec"
                            )
                        {
                            allocation_helpers.push(path);
                            continue;
                        }
                    }
                }
                if matches!(
                    path.as_str(),
                    "alloc::raw_vec::RawVecInner::<A>::with_capacity_in"
                        | "alloc::raw_vec::RawVecInner::<A>::try_allocate_in"
                        | "alloc::raw_vec::RawVecInner::<A>::finish_grow"
                        | "alloc::raw_vec::RawVecInner::<A>::grow_amortized"
                        | "alloc::raw_vec::RawVec::<T, A>::grow_one"
                        | "alloc::vec::Vec::<T, A>::push_mut"
                        | "alloc::alloc::Global::grow_impl_runtime"
                        | "<alloc::alloc::Global as core::alloc::Allocator>::grow"
                        | "alloc::raw_vec::RawVecInner::<A>::deallocate"
                        | "alloc::raw_vec::RawVecInner::<A>::current_memory"
                        | "<alloc::raw_vec::RawVec<T, A> as core::ops::Drop>::drop"
                        | "<alloc::vec::Vec<T, A> as core::ops::Drop>::drop"
                        | "<alloc::alloc::Global as core::alloc::Allocator>::deallocate"
                        | "alloc::alloc::Global::alloc_impl_runtime"
                        | "<alloc::alloc::Global as core::alloc::Allocator>::allocate"
                        | "<alloc::alloc::Global as core::alloc::Allocator>::allocate_zeroed"
                        | "core::alloc::Layout::repeat_packed"
                        | "core::intrinsics::is_val_statically_known"
                ) {
                    allocation_helpers.push(path);
                    continue;
                }
                return Err(format!("unsupported internal helper {path}"));
            }
            if !did.is_local()
                || !matches!(instance.def, ty::InstanceKind::Item(_))
                || (!destructor
                    && !matches!(tcx.def_kind(did), rustc_hir::def::DefKind::Fn)
                    && !(strict && matches!(tcx.def_kind(did), rustc_hir::def::DefKind::AssocFn)))
            {
                return Err(format!("unsupported mono item {instance:?}"));
            }
            let sig = tcx.fn_sig(did).skip_binder().skip_binder();
            let name = tcx.symbol_name(*instance).name.to_string();
            let env = ty::TypingEnv::fully_monomorphized();
            let abi = tcx
                .fn_abi_of_instance(env.as_query_input((*instance, ty::List::empty())))
                .map_err(|_| "ABI lookup failed")?;
            let indirect_or_cast = matches!(
                abi.ret.mode,
                PassMode::Indirect { .. } | PassMode::Cast { .. }
            ) || abi
                .args
                .iter()
                .any(|a| matches!(a.mode, PassMode::Indirect { .. } | PassMode::Cast { .. }));
            let aggregate = strict && sig.abi() == ExternAbi::Rust && indirect_or_cast;
            let unit_scalar = strict
                && sig.abi() == ExternAbi::Rust
                && matches!(abi.ret.mode, PassMode::Ignore)
                && abi.ret.layout.ty.is_unit()
                && abi
                    .args
                    .iter()
                    .all(|a| matches!(a.mode, PassMode::Direct(_)));
            let unit_push = strict
                && sig.abi() == ExternAbi::Rust
                && !aggregate
                && !destructor
                && matches!(abi.ret.mode, PassMode::Ignore)
                && abi
                    .args
                    .iter()
                    .any(|arg| crate::aggregate::buffer_ref(tcx, arg.layout.ty).is_some())
                && abi.args.iter().all(|a| {
                    matches!(
                        a.mode,
                        PassMode::Direct(_) | PassMode::Pair(..) | PassMode::Ignore
                    )
                });
            if !matches!(sig.abi(), ExternAbi::C { unwind: false } | ExternAbi::Rust)
                || sig.c_variadic()
                || !(matches!(abi.ret.mode, PassMode::Direct(_) | PassMode::Pair(..))
                    || destructor && matches!(abi.ret.mode, PassMode::Ignore)
                    || unit_scalar
                    || unit_push
                    || aggregate)
                || (!aggregate
                    && !unit_push
                    && abi
                        .args
                        .iter()
                        .any(|a| !matches!(a.mode, PassMode::Direct(_) | PassMode::Pair(..))))
                || !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return Err(format!("{name}: unsupported symbol or calling convention"));
            }
            let body = tcx.instance_mir(instance.def);
            let specialized;
            let body = if instance.args.is_empty() {
                body
            } else {
                specialized = instance
                    .try_instantiate_mir_and_normalize_erasing_regions(
                        tcx,
                        env,
                        ty::EarlyBinder::bind(tcx, body.clone()),
                    )
                    .map_err(|_| "cannot normalize generic body")?;
                &specialized
            };
            if !names.insert(name.clone()) {
                return Err("repeated codegen symbol".into());
            }
            if aggregate || unit_push {
                let modes = std::iter::once(&abi.ret.mode)
                    .chain(abi.args.iter().map(|a| &a.mode))
                    .collect::<Vec<_>>();
                let index = (targets.len() + helpers.len())
                    .try_into()
                    .map_err(|_| "too many helper symbols")?;
                if let Some((plan, cleanup)) =
                    crate::aggregate::guarded_push(tcx, body, &modes, &targets, index)
                {
                    let helper = format!("{name}_gpuir_release");
                    if !names.insert(helper.clone()) {
                        return Err("duplicate release helper".into());
                    }
                    helpers.push(helper.clone());
                    programs.push((helper, cleanup));
                    programs.push((name, plan));
                    lowered_buffer_helper = true;
                    continue;
                }
                if let Some(plan) = crate::aggregate::capacity(tcx, body, &modes) {
                    lowered_buffer_helper = true;
                    programs.push((name, plan));
                    continue;
                }
                let plan = crate::scalar::indirect_results(tcx, body, &targets, &modes)
                    .or_else(|| crate::aggregate::lower(tcx, body, &modes, &targets))
                    .ok_or_else(|| format!("{name}: unsupported aggregate ABI or MIR"))?;
                // Zero-sized buffers can consume allocation or drop helpers
                // without emitting a runtime call.
                lowered_buffer_helper |= body.basic_blocks.iter().any(|bb| {
                    !bb.is_cleanup && matches!(bb.terminator.kind, TerminatorKind::Drop { .. })
                });
                programs.push((name, plan));
                continue;
            }
            if destructor {
                let plan = crate::scalar::destructor(tcx, body, &targets)
                    .ok_or("unsupported destructor body")?;
                programs.push((name, plan));
                continue;
            }
            if unit_scalar {
                let plan = crate::scalar::lower(tcx, body, &targets)
                    .ok_or("unsupported unit-returning MIR")?;
                programs.push((name, plan));
                continue;
            }
            if strict
                && sig.abi() == ExternAbi::Rust
                && abi.args.len() == body.arg_count
                && matches!(abi.ret.mode, PassMode::Direct(_))
                && abi
                    .args
                    .iter()
                    .all(|a| matches!(a.mode, PassMode::Direct(_)))
            {
                if let Some(plan) = crate::scalar::wide_integer(tcx, body) {
                    programs.push((name, plan));
                    continue;
                }
            }
            if strict
                && abi.args.len() == body.arg_count
                && (matches!(abi.ret.mode, PassMode::Direct(_))
                    || (sig.abi() == ExternAbi::Rust
                        && matches!(abi.ret.mode, PassMode::Pair(..))
                        && crate::scalar::tagged_word(tcx, body.return_ty())))
                && abi.args.iter().enumerate().all(|(i, a)| {
                    matches!(a.mode, PassMode::Direct(_))
                        || (matches!(a.mode, PassMode::Pair(..))
                            && (crate::scalar::pair(body, i + 1)
                                || (sig.abi() == ExternAbi::Rust
                                    && crate::scalar::tagged_word(tcx, a.layout.ty))))
                })
            {
                // Preserve the closed-form reduction and register-resident loop
                // optimisations before trying the general scalar instruction stream.
                let specialised = body.args_iter().any(|a| body.local_decls[a].ty.is_ref())
                    && lower(
                        tcx,
                        body,
                        name.clone(),
                        &mut std::collections::BTreeSet::new(),
                    )
                    .ok()
                    .is_some_and(|g| crate::native::plan(&g).is_some());
                if let Some(program) = (!specialised)
                    .then(|| crate::scalar::lower(tcx, body, &targets))
                    .flatten()
                {
                    programs.push((name, program));
                    continue;
                }
                if let Some(target) = crate::scalar::forwarded(tcx, body) {
                    forwards.push((name, target));
                    continue;
                }
            }
            // Borrowed buffer descriptors and slice pairs can have register
            // ABIs even when their MIR accesses aggregate fields.
            if strict
                && sig.abi() == ExternAbi::Rust
                && std::iter::once(&abi.ret).chain(abi.args.iter()).any(|arg| {
                    (matches!(arg.mode, PassMode::Pair(..))
                        && crate::aggregate::slice_abi(arg.layout.ty))
                        || crate::aggregate::buffer_ref(tcx, arg.layout.ty).is_some()
                })
            {
                let modes = std::iter::once(&abi.ret.mode)
                    .chain(abi.args.iter().map(|a| &a.mode))
                    .collect::<Vec<_>>();
                if let Some(plan) = crate::aggregate::lower(tcx, body, &modes, &targets) {
                    programs.push((name, plan));
                    continue;
                }
            }
            let graph =
                lower(tcx, body, name.clone(), &mut called).map_err(|e| format!("{name}: {e}"))?;
            if abi.args.len() != graph.params
                || abi.args.iter().zip(&graph.locals[1..]).any(|(a, t)| {
                    matches!(a.mode, PassMode::Pair(..))
                        != matches!(t, Ty::Slice(..) | Ty::Tuple | Ty::Dyn)
                })
            {
                return Err(format!("{name}: ABI argument layout mismatch"));
            }
            if !graph.checked() && !matches!(abi.ret.mode, PassMode::Direct(_)) {
                return Err("aggregate return requires a Rust bridge".into());
            }
            let pair = matches!(abi.ret.mode, PassMode::Pair(..));
            graphs.push((graph, sig.abi() == ExternAbi::Rust, pair));
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "selected functions absent from codegen: {missing:?}"
        ));
    }
    for (name, target) in forwards {
        let (_, program) = programs
            .iter()
            .find(|(s, _)| *s == target)
            .ok_or_else(|| format!("{name}: no direct CUDA target {target}"))?;
        programs.push((name, program.clone()));
    }
    if graphs.is_empty() && programs.is_empty() {
        return Err("no eligible functions".into());
    }
    if !allocation_helpers.is_empty()
        && !lowered_buffer_helper
        && !programs
            .iter()
            .any(|(_, p)| p[0] == 6 && p[5..].as_chunks::<8>().0.iter().any(|op| op[0] == 52))
    {
        return Err(format!(
            "unconsumed allocation helpers {allocation_helpers:?}"
        ));
    }
    if !called.is_subset(&names) {
        return Err("callee missing from compilation unit".into());
    }
    targets.extend(helpers);
    let mut unit = emit_unit(
        graphs,
        programs,
        tcx.sess.opts.output_types.contains_key(&OutputType::Object),
    )?;
    // Resolve calls only after specialised and forwarded functions have joined the batch.
    let indices: std::collections::BTreeMap<_, _> = unit
        .native
        .iter()
        .enumerate()
        .map(|(i, (s, _))| (s.clone(), i as u32))
        .collect();
    for (_, program) in &mut unit.native {
        if program[0] != 6 {
            continue;
        }
        for op in program[5..].as_chunks_mut::<8>().0 {
            if matches!(op[0], 40 | 42 | 43 | 48) {
                let name = targets.get(op[7] as usize).ok_or("bad call index")?;
                op[7] = *indices.get(name).ok_or("missing direct call target")?;
            }
        }
    }
    if let Some(path) = destination {
        let path = std::path::PathBuf::from(path);
        let cuda = device.generate(&unit.native, &path)?;
        unit.device = Some((path, cuda));
    }
    Ok(unit)
}

fn emit_unit(
    graphs: Vec<(Graph, bool, bool)>,
    mut native: crate::native::Batch,
    object: bool,
) -> Result<crate::bridge::Unit, String> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut callers = BTreeMap::<String, Vec<String>>::new();
    let mut pending = Vec::new();
    for (g, _, _) in &graphs {
        if g.checked() {
            pending.push(g.name.clone());
        }
        for block in &g.blocks {
            if let Exit::Call { symbol, .. } = &block.exit {
                callers
                    .entry(symbol.clone())
                    .or_default()
                    .push(g.name.clone());
            }
        }
    }
    let called: BTreeSet<_> = callers.keys().cloned().collect();
    let mut checked = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if checked.insert(name.clone()) {
            pending.extend(callers.remove(&name).unwrap_or_default());
        }
    }
    let mut declarations = String::new();
    if graphs.iter().any(|(g, _, _)| g.locals.contains(&Ty::Dyn)) {
        declarations.push_str("typedef unsigned (*GpuMethod)(const void *, unsigned);\n");
    }
    let (mut source, mut rust, mut cases) = (String::new(), String::new(), String::new());
    // Status 0 means success and 1 carries a bounds error. Other tags identify a block.
    let mut base = 2;
    let use_native = !object
        && (!crate::split::enabled() || crate::split::native())
        && std::env::var_os("GPUIR_NATIVE").is_some();
    let mut plans = BTreeMap::new();
    if use_native {
        for (g, rust, pair) in &graphs {
            if *rust && *pair && !called.contains(&g.name) {
                if let Some(p) = crate::native::enum_plan(g) {
                    plans.insert(g.name.clone(), p);
                }
            } else if !checked.contains(&g.name) {
                if let Some(p) = crate::native::plan(g) {
                    plans.insert(g.name.clone(), p);
                }
            }
        }
    }
    for (i, (mut graph, rust_abi, _)) in graphs.into_iter().enumerate() {
        graph.forwards_failure = checked.contains(&graph.name);
        if let Some(plan) = plans.get(&graph.name).copied().or_else(|| {
            if std::env::var("GPUIR_COMPOSE").as_deref() == Ok("0") {
                None
            } else {
                crate::native::compose(&graph, &plans)
            }
        }) {
            if !graph.checked() {
                declarations.push_str(&format!("{};\n", graph.signature()?));
            }
            native.push((graph.name.clone(), plan.to_vec()));
            continue;
        }
        if crate::scalar::required() || crate::split::native() {
            return Err(format!(
                "{}: direct CUDA generation unavailable, no fallback permitted",
                graph.name
            ));
        }
        if graph.checked() {
            if !rust_abi || object {
                return Err("panic handling requires a Rust ABI rlib".into());
            }
            rust.push_str(&crate::bridge::wrapper(&graph, i)?);
            crate::bridge::messages(&graph, base, &mut cases);
        }
        declarations.push_str(&format!("{};\n", graph.signature()?));
        source.push_str(&graph.emit(&checked, base)?);
        base += graph.blocks.len();
        if source.len() + declarations.len() + rust.len() + cases.len() > 4 * 1024 * 1024 {
            return Err("translation unit exceeds 4 MiB".into());
        }
    }
    if !rust.is_empty() {
        rust.push_str(&format!("fn raise_failure(code:usize)->!{{match code{{{cases}_=>panic!(\"invalid GPUIR failure code\")}}}}"));
    }
    Ok(crate::bridge::Unit {
        device: None,
        native,
        only_native: source.is_empty(),
        c: declarations + &source,
        rust,
    })
}

fn scalar(t: ty::Ty<'_>) -> Result<Ty, String> {
    match t.kind() {
        ty::Uint(ty::UintTy::U8) => Ok(Ty::U8),
        ty::Uint(ty::UintTy::U16) => Ok(Ty::U16),
        ty::Uint(ty::UintTy::U64) => Ok(Ty::U64),
        ty::Uint(ty::UintTy::U32) => Ok(Ty::U32),
        ty::Uint(ty::UintTy::Usize) => Ok(Ty::Usize),
        ty::Never => Ok(Ty::Never),
        ty::Ref(_, inner, m) if !m.is_mut() && matches!(inner.kind(), ty::Dynamic(..)) => {
            Ok(Ty::Dyn)
        }
        ty::Tuple(fields)
            if fields.len() == 2
                && matches!(fields[0].kind(), ty::Uint(ty::UintTy::U32))
                && matches!(fields[1].kind(), ty::Bool) =>
        {
            Ok(Ty::Overflow)
        }
        ty::Tuple(fields)
            if fields.len() == 2
                && fields
                    .iter()
                    .all(|t| matches!(t.kind(), ty::Uint(ty::UintTy::U32))) =>
        {
            Ok(Ty::Tuple)
        }
        ty::Ref(_, inner, m) if matches!(inner.kind(), ty::Slice(_)) => {
            let ty::Slice(elem) = inner.kind() else {
                return Err("slice type".into());
            };
            let width = match scalar(elem)? {
                Ty::U8 => Width::Byte,
                Ty::U16 => Width::Short,
                Ty::U32 => Width::Word,
                Ty::U64 => Width::Long,
                _ => return Err("unsupported slice element".into()),
            };
            Ok(Ty::Slice(m.is_mut(), width))
        }
        ty::Bool => Ok(Ty::Bool),
        ty::Ref(_, inner, m) if matches!(inner.kind(), ty::Uint(ty::UintTy::U32)) => {
            Ok(if m.is_mut() {
                Ty::Exclusive
            } else {
                Ty::Shared
            })
        }
        _ => Err(format!("unsupported type {t:?}")),
    }
}

struct Places<'a, 'tcx> {
    tcx: TyCtxt<'tcx>,
    body: &'a Body<'tcx>,
}

impl<'tcx> Places<'_, 'tcx> {
    fn place(&self, p: Place<'tcx>) -> Result<String, String> {
        let i = p.local.index();
        match p.projection[..] {
            [] => Ok(format!("v{i}")),
            [ProjectionElem::Deref] => Ok(format!("(*v{i})")),
            [ProjectionElem::Deref, ProjectionElem::Index(index)] => {
                Ok(format!("v{i}[v{}]", index.index()))
            }
            [ProjectionElem::Deref, ProjectionElem::Field(field, t)] => {
                let ty::Ref(_, record, mutability) = self.body.local_decls[p.local].ty.kind()
                else {
                    return Err("expected a reference".into());
                };
                let layout = self
                    .tcx
                    .layout_of(ty::TypingEnv::fully_monomorphized().as_query_input(record))
                    .map_err(|_| "unknown record layout")?;
                let offset = layout.fields.offset(field.index()).bytes();
                let ty = scalar(t)?;
                if !matches!(ty, Ty::U8 | Ty::U16 | Ty::U32 | Ty::U64 | Ty::Usize) {
                    return Err("unsupported field type".into());
                }
                let qualifier = if mutability.is_mut() { "" } else { "const " };
                Ok(format!(
                    "(*(({qualifier}{} *)(v{i} + {offset}ULL)))",
                    ty.c()
                ))
            }
            [ProjectionElem::Field(f, _)] if f.index() < 2 => Ok(if f.index() == 0 {
                format!("v{i}")
            } else {
                format!("second{i}")
            }),
            [ProjectionElem::Downcast(_, variant), ProjectionElem::Field(field, _)]
                if variant.index() == 1 && field.index() == 0 =>
            {
                Ok(format!("v{i}"))
            }
            _ => Err("unsupported place projection".into()),
        }
    }

    fn value(&self, v: &Operand<'tcx>) -> Result<String, String> {
        match v {
            Operand::Copy(p) | Operand::Move(p) => self.place(*p),
            Operand::Constant(c) => {
                let ty = scalar(c.const_.ty())?;
                if !matches!(
                    ty,
                    Ty::Usize | Ty::U32 | Ty::Bool | Ty::U8 | Ty::U16 | Ty::U64
                ) {
                    return Err("reference constant".into());
                }
                let n = c
                    .const_
                    .try_to_scalar_int()
                    .ok_or("non-scalar constant")?
                    .to_bits_unchecked();
                if matches!(ty, Ty::Usize | Ty::U64) {
                    return Ok(format!("{n}ULL"));
                }
                Ok(format!(
                    "{}u",
                    u32::try_from(n).map_err(|_| "wide constant")?
                ))
            }
            _ => Err("unsupported operand".into()),
        }
    }

    fn expr(&self, e: &Rvalue<'tcx>) -> Result<String, String> {
        let value = |v| self.value(v);
        match e {
            Rvalue::Cast(CastKind::IntToInt, x, t) => {
                let ty = scalar(*t)?;
                if !matches!(ty, Ty::U8 | Ty::U16 | Ty::U32 | Ty::U64 | Ty::Usize) {
                    return Err("unsupported cast".into());
                }
                Ok(format!("(({}){})", ty.c(), value(x)?))
            }
            Rvalue::Use(x, _) => value(x),
            Rvalue::Ref(_, _, p) => Ok(format!("&{}", self.place(*p)?)),
            Rvalue::UnaryOp(UnOp::PtrMetadata, Operand::Copy(p) | Operand::Move(p))
                if p.projection.is_empty() =>
            {
                Ok(format!("len{}", p.local.index()))
            }
            Rvalue::BinaryOp(op, pair) => {
                let sym = match op {
                    BinOp::Add | BinOp::AddUnchecked => "+",
                    BinOp::Sub | BinOp::SubUnchecked => "-",
                    BinOp::Mul | BinOp::MulUnchecked => "*",
                    BinOp::Div => "/",
                    BinOp::Rem => "%",
                    BinOp::BitAnd => "&",
                    BinOp::BitOr => "|",
                    BinOp::BitXor => "^",
                    BinOp::Eq => "==",
                    BinOp::Ne => "!=",
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    BinOp::Ge => ">=",
                    _ => return Err(format!("unsupported binary operation {op:?}")),
                };
                let a = value(&pair.0)?;
                // Unsigned short multiplication otherwise promotes to signed int in C.
                let a = if matches!(
                    pair.0.ty(&self.body.local_decls, self.tcx).kind(),
                    ty::Uint(ty::UintTy::U8 | ty::UintTy::U16)
                ) {
                    format!("(unsigned){a}")
                } else {
                    a
                };
                Ok(format!("{a} {sym} {}", value(&pair.1)?))
            }
            _ => Err(format!("unsupported rvalue {e:?}")),
        }
    }
}
fn guard_message(msg: &AssertKind<Operand<'_>>) -> Result<&'static str, String> {
    match msg {
        AssertKind::Overflow(BinOp::Add, ..) => Ok("attempt to add with overflow"),
        AssertKind::Overflow(BinOp::Sub, ..) => Ok("attempt to subtract with overflow"),
        AssertKind::Overflow(BinOp::Mul, ..) => Ok("attempt to multiply with overflow"),
        AssertKind::DivisionByZero(_) => Ok("attempt to divide by zero"),
        AssertKind::RemainderByZero(_) => {
            Ok("attempt to calculate the remainder with a divisor of zero")
        }
        _ => Err("unsupported assertion".into()),
    }
}

fn enum_return<'tcx>(
    places: &Places<'_, 'tcx>,
    tcx: TyCtxt<'tcx>,
    e: &Rvalue<'tcx>,
    ty: Ty,
) -> Result<(usize, String), String> {
    match e {
        Rvalue::Aggregate(kind, fields) if fields.len() == 1 => {
            let AggregateKind::Adt(_, v, ..) = **kind else {
                return Err("not an enum".into());
            };
            Ok((v.index(), places.value(&fields.raw[0])?))
        }
        Rvalue::Use(Operand::Constant(c), _) => {
            let Const::Val(val, t) = c.const_ else {
                return Err("unevaluated enum".into());
            };
            let parts = tcx
                .try_destructure_mir_constant_for_user_output(val, t)
                .ok_or("invalid enum")?;
            let tag = parts.variant.ok_or("missing discriminant")?.index();
            if ty == Ty::SomePayload && tag == 0 && parts.fields.is_empty() {
                return Ok((0, "0u".into()));
            }
            let [(field, _)] = parts.fields[..] else {
                return Err("non-scalar enum".into());
            };
            let n = field
                .try_to_scalar_int()
                .ok_or("invalid enum payload")?
                .to_bits_unchecked();
            Ok((tag, format!("{n}u")))
        }
        _ => Err("unsupported enum construction".into()),
    }
}

fn lower<'tcx>(
    tcx: TyCtxt<'tcx>,
    body: &Body<'tcx>,
    name: String,
    called: &mut std::collections::BTreeSet<String>,
) -> Result<Graph, String> {
    let places = Places { tcx, body };
    let value = |v| places.value(v);
    let place = |p| places.place(p);
    let locals = body
        .local_decls
        .iter()
        .map(|d| match d.ty.kind() {
            ty::Adt(def,args) if tcx.is_diagnostic_item(sym::Result,def.did()) &&
                args.type_at(0)==tcx.types.u32 && args.type_at(1)==tcx.types.u32 => Ok(Ty::Result),
            ty::Ref(_,inner,m) if matches!(inner.kind(),ty::Adt(def,_)
                if def.is_struct() && !def.repr().packed() && inner.is_sized(tcx,ty::TypingEnv::fully_monomorphized()))=>Ok(Ty::Record(m.is_mut())),
            ty::Adt(def, args)
                if tcx.is_diagnostic_item(sym::Option, def.did())
                    && args.type_at(0) == tcx.types.u32 =>
            {
                Ok(Ty::SomePayload)
            }
            _ => scalar(d.ty),
        })
        .collect::<Result<Vec<_>, _>>()?;
    for (i, t) in locals.iter().enumerate() {
        if (i > body.arg_count && matches!(t, Ty::Slice(..) | Ty::Tuple | Ty::Result | Ty::Dyn))
            || (i > 0
                && i <= body.arg_count
                && matches!(t, Ty::Never | Ty::SomePayload | Ty::Result | Ty::Overflow))
        {
            return Err("unsupported aggregate local or argument".into());
        }
    }
    let mut blocks = Vec::new();
    for bb in body.basic_blocks.iter() {
        let mut assignments = Vec::new();
        for s in &bb.statements {
            match &s.kind {
                StatementKind::Assign(pair) => {
                    let idx = pair.0.local.index();
                    if matches!(locals[idx], Ty::Slice(..) | Ty::Tuple | Ty::Dyn)
                        && pair.0.projection.is_empty()
                    {
                        return Err("whole pair reassignment".into());
                    }
                    if idx == 0 && matches!(locals[0], Ty::SomePayload | Ty::Result) {
                        let (tag, payload) = enum_return(&places, tcx, &pair.1, locals[0])?;
                        assignments.push(("failure[1]".into(), tag.to_string()));
                        assignments.push(("v0".into(), payload));
                        continue;
                    }
                    if locals[idx] == Ty::Overflow {
                        let Rvalue::BinaryOp(op, operands) = &pair.1 else {
                            return Err("unsupported overflow tuple".into());
                        };
                        let (a, b) = (value(&operands.0)?, value(&operands.1)?);
                        let sym = match op {
                            BinOp::AddWithOverflow => "+",
                            BinOp::SubWithOverflow => "-",
                            BinOp::MulWithOverflow => "*",
                            _ => return Err("overflow operator".into()),
                        };
                        assignments.push((
                            format!("second{idx}"),
                            format!("((unsigned long long){a} {sym} {b}) > 4294967295ULL"),
                        ));
                        assignments.push((format!("v{idx}"), format!("{a} {sym} {b}")));
                        continue;
                    }
                    // Optimized Range::next can retain a Some temporary after removing its tag test.
                    let rhs = match &pair.1 {
                        Rvalue::Aggregate(kind, fields)
                            if locals[pair.0.local.index()] == Ty::SomePayload
                                && matches!(**kind,AggregateKind::Adt(_,v,..) if v.index()==1)
                                && fields.len() == 1 =>
                        {
                            value(&fields.raw[0])?
                        }
                        e => places.expr(e)?,
                    };
                    assignments.push((place(pair.0)?, rhs));
                }
                StatementKind::StorageLive(_)
                | StatementKind::StorageDead(_)
                | StatementKind::Nop => (),
                other => return Err(format!("unsupported statement {other:?}")),
            }
        }
        let exit = match &bb.terminator.kind {
            TerminatorKind::Return => Exit::Return,
            TerminatorKind::Goto { target, .. } => Exit::Jump(target.index()),
            TerminatorKind::Assert {
                cond,
                expected,
                msg,
                target,
                unwind,
                ..
            } if !matches!(unwind, UnwindAction::Cleanup(_)) => match &**msg {
                AssertKind::BoundsCheck { len, index } => Exit::Bounds {
                    cond: value(cond)?,
                    expected: *expected,
                    len: value(len)?,
                    index: value(index)?,
                    next: target.index(),
                },
                reason => Exit::Guard(
                    value(cond)?,
                    *expected,
                    target.index(),
                    guard_message(reason)?,
                ),
            },
            TerminatorKind::Call {
                func: Operand::Constant(func),
                args,
                target: None,
                unwind,
                ..
            } if !matches!(unwind, UnwindAction::Cleanup(_)) => {
                let ty::FnDef(did, _) = func.const_.ty().kind() else {
                    return Err("indirect panic".into());
                };
                if Some(did) != tcx.lang_items().panic_fn() || args.len() != 1 {
                    return Err("unsupported divergent call".into());
                }
                let Operand::Constant(msg) = &args[0].node else {
                    return Err("dynamic panic".into());
                };
                let Const::Val(val, _) = msg.const_ else {
                    return Err("non-literal panic".into());
                };
                let bytes = val
                    .try_get_slice_bytes_for_diagnostics(tcx)
                    .ok_or("invalid message")?;
                Exit::Panic(
                    std::str::from_utf8(bytes)
                        .map_err(|_| "invalid panic text")?
                        .into(),
                )
            }
            TerminatorKind::Call {
                func: Operand::Constant(func),
                args,
                destination,
                target: Some(next),
                unwind,
                ..
            } if !matches!(unwind, UnwindAction::Cleanup(_)) => {
                let ty::FnDef(did, types) = func.const_.ty().kind() else {
                    return Err("indirect call".into());
                };
                if !did.is_local()
                    || !matches!(
                        tcx.def_kind(did),
                        rustc_hir::def::DefKind::Fn | rustc_hir::def::DefKind::AssocFn
                    )
                {
                    return Err("nonlocal or indirect call".into());
                }
                let callee = ty::Instance::try_resolve(
                    tcx,
                    ty::TypingEnv::fully_monomorphized(),
                    did,
                    types.skip_binder(),
                )
                .map_err(|_| "instance resolution failed")?
                .ok_or("unresolved generic call")?;
                if let ty::InstanceKind::Virtual(_, slot) = callee.def {
                    let sig = tcx.fn_sig(did).skip_binder().skip_binder();
                    // Only allow non-unwinding callbacks with exactly this verified ABI.
                    if !matches!(sig.abi(), ExternAbi::C { unwind: false })
                        || sig.c_variadic()
                        || sig.inputs().len() != 2
                        || sig.inputs()[1] != tcx.types.u32
                        || sig.output() != tcx.types.u32
                        || args.len() != 2
                        || !matches!(unwind, UnwindAction::Unreachable)
                    {
                        return Err("virtual method must be extern C fn(&self, u32) -> u32".into());
                    }
                    let (Operand::Copy(receiver) | Operand::Move(receiver)) = &args[0].node else {
                        return Err("virtual receiver".into());
                    };
                    let i = receiver.local.index();
                    if !receiver.projection.is_empty() || locals[i] != Ty::Dyn {
                        return Err("expected shared trait object".into());
                    }
                    assignments.push((
                        place(*destination)?,
                        format!("table{i}[{slot}](v{i}, {})", value(&args[1].node)?),
                    ));
                    blocks.push(Block {
                        assignments,
                        exit: Exit::Jump(next.index()),
                    });
                    continue;
                }
                let symbol = tcx.symbol_name(callee).name.to_string();
                let inputs = args
                    .iter()
                    .map(|a| {
                        if let Operand::Copy(p) | Operand::Move(p) = &a.node {
                            if !p.projection.is_empty() {
                                return value(&a.node);
                            }
                            let i = p.local.index();
                            match locals[i] {
                                Ty::Slice(..) => return Ok(format!("v{i},len{i}")),
                                Ty::Tuple => return Ok(format!("v{i},second{i}")),
                                Ty::Dyn => return Ok(format!("v{i},table{i}")),
                                _ => (),
                            }
                        }
                        value(&a.node)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if matches!(
                    locals[destination.local.index()],
                    Ty::SomePayload | Ty::Result
                ) {
                    return Err("internal aggregate call result".into());
                }
                called.insert(symbol.clone());
                Exit::Call {
                    symbol,
                    inputs,
                    destination: place(*destination)?,
                    next: next.index(),
                }
            }
            TerminatorKind::SwitchInt { discr, targets } => {
                let cases = targets
                    .iter()
                    .map(|(n, to)| Ok((u64::try_from(n).map_err(|_| "wide switch")?, to.index())))
                    .collect::<Result<Vec<_>, String>>()?;
                Exit::Switch(value(discr)?, cases, targets.otherwise().index())
            }
            other => return Err(format!("unsupported terminator {other:?}")),
        };
        blocks.push(Block { assignments, exit });
    }
    Ok(Graph {
        name,
        params: body.arg_count,
        locals,
        blocks,
        forwards_failure: false,
    })
}
