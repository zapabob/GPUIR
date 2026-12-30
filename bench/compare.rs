//! Single-process harness. Each sample starts a new rustc and ends after rlib creation.
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
    process::Command,
    time::Instant,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const ROUNDS: usize = 6;

fn rustc() -> Result<Command> {
    let mut c = Command::new(env::var_os("BENCH_RUSTC").ok_or("missing BENCH_RUSTC")?);
    c.args([
        "--edition=2021",
        "-Dwarnings",
        "-Ccodegen-units=1",
        "-Copt-level=2",
        "-Coverflow-checks=no",
        "-Clto=off",
        "-Cembed-bitcode=no",
    ]);
    c.env_remove("GPUIR_SPLIT").env_remove("GPUIR_ALLOW_LLVM");
    Ok(c)
}

fn input(n: usize) -> Result<(String, String)> {
    if n == 5 {
        return Ok((
            "examples/kernels.rs".into(),
            "tests/native/backend.rs".into(),
        ));
    }
    let mut source = String::from("#![no_std]\n");
    let mut check = String::from("fn main(){let functions:&[extern \"C\" fn(u32,u32)->u32]=&[");
    for i in 0..n {
        let k = i * 2 + 3;
        source.push_str(&format!("#[unsafe(no_mangle)] #[inline(never)] pub extern \"C\" fn f{i}(a:u32,b:u32)->u32{{((a*{k}+b)^({i}+b))*17+a}}\n"));
        check.push_str(&format!("kernels::f{i},"));
    }
    check.push_str("]; for (i,f) in functions.iter().enumerate(){let j=i as u32;for a in [0u32,1,12345,u32::MAX]{let b=a.rotate_left(7);assert_eq!(f(a,b),((a*(2*j+3)+b)^(j+b))*17+a);}}}");
    let src = format!("target/bench05/set{n}.rs");
    let test = format!("target/bench05/check{n}.rs");
    fs::write(&src, source)?;
    fs::write(&test, check)?;
    Ok((src, test))
}

fn main() -> Result<()> {
    let dir = PathBuf::from("target/bench05");
    let plugin = fs::canonicalize("target/rustc_codegen_gpuir.dll")?;
    let devices = Command::new("nvidia-smi")
        .args(["--query-gpu=uuid,name", "--format=csv,noheader"])
        .output()?;
    if !devices.status.success() {
        return Err("nvidia-smi failed".into());
    }
    let hardware = String::from_utf8(devices.stdout)?;
    let mut engines = vec![("", "LLVM")];
    for line in hardware.lines() {
        engines.push(line.split_once(", ").ok_or("invalid GPU listing")?);
    }
    if engines.len() != 3 {
        return Err("comparison requires two CUDA devices".into());
    }
    let mut file = fs::File::create(dir.join("samples.csv"))?;
    writeln!(file, "functions,round,engine,wall_ms,gpu_ms,bytes")?;
    for n in [5, 256, 2048, 4096] {
        let (src, test) = input(n)?;
        for round in 0..=ROUNDS {
            for k in 0..3 {
                let idx = (round + k) % 3;
                let (uuid, name) = engines[idx];
                let output = dir.join(format!("libset{n}_{idx}.rlib"));
                let mut cmd = rustc()?;
                cmd.args(["--crate-type=rlib", "--crate-name=kernels"])
                    .arg(&src)
                    .arg("-o")
                    .arg(&output);
                if idx != 0 {
                    cmd.env("CUDA_VISIBLE_DEVICES", uuid)
                        .arg(format!("-Zcodegen-backend={}", plugin.display()));
                }
                if output.exists() {
                    fs::remove_file(&output)?;
                }
                let start = Instant::now();
                let result = cmd.output()?;
                let ms = start.elapsed().as_secs_f64() * 1000.;
                let log = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&result.stdout),
                    String::from_utf8_lossy(&result.stderr)
                );
                if !result.status.success() {
                    return Err(format!("{name}: {log}").into());
                }
                let gpu = if idx == 0 {
                    String::new()
                } else {
                    if !log.contains(&format!("Funcs={n} ")) || log.contains("LLVM") {
                        return Err(format!("unexpected compiler path: {log}").into());
                    }
                    let value = log
                        .split_once("GPU_Total=")
                        .and_then(|(_, s)| s.split_once("ms"))
                        .ok_or("no GPU time")?
                        .0;
                    value.parse::<f64>()?.to_string()
                };
                let size = fs::metadata(output)?.len();
                writeln!(file, "{n},{round},{name},{ms:.3},{gpu},{size}")?;
                file.flush()?;
            }
            println!("{n} functions round {round} done");
        }
        // Verify the last artifact for each backend, outside the timed loop.
        for idx in 0..3 {
            let exe = dir.join(format!("check{n}_{idx}.exe"));
            let mut cmd = rustc()?;
            cmd.arg(&test)
                .arg("--extern")
                .arg(format!("kernels=target/bench05/libset{n}_{idx}.rlib"))
                .arg("-o")
                .arg(&exe);
            if !cmd.status()?.success() || !Command::new(exe).status()?.success() {
                return Err(io::Error::other("output check failed").into());
            }
        }
        println!("verified all three backends for {n} functions");
    }
    let mut runtime = fs::File::create(dir.join("runtime.csv"))?;
    writeln!(runtime, "round,engine,checksum,ms")?;
    for idx in 0..3 {
        let ok = rustc()?
            .arg("bench/runtime.rs")
            .arg("--extern")
            .arg(format!("kernels=target/bench05/libset5_{idx}.rlib"))
            .arg("-o")
            .arg(dir.join(format!("runtime{idx}.exe")))
            .status()?;
        if !ok.success() {
            return Err("runtime benchmark build failed".into());
        }
    }
    let mut reference = None;
    for round in 1..=ROUNDS {
        for k in 0..3 {
            let idx = (round + k) % 3;
            let output = Command::new(dir.join(format!("runtime{idx}.exe"))).output()?;
            if !output.status.success() {
                return Err("runtime benchmark failed".into());
            }
            let line = String::from_utf8(output.stdout)?;
            let (checksum, ms) = line.trim().split_once(',').ok_or("runtime parse error")?;
            if reference.get_or_insert(checksum.to_owned()) != checksum {
                return Err("checksum mismatch".into());
            }
            writeln!(runtime, "{round},{},{checksum},{ms}", engines[idx].1)?;
        }
    }
    println!("runtime checksums matched");
    Ok(())
}
