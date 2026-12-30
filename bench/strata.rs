//! Reproduce a mixed GPUIR and stock Rust build without editing Strata.
use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Pin just the helper's tree. Its source layout and dependency-free manifest
// are part of this test, even when the surrounding checkout has moved on.
const TREE: &str = "f18b46e52f7ab9e4719a2453cee4e1f15d788f64";

fn run(command: &mut Command) -> Result<Output> {
    let out = command.output()?;
    if !out.status.success() {
        return Err(format!(
            "{command:?} failed\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    Ok(out)
}
fn prepare(root: &Path) -> Result<()> {
    let repo = env::var("STRATA_REPO")?;
    fs::create_dir(root.join("src"))?;
    for file in ["Cargo.toml", "Cargo.lock", "src/main.rs", "src/lib.rs"] {
        let blob = run(Command::new("git").args(["-C", &repo, "show", &format!("{TREE}:{file}")]))?;
        fs::write(root.join(file), blob.stdout)?;
    }
    let lib = root.join("src/lib.rs");
    let source = fs::read_to_string(&lib)?;
    let start = source
        .find("fn scalar_bytes(kind: u32) -> Option<u64> {")
        .ok_or("missing scalar_bytes")?;
    let end = start
        + source[start..]
            .find("\n}")
            .ok_or("incomplete scalar_bytes")?
        + 2;
    let original = &source[start..end];
    fs::write(
        root.join("gguf_width.rs"),
        format!("#![no_std]\n#[inline(never)]\npub {original}\n"),
    )?;
    let replacement = format!(
        r#"use gguf_width::scalar_bytes;

#[test]
fn gpuir_widths_match_original() {{
    {}
    for i in (0..=65535).chain([u32::MAX]) {{
        assert_eq!(scalar_bytes(i),reference(i));
    }}
}}"#,
        original.replacen("scalar_bytes", "reference", 1)
    );
    fs::write(lib, source.replacen(original, &replacement, 1))?;
    Ok(())
}

fn main() -> Result<()> {
    let root = fs::canonicalize(env::var("GPUIR_NVME_DIR")?)?;
    // Keep ordinary drive paths for Cargo flags and the Windows linker.
    let root = Path::new(
        root.to_str()
            .ok_or("invalid scratch path")?
            .trim_start_matches(r"\\?\"),
    )
    .join(format!(
        "strata-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    if root.to_string_lossy().chars().any(char::is_whitespace) {
        return Err("use a scratch path without spaces".into());
    }
    fs::create_dir(&root)?;
    println!("Evidence {}", root.display());
    prepare(&root)?;
    let plugin = fs::canonicalize("target/rustc_codegen_gpuir.dll")?;
    let devices = String::from_utf8(
        run(Command::new("nvidia-smi").args(["--query-gpu=uuid,name", "--format=csv,noheader"]))?
            .stdout,
    )?;
    for (arch, name) in [
        ("sm_86", "NVIDIA GeForce RTX 3080"),
        ("sm_120", "NVIDIA GeForce RTX 5060 Ti"),
    ] {
        let (uuid, _) = devices
            .lines()
            .filter_map(|l| l.split_once(", "))
            .find(|(_, n)| *n == name)
            .ok_or("missing GPU")?;
        let dir = root.join(arch);
        fs::create_dir(&dir)?;
        let lib = dir.join("libgguf_width.rlib");
        let gpu = run(Command::new("rustc")
            .current_dir(&root)
            .env("CUDA_VISIBLE_DEVICES", uuid)
            .env("GPUIR_GPU_ONLY", "1")
            .env("GPUIR_ALLOW_LLVM", "0")
            .env_remove("GPUIR_SPLIT")
            .env_remove("GPUIR_COMPOSE")
            .env_remove("GPUIR_CUDA_FUTURE")
            .arg(format!("-Zcodegen-backend={}", plugin.display()))
            .args([
                "--edition=2021",
                "--crate-type=rlib",
                "-Copt-level=2",
                "-Ccodegen-units=1",
                "-Clto=off",
                "-Coverflow-checks=no",
                "gguf_width.rs",
                "-o",
            ])
            .arg(&lib))?;
        let log = String::from_utf8(gpu.stderr)?;
        fs::write(dir.join("gpu.log"), &log)?;
        if !log
            .lines()
            .any(|l| l == format!("GPUIR CUDA device={name} {arch}"))
            || !log.lines().any(|l| l == "GPUIR CUDA leaves=1")
            || log.contains("fallback")
        {
            return Err(log.into());
        }
        let flags = format!(
            "-Ldependency={} --extern gguf_width={}",
            dir.display(),
            lib.display()
        );
        for action in ["build", "test"] {
            let result = run(Command::new("cargo")
                .current_dir(&root)
                .env_remove("CARGO_ENCODED_RUSTFLAGS")
                .env_remove("RUSTC_WRAPPER")
                .env_remove("CARGO_ENCODED_RUSTDOCFLAGS")
                .env("RUSTFLAGS", &flags)
                .env("RUSTDOCFLAGS", &flags)
                .args([
                    action,
                    "--offline",
                    "--locked",
                    "--release",
                    "--jobs",
                    "2",
                    "--target-dir",
                ])
                .arg(&dir))?;
            let report = String::from_utf8(result.stdout)?;
            fs::write(
                dir.join(format!("{action}.log")),
                format!("{}\n{report}", String::from_utf8_lossy(&result.stderr)),
            )?;
            if action == "test"
                && !(report.contains("gpuir_widths_match_original ... ok")
                    && report.contains("12 passed; 0 failed"))
            {
                return Err(report.into());
            }
        }
        let exe = dir.join("release/strata-gguf-preflight.exe");
        let probe = root.join("probe.gguf");
        let mut file = b"GGUF".to_vec();
        file.extend(3u32.to_le_bytes());
        for word in [0u64, 1, 4] {
            file.extend(word.to_le_bytes());
        }
        file.extend(b"test");
        file.extend(4u32.to_le_bytes());
        file.extend(42u32.to_le_bytes());
        fs::write(&probe, file)?;
        let response = run(Command::new(&exe)
            .args(["--strata-protocol", "1", "inspect"])
            .arg(&probe))?;
        fs::write(dir.join("response.json"), &response.stdout)?;
        if !response
            .stdout
            .starts_with(br#"{"protocol":1,"ok":true,"result":"#)
        {
            return Err("unexpected preflight response".into());
        }
        println!("{arch}: 1 GPU-generated function, 12 tests and protocol 1 passed");
    }
    if fs::read(root.join("sm_86/response.json"))? != fs::read(root.join("sm_120/response.json"))? {
        return Err("different JSON output".into());
    }
    Ok(())
}
