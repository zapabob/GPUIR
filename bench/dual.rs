//! Require both target architectures and check the device selected by CUDA itself.
use std::{env, fs, path::Path, process::Command};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn compiler() -> Result<Command> {
    let mut c = Command::new(env::var("BENCH_RUSTC")?);
    c.args([
        "--edition=2021",
        "-Dwarnings",
        "-Ccodegen-units=1",
        "-Clto=off",
        "-Copt-level=2",
    ]);
    Ok(c)
}
fn check(dir: &Path, uuid: &str, name: &str, arch: &str) -> Result<()> {
    let plugin = fs::canonicalize("target/rustc_codegen_gpuir.dll")?;
    fs::create_dir_all(dir)?;
    for (case, test, count) in [
        ("kernels", "backend", 5),
        ("recurrences", "recurrences", 5),
        ("scalars", "scalars", 16),
        ("records", "records", 5),
        ("layout", "layout", 3),
        ("features", "features", 12),
        ("features_abort", "features", 12),
        ("checked", "checked", 3),
        ("integer_checks", "integer_checks", 8),
        ("wide", "wide", 7),
        ("unsupported", "", 0),
    ] {
        let (source, panic) = if case == "features_abort" {
            ("features", "-Cpanic=abort")
        } else {
            (case, "-Cpanic=unwind")
        };
        let lib = dir.join(format!("lib{case}.rlib"));
        let result = compiler()?
            .env("CUDA_VISIBLE_DEVICES", uuid)
            .env("GPUIR_GPU_ONLY", "1")
            .env("GPUIR_ALLOW_LLVM", "1")
            .env_remove("GPUIR_SPLIT")
            .env_remove("GPUIR_COMPOSE")
            .env_remove("GPUCC")
            .arg(format!("-Zcodegen-backend={}", plugin.display()))
            .arg("--crate-type=rlib")
            .arg(panic)
            .arg(if matches!(case, "checked" | "integer_checks") {
                "-Coverflow-checks=yes"
            } else {
                "-Coverflow-checks=no"
            })
            .arg(if count == 0 {
                "tests/native/unsupported.rs".to_owned()
            } else {
                format!("examples/{source}.rs")
            })
            .arg("-o")
            .arg(&lib)
            .output()?;
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        fs::write(dir.join(format!("{case}.log")), &log)?;
        if count == 0 {
            if result.status.success()
                || !log.contains("unsupported type u128")
                || log.contains("LLVM fallback")
                || lib.exists()
            {
                return Err(format!("expected rejection: {log}").into());
            }
            println!("{arch} rejected unsupported crate with LLVM fallback requested");
            continue;
        }
        if !result.status.success()
            || !log
                .lines()
                .any(|s| s == format!("GPUIR CUDA device={name} {arch}"))
            || !log
                .lines()
                .any(|s| s == format!("GPUIR CUDA leaves={count}"))
            || log.contains("LLVM")
            || log.contains("gpucc")
        {
            return Err(format!("unexpected code generation: {log}").into());
        }
        let exe = dir.join(format!("{case}.exe"));
        if !compiler()?
            .arg(panic)
            .arg(format!("tests/native/{test}.rs"))
            .arg("--extern")
            .arg(format!("{source}={}", lib.display()))
            .arg("-o")
            .arg(&exe)
            .status()?
            .success()
        {
            return Err("test build failed".into());
        }
        let run = Command::new(&exe).output()?;
        if !run.status.success() {
            return Err(format!(
                "{case} failed {:?} {}",
                run.status,
                String::from_utf8_lossy(&run.stderr)
            )
            .into());
        }
        if case == "features_abort" {
            let failure = Command::new(&exe).arg("bounds").output()?;
            fs::write(dir.join("abort.log"), &failure.stderr)?;
            if failure.status.success()
                || failure.status.code() == Some(42)
                || !String::from_utf8_lossy(&failure.stderr)
                    .contains("index out of bounds: the len is 0 but the index is 0")
            {
                return Err("expected bounds panic followed by abort".into());
            }
        }
        let verdict = String::from_utf8(run.stdout)?;
        let expected = match case {
            "checked" => "147 arithmetic",
            "integer_checks" => "558 signed",
            _ => "65536",
        };
        if !verdict.contains(expected) {
            return Err("missing test completion".into());
        }
        fs::write(dir.join(format!("{case}.txt")), &verdict)?;
        print!("{name} {arch} {case} ({count} functions) {verdict}");
    }
    Ok(())
}
fn main() -> Result<()> {
    let out = Command::new("nvidia-smi")
        .args(["--query-gpu=uuid,name", "--format=csv,noheader"])
        .output()?;
    if !out.status.success() {
        return Err("nvidia-smi failed".into());
    }
    let list = String::from_utf8(out.stdout)?;
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let root = Path::new("target/dual").join(time.to_string());
    println!("Evidence {}", root.display());
    let mut failed = false;
    for (model, arch) in [
        ("NVIDIA GeForce RTX 3080", "sm_86"),
        ("NVIDIA GeForce RTX 5060 Ti", "sm_120"),
    ] {
        if let Some((uuid, name)) = list
            .lines()
            .filter_map(|l| l.split_once(", "))
            .find(|(_, n)| *n == model)
        {
            if let Err(err) = check(&root.join(arch), uuid, name, arch) {
                eprintln!("{model}: {err}");
                failed = true;
            }
        } else {
            eprintln!("Missing {model}");
            failed = true;
        }
    }
    if failed {
        return Err("dual-device verification incomplete".into());
    }
    println!("Both devices passed");
    Ok(())
}
