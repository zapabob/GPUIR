//! Keep Rust unwinding entirely outside C frames. No generated GPU frame owns Drop data.
use crate::graph::{Exit, Graph, Ty};
use rustc_middle::ty::TyCtxt;
use rustc_target::spec::PanicStrategy;
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub struct Unit {
    pub device: Option<(PathBuf, String)>,
    pub native: crate::native::Batch,
    pub only_native: bool,
    pub c: String,
    pub rust: String,
}

pub fn wrapper(g: &Graph, id: usize) -> Result<String, String> {
    let mut params = Vec::new();
    let mut args = Vec::new();
    let mut internal = Vec::new();
    for (i, &local) in g.locals.iter().enumerate().take(g.params + 1).skip(1) {
        let ty = match local {
            Ty::U8 => "u8",
            Ty::U16 => "u16",
            Ty::U64 => "u64",
            Ty::U32 => "u32",
            Ty::Usize => "usize",
            Ty::Bool => "bool",
            Ty::Shared => "*const u32",
            Ty::Exclusive => "*mut u32",
            Ty::Record(false) => "*const u8",
            Ty::Record(true) => "*mut u8",
            Ty::Slice(mutable, width) => {
                let (borrow, ptr, method) = if mutable {
                    ("&mut ", "*mut ", "as_mut_ptr")
                } else {
                    ("&", "*const ", "as_ptr")
                };
                let elem = width.rust();
                params.push(format!("v{i}:{borrow}[{elem}]"));
                internal.push(format!("v{i}:{ptr}{elem},len{i}:usize"));
                args.push(format!("v{i}.{method}(),v{i}.len()"));
                continue;
            }
            Ty::Tuple => {
                params.push(format!("v{i}:(u32,u32)"));
                internal.push(format!("v{i}:u32,second{i}:u32"));
                args.push(format!("v{i}.0,v{i}.1"));
                continue;
            }
            _ => return Err("unsupported panic bridge parameter".into()),
        };
        params.push(format!("v{i}:{ty}"));
        internal.push(format!("v{i}:{ty}"));
        args.push(format!("v{i}"));
    }
    internal.push("failure:*mut usize".into());
    args.push("failure.as_mut_ptr()".into());
    let (ret, raw, success) = match g.locals[0] {
        Ty::U32 => ("u32", "u32", "result"),
        Ty::Usize => ("usize", "usize", "result"),
        Ty::U64 => ("u64", "u64", "result"),
        Ty::SomePayload => (
            "Option<u32>",
            "u32",
            "if failure[1]==1 {Some(result)} else {None}",
        ),
        Ty::Result => (
            "Result<u32,u32>",
            "u32",
            "if failure[1]==0 {Ok(result)} else {Err(result)}",
        ),
        _ => return Err("unsupported bridge return".into()),
    };
    Ok(format!(
        r#"
#[unsafe(export_name="{name}")]
pub unsafe fn entry{id}({params})->{ret}{{
    unsafe extern "C" {{ fn {symbol}({internal})->{raw}; }}
    let mut failure=[0usize;3];
    let result=unsafe {{ {symbol}({args}) }};
    match failure[0] {{
        0=>{success},
        1=>panic!("index out of bounds: the len is {{}} but the index is {{}}",failure[1],failure[2]),
        code=>raise_failure(code),
    }}
}}
"#,
        name = g.name,
        params = params.join(","),
        symbol = g.symbol(),
        internal = internal.join(","),
        args = args.join(",")
    ))
}

pub fn messages(g: &Graph, base: usize, cases: &mut String) {
    for (block, bb) in g.blocks.iter().enumerate() {
        let msg = match &bb.exit {
            Exit::Panic(m) => m.as_str(),
            Exit::Guard(_, _, _, m) => *m,
            _ => continue,
        };
        cases.push_str(&format!("{}=>panic!(\"{{}}\",{:?}),", block + base, msg));
    }
}

pub fn compile(tcx: TyCtxt<'_>, source: &str, obj: &Path) -> Result<PathBuf, String> {
    let path = obj.with_extension("panic.o");
    let strategy = match tcx.sess.panic_strategy() {
        PanicStrategy::Abort => "-Cpanic=abort",
        PanicStrategy::Unwind => "-Cpanic=unwind",
        _ => return Err("unsupported panic strategy".into()),
    };
    let compiler = tcx.sess.opts.sysroot.default.join("bin/rustc.exe");
    let mut child = Command::new(compiler)
        .args([
            "--edition=2021",
            "--crate-type=lib",
            "--crate-name",
            "gpuir_panic_bridge",
            "--emit=obj",
            "-Dwarnings",
            strategy,
            "-Copt-level=2",
            "-o",
        ])
        .arg(&path)
        .arg("-")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let write = child
        .stdin
        .take()
        .ok_or("missing compiler stdin")?
        .write_all(format!("#![no_std]\n{source}").as_bytes());
    let status = child.wait().map_err(|e| e.to_string())?;
    write.map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("rustc returned {status}"));
    }
    Ok(path)
}
