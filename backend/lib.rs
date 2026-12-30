//! GPUIR Win64 rustc codegen backend. Build with the pinned rustc-dev toolchain.
#![feature(rustc_private)]
extern crate rustc_abi;
extern crate rustc_attr_ir;
extern crate rustc_codegen_llvm;
extern crate rustc_codegen_ssa;
extern crate rustc_driver;
extern crate rustc_hir;
extern crate rustc_middle;
extern crate rustc_session;
extern crate rustc_span;
extern crate rustc_structures;
extern crate rustc_symbol_mangling;
extern crate rustc_target;

use rustc_codegen_ssa::traits::CodegenBackend;
use rustc_codegen_ssa::{CompiledModule, CompiledModules, CrateInfo, ModuleKind, TargetConfig};
use rustc_middle::dep_graph::IncrCompSession;
use rustc_middle::ty::TyCtxt;
use rustc_session::config::{OutputFilenames, PrintRequest};
use rustc_session::output::OutputType;
use rustc_session::{CodegenBackendInit, EarlySession, Session};
use std::{any::Any, fs, path::PathBuf, process::Command, sync::Arc};
mod aggregate;
mod bridge;
mod cleanup;
mod device_future;
mod future;
mod graph;
mod lower;
mod native;
mod panic_sites;
mod scalar;
mod split;

struct Backend(Box<dyn CodegenBackend>);
struct GpuJob(CompiledModules, Arc<OutputFilenames>);
struct SplitJob(CompiledModule, Box<dyn Any>);

/// Entry point loaded by -Zcodegen-backend.
#[unsafe(no_mangle)]
pub fn __rustc_codegen_backend() -> Box<dyn CodegenBackend> {
    Box::new(Backend(rustc_codegen_llvm::LlvmCodegenBackend::new()))
}

impl CodegenBackend for Backend {
    fn provide(&self, providers: &mut rustc_middle::util::Providers) {
        self.0.provide(providers);
        if split::enabled() {
            providers.queries.codegen_unit = split::host_unit;
        }
    }
    fn name(&self) -> &'static str {
        "gpuir"
    }
    fn init(&mut self, s: &EarlySession) -> (CodegenBackendInit, TargetConfig) {
        self.0.init(s)
    }
    fn target_cpu(&self, s: &Session) -> String {
        self.0.target_cpu(s)
    }
    fn print(&self, r: &PrintRequest, out: &mut String, s: &Session) {
        self.0.print(r, out, s)
    }
    fn print_passes(&self) {
        self.0.print_passes()
    }
    fn print_version(&self) {
        self.0.print_version()
    }
    fn has_zstd(&self) -> bool {
        self.0.has_zstd()
    }
    fn has_mnemonic(&self, s: &Session, name: &str) -> bool {
        self.0.has_mnemonic(s, name)
    }

    fn codegen_crate<'tcx>(&self, tcx: TyCtxt<'tcx>) -> Box<dyn Any> {
        let source = match lower::unit(tcx) {
            Ok(s) => s,
            Err(reason) => {
                if std::env::var_os("GPUIR_CUDA_FUTURE").is_none()
                    && !scalar::required()
                    && !split::enabled()
                    && std::env::var("GPUIR_ALLOW_LLVM").as_deref() == Ok("1")
                {
                    eprintln!("GPUIR: LLVM fallback for entire crate: {reason}");
                    return self.0.codegen_crate(tcx);
                }
                tcx.sess.dcx().fatal(format!("GPUIR: {reason}"))
            }
        };
        if (scalar::required() || split::native())
            && (!source.only_native || !source.rust.is_empty() || source.native.is_empty())
        {
            tcx.sess.dcx().fatal("GPUIR: direct CUDA generation required for every function, adapters and fallback disabled");
        }
        let outputs = Arc::clone(tcx.output_filenames(()));
        let name = format!("gpuir_{}", std::process::id());
        let obj = outputs.temp_path_for_cgu(OutputType::Object, &name);
        if !source.only_native {
            compile(&source.c, &obj)
                .unwrap_or_else(|e| tcx.sess.dcx().fatal(format!("GPUIR: {e}")));
        }
        let native_object = if !source.native.is_empty() {
            let path = if source.only_native {
                obj.clone()
            } else {
                obj.with_extension("native.obj")
            };
            native::compile(tcx, &source.native, &path)
                .unwrap_or_else(|e| tcx.sess.dcx().fatal(format!("GPUIR native: {e}")));
            (!source.only_native).then_some(path)
        } else {
            None
        };
        if let Some((path, code)) = source.device {
            use std::io::Write;
            std::fs::File::create_new(path)
                .and_then(|mut f| f.write_all(code.as_bytes()))
                .unwrap_or_else(|e| tcx.sess.dcx().fatal(format!("CUDA future export: {e}")));
        }
        let bridge = if source.rust.is_empty() {
            None
        } else {
            eprintln!("GPUIR: compiling Rust ABI and panic adapters with rustc/LLVM");
            Some(
                bridge::compile(tcx, &source.rust, &obj)
                    .unwrap_or_else(|e| tcx.sess.dcx().fatal(format!("GPUIR panic bridge: {e}"))),
            )
        };
        let module = CompiledModule {
            name,
            kind: ModuleKind::Regular,
            object: Some(obj),
            global_asm_object: bridge,
            dwarf_object: None,
            bytecode: None,
            assembly: None,
            llvm_ir: None,
        };
        if split::enabled() {
            if split::native() {
                eprintln!("GPUIR: host functions compiled by LLVM, selected functions by CUDA");
            } else {
                eprintln!("GPUIR: host functions compiled by LLVM, selected functions by gpucc");
            }
            return Box::new(SplitJob(module, self.0.codegen_crate(tcx)));
        }
        let mut modules = vec![module];
        if let Some(path) = native_object {
            modules.push(CompiledModule {
                name: format!("gpuir_native_{}", std::process::id()),
                kind: ModuleKind::Regular,
                object: Some(path),
                global_asm_object: None,
                dwarf_object: None,
                bytecode: None,
                assembly: None,
                llvm_ir: None,
            });
        }
        Box::new(GpuJob(
            CompiledModules {
                modules,
                allocator_module: None,
            },
            outputs,
        ))
    }

    fn join_codegen(
        &self,
        job: Box<dyn Any>,
        s: &Session,
        inc: Option<&mut IncrCompSession>,
    ) -> Box<dyn Any> {
        match job.downcast::<SplitJob>() {
            Ok(split) => {
                let SplitJob(gpu, host) = *split;
                // With LTO disabled LLVM can already have final objects at join.
                match self
                    .0
                    .join_codegen(host, s, inc)
                    .downcast::<CompiledModules>()
                {
                    Ok(mut modules) => {
                        modules.modules.push(gpu);
                        modules
                    }
                    Err(pending) => Box::new(SplitJob(gpu, pending)),
                }
            }
            Err(job) if job.is::<GpuJob>() => job,
            Err(job) => self.0.join_codegen(job, s, inc),
        }
    }

    fn perform_lto(
        &self,
        job: Box<dyn Any>,
        s: &Session,
        inc: Option<&mut IncrCompSession>,
        info: &CrateInfo,
    ) -> CompiledModules {
        match job.downcast::<GpuJob>() {
            Ok(job) => {
                let GpuJob(modules, outputs) = *job;
                rustc_codegen_ssa::back::write::produce_final_output_artifacts(
                    s, &modules, &outputs,
                );
                modules
            }
            Err(other) => match other.downcast::<SplitJob>() {
                Ok(split) => {
                    let SplitJob(gpu, host) = *split;
                    let mut modules = self.0.perform_lto(host, s, inc, info);
                    modules.modules.push(gpu);
                    modules
                }
                Err(other) => self.0.perform_lto(other, s, inc, info),
            },
        }
    }
}

fn compile(source: &str, obj: &std::path::Path) -> Result<(), String> {
    use std::io::Write;
    let exe = PathBuf::from(std::env::var_os("GPUCC").ok_or("set GPUCC to an absolute path")?);
    if !exe.is_absolute() || !exe.is_file() {
        return Err("invalid GPUCC path".into());
    }
    let c = obj.with_extension("gpuir.c");
    let mut file = fs::File::create_new(&c).map_err(|e| e.to_string())?;
    file.write_all(source.as_bytes())
        .map_err(|e| e.to_string())?;
    drop(file);
    let status = Command::new(exe)
        .args(["--target=win64", "--profile", "-c"])
        .arg(&c)
        .arg("-o")
        .arg(obj)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("gpucc failed ({status}), see {}", c.display()));
    }
    if fs::metadata(obj).map_err(|e| e.to_string())?.len() < 20 {
        return Err("empty object".into());
    }
    fs::remove_file(c).map_err(|e| e.to_string())
}
