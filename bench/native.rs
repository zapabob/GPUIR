//! Run against the unchanged 0.5 workload. Keep compilation outside every sample.
use std::{env, fs, io::Write, process::Command};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn rustc() -> Result<Command> {
    let mut c = Command::new(env::var("BENCH_RUSTC")?);
    c.args([
        "--edition=2021",
        "-Dwarnings",
        "-Copt-level=2",
        "-Coverflow-checks=no",
        "-Ccodegen-units=1",
        "-Clto=off",
        "-Cembed-bitcode=no",
    ]);
    c.env_remove("GPUIR_SPLIT").env_remove("GPUIR_ALLOW_LLVM");
    Ok(c)
}
fn main() -> Result<()> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let dir = std::path::Path::new("target/bench06").join(format!("run-{stamp}"));
    fs::create_dir_all(&dir)?;
    println!("Artifacts in {}", dir.display());
    let plugin = fs::canonicalize("target/rustc_codegen_gpuir.dll")?;
    let hardware = Command::new("nvidia-smi")
        .args(["--query-gpu=uuid,name", "--format=csv,noheader"])
        .output()?;
    let list = String::from_utf8(hardware.stdout)?;
    let devices: Vec<_> = list.lines().filter_map(|l| l.split_once(", ")).collect();
    if !hardware.status.success() || devices.is_empty() {
        return Err("comparison requires a CUDA device".into());
    }
    let engines: &[&str] = if devices.len() == 1 {
        &["LLVM", "CUDA0", "separate"]
    } else {
        &["LLVM", "CUDA0", "CUDA1", "separate"]
    };
    for &engine in engines {
        for case in ["kernels", "recurrences"] {
            if case == "recurrences" && matches!(engine, "LLVM" | "separate") {
                continue;
            }
            let lib = dir.join(format!("lib{case}-{engine}.rlib"));
            let mut cmd = rustc()?;
            if engine != "LLVM" {
                let (uuid, name) = devices[usize::from(engine == "CUDA1")];
                println!("{engine} {name} {case}");
                cmd.env("CUDA_VISIBLE_DEVICES", uuid)
                    .env(
                        "GPUIR_COMPOSE",
                        if engine == "separate" { "0" } else { "1" },
                    )
                    .arg(format!("-Zcodegen-backend={}", plugin.display()));
            }
            let output = cmd
                .arg("--crate-type=rlib")
                .arg(format!("--crate-name={case}"))
                .arg(format!("examples/{case}.rs"))
                .arg("-o")
                .arg(&lib)
                .output()?;
            let log = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            fs::write(dir.join(format!("{case}-{engine}.log")), &log)?;
            let expected = if case == "kernels" && engine != "separate" {
                5
            } else {
                4
            };
            if !output.status.success()
                || (engine != "LLVM"
                    && (!log
                        .lines()
                        .any(|s| s == format!("GPUIR CUDA leaves={expected}"))
                        || log.contains("LLVM")
                        || (expected == 5 && log.contains("Funcs="))))
            {
                return Err(format!("incorrect compiler path: {log}").into());
            }
            let test = if case == "kernels" { "backend" } else { case };
            let link = format!("{case}={}", lib.display());
            let check = dir.join("check.exe");
            if !rustc()?
                .arg(format!("tests/native/{test}.rs"))
                .arg("--extern")
                .arg(&link)
                .arg("-o")
                .arg(&check)
                .status()?
                .success()
                || !Command::new(check).status()?.success()
            {
                return Err("output mismatch".into());
            }
            if case == "kernels"
                && !rustc()?
                    .arg("bench/runtime.rs")
                    .arg("--extern")
                    .arg(link)
                    .arg("-o")
                    .arg(dir.join(format!("{engine}.exe")))
                    .status()?
                    .success()
            {
                return Err("runtime build failed".into());
            }
        }
    }
    let temp = dir.join("runtime.partial");
    let mut file = fs::File::create_new(&temp)?;
    writeln!(file, "round,engine,checksum,ms")?;
    let mut reference = None;
    for round in 0..24 {
        for k in 0..engines.len() {
            let engine = engines[(round + k) % engines.len()];
            let result = Command::new(dir.join(format!("{engine}.exe"))).output()?;
            let line = String::from_utf8(result.stdout)?;
            let (checksum, ms) = line.trim().split_once(',').ok_or("runtime parse")?;
            if !result.status.success()
                || reference.get_or_insert(checksum.to_string()) != checksum
                || !ms.parse::<f64>()?.is_normal()
            {
                return Err("runtime mismatch".into());
            }
            writeln!(file, "{},{engine},{checksum},{ms}", round + 1)?;
        }
    }
    file.sync_all()?;
    drop(file);
    fs::rename(temp, dir.join("runtime.csv"))?;
    println!("{} runtime samples matched", 24 * engines.len());
    Ok(())
}
