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
    // Only the test harness has a reference implementation. Neither input
    // to the shipped executable is rewritten.
    fs::write(
        root.join("comparison.rs"),
        format!(
            r#"{source}

#[test]
fn gpuir_widths_match_original() {{
    {}
    for i in (0..=65535).chain([u32::MAX]) {{
        assert_eq!(scalar_bytes(i),reference(i));
    }}
}}"#,
            original.replacen("scalar_bytes", "reference", 1)
        ),
    )?;
    Ok(())
}

fn main() -> Result<()> {
    let export = env::var_os("GPUIR_STRATA_OUT").map(std::path::PathBuf::from);
    if let Some(dir) = &export {
        if !dir.is_absolute() || !dir.is_dir() {
            return Err("GPUIR_STRATA_OUT must be an existing absolute directory".into());
        }
        let tree = run(Command::new("git").args([
            "-C",
            &env::var("STRATA_REPO")?,
            "rev-parse",
            "HEAD:terminal/crates/strata-gguf-preflight",
        ]))?;
        if String::from_utf8(tree.stdout)?.trim() != TREE {
            return Err("Strata HEAD differs from the tested GGUF helper tree".into());
        }
    }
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
        let release = dir.join("release");
        fs::create_dir(&release)?;
        let lib = release.join("libstrata_gguf_preflight.rlib");
        let split = |names: &str| {
            let mut cmd = Command::new("rustc");
            cmd.current_dir(&root)
                .env("CUDA_VISIBLE_DEVICES", uuid)
                .env_remove("GPUIR_GPU_ONLY")
                .env("GPUIR_ALLOW_LLVM", "0")
                .env("GPUIR_SPLIT", "native")
                .env("GPUIR_FUNCTIONS", names)
                .env_remove("GPUIR_COMPOSE")
                .env_remove("GPUIR_CUDA_FUTURE")
                .arg(format!("-Zcodegen-backend={}", plugin.display()))
                .args([
                    "--edition=2021",
                    "--crate-name",
                    "strata_gguf_preflight",
                    "-Clto=off",
                    "-Ccodegen-units=1",
                    "-Copt-level=2",
                    "-Zinline-mir=no",
                ]);
            cmd
        };
        let rejected = split("scalar_bytes,missing_function")
            .env("GPUIR_ALLOW_LLVM", "1")
            .args(["--crate-type=rlib", "src/lib.rs", "-o"])
            .arg(dir.join("unexpected.rlib"))
            .output()?;
        if rejected.status.success()
            || !String::from_utf8_lossy(&rejected.stderr)
                .contains("selected functions absent from codegen")
        {
            return Err(String::from_utf8_lossy(&rejected.stderr)
                .into_owned()
                .into());
        }
        let build = run(split("scalar_bytes")
            .args(["--crate-type=rlib", "src/lib.rs", "-o"])
            .arg(&lib))?;
        fs::write(dir.join("build.log"), &build.stderr)?;
        let log = String::from_utf8_lossy(&build.stderr);
        if !log.contains("selected functions by CUDA")
            || !log
                .lines()
                .any(|line| line == format!("GPUIR CUDA device={name} {arch}"))
            || !log
                .lines()
                .any(|line| line == "GPUIR CUDA selected=scalar_bytes")
        {
            return Err("missing CUDA code generation".into());
        }
        let exe = release.join("strata-gguf-preflight.exe");
        run(Command::new("rustc")
            .current_dir(&root)
            .args(["--edition=2021", "-Copt-level=2", "src/main.rs", "--extern"])
            .arg(format!("strata_gguf_preflight={}", lib.display()))
            .arg("-o")
            .arg(&exe))?;
        let tests = dir.join("comparison.exe");
        run(split("scalar_bytes")
            .args(["--test", "comparison.rs", "-o"])
            .arg(&tests))?;
        let report = String::from_utf8(run(&mut Command::new(tests))?.stdout)?;
        fs::write(dir.join("test.log"), &report)?;
        if !report.contains("gpuir_widths_match_original ... ok")
            || !report.contains("12 passed; 0 failed")
        {
            return Err(report.into());
        }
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
    if let Some(dir) = export {
        use std::io::Write;
        // Both executables target the same x86-64 host. Export the first
        // tested variant only after both independent builds have passed.
        let src = root.join("sm_86/release/strata-gguf-preflight.exe");
        let dst = dir.join("strata-gguf-preflight.exe");
        let bytes = fs::read(src)?;
        let mut file = fs::File::create_new(&dst)?;
        if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
            drop(file);
            fs::remove_file(&dst)?;
            return Err(e.into());
        }
        println!("GPUIR_STRATA_EXE={}", dst.display());
    }
    Ok(())
}
