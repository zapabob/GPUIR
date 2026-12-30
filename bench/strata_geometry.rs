//! Independent development build. Never writes to the stable compiler or Strata.
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const FUNCTIONS: [&str; 2] = ["scalar_bytes", "ggml_type_geometry"];
const TREE: &str = "f18b46e52f7ab9e4719a2453cee4e1f15d788f64";

fn run(cmd: &mut Command) -> Result<Output> {
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(format!(
            "{cmd:?}\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    Ok(out)
}

fn main() -> Result<()> {
    let repo = env::var("STRATA_REPO")?;
    let plugin = PathBuf::from(env::var("GPUIR_DEV_BACKEND")?);
    let native = PathBuf::from(env::var("GPUIR_DEV_NATIVE")?);
    let scratch = PathBuf::from(env::var("GPUIR_NVME_DIR")?);
    if ![&plugin, &native, &scratch].iter().all(|p| p.is_absolute())
        || !native.is_file()
        || !plugin.is_file()
    {
        return Err("expected absolute paths to the development tools and NVMe directory".into());
    }
    let root = scratch.join(format!(
        "geometry-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&root)?;
    println!("Evidence {}", root.display());
    fs::create_dir(root.join("src"))?;
    for file in ["src/lib.rs", "src/main.rs"] {
        let data = run(Command::new("git").args(["-C", &repo, "show", &format!("{TREE}:{file}")]))?;
        fs::write(root.join(file), data.stdout)?;
    }
    let mut comparison = fs::read_to_string(root.join("src/lib.rs"))?;
    for name in FUNCTIONS {
        let start = comparison
            .find(&format!("fn {name}("))
            .ok_or("missing function")?;
        let end = start + comparison[start..].find("\n}").ok_or("missing body")? + 2;
        let reference = comparison[start..end].replacen(name, "reference", 1);
        comparison.push_str(&format!("\n#[test]\nfn check_{name}() {{\n{reference}\nfor id in (0..=65535).chain([u32::MAX]) {{assert_eq!({name}(id),reference(id));}}\n}}\n"));
    }
    fs::write(root.join("comparison.rs"), comparison)?;
    // One scalar metadata item, no tensors.
    let mut probe = b"GGUF".to_vec();
    probe.extend(3u32.to_le_bytes());
    for n in [0u64, 1, 4] {
        probe.extend(n.to_le_bytes());
    }
    probe.extend(b"test");
    probe.extend(4u32.to_le_bytes());
    probe.extend(42u32.to_le_bytes());
    fs::write(root.join("probe.gguf"), probe)?;
    let devices = String::from_utf8(
        run(Command::new("nvidia-smi").args(["--query-gpu=uuid,name", "--format=csv,noheader"]))?
            .stdout,
    )?;
    let mut previous = None;
    for (arch, model) in [
        ("sm_86", "NVIDIA GeForce RTX 3080"),
        ("sm_120", "NVIDIA GeForce RTX 5060 Ti"),
    ] {
        let (uuid, _) = devices
            .lines()
            .filter_map(|l| l.split_once(", "))
            .find(|(_, m)| *m == model)
            .ok_or("missing GPU")?;
        let dir = root.join(arch);
        fs::create_dir(&dir)?;
        let lib = dir.join("libstrata_gguf_preflight.rlib");
        let tests = dir.join("comparison.exe");
        let exe = dir.join("strata-gguf-preflight.exe");
        for (kind, file, dst) in [
            ("--crate-type=rlib", "src/lib.rs", &lib),
            ("--test", "comparison.rs", &tests),
        ] {
            let out = run(Command::new("rustc")
                .current_dir(&root)
                .env("CUDA_VISIBLE_DEVICES", uuid)
                .env("GPUIR_NATIVE", &native)
                .env_remove("GPUIR_GPU_ONLY")
                .env_remove("GPUIR_COMPOSE")
                .env_remove("GPUIR_CUDA_FUTURE")
                .env("GPUIR_SPLIT", "native")
                .env("GPUIR_FUNCTIONS", FUNCTIONS.join(","))
                .env("GPUIR_ALLOW_LLVM", "0")
                .arg(format!("-Zcodegen-backend={}", plugin.display()))
                .args([
                    "--edition=2021",
                    "--crate-name",
                    "strata_gguf_preflight",
                    "-Clto=off",
                    "-Ccodegen-units=1",
                    "-Copt-level=2",
                    "-Zinline-mir=no",
                    kind,
                    file,
                    "-o",
                ])
                .arg(dst))?;
            let log = String::from_utf8(out.stderr)?;
            fs::write(
                dir.join(if dst == &lib {
                    "build.log"
                } else {
                    "comparison.log"
                }),
                &log,
            )?;
            for record in FUNCTIONS
                .map(|name| format!("GPUIR CUDA selected={name}"))
                .into_iter()
                .chain([
                    format!("GPUIR CUDA device={model} {arch}"),
                    "GPUIR CUDA layout=2".into(),
                ])
            {
                if !log.lines().any(|l| l == record) {
                    return Err(format!("missing {record}").into());
                }
            }
        }
        let report = String::from_utf8(run(&mut Command::new(tests))?.stdout)?;
        fs::write(dir.join("test.log"), &report)?;
        if !report.contains("13 passed; 0 failed")
            || !FUNCTIONS
                .iter()
                .all(|name| report.contains(&format!("check_{name} ... ok")))
        {
            return Err(report.into());
        }
        run(Command::new("rustc")
            .current_dir(&root)
            .args(["--edition=2021", "-Copt-level=2", "src/main.rs", "--extern"])
            .arg(format!("strata_gguf_preflight={}", lib.display()))
            .arg("-o")
            .arg(&exe))?;
        let response = run(Command::new(exe).current_dir(&root).args([
            "--strata-protocol",
            "1",
            "inspect",
            "probe.gguf",
        ]))?
        .stdout;
        fs::write(dir.join("response.json"), &response)?;
        if !response.starts_with(br#"{"protocol":1,"ok":true,"result":"#)
            || previous.as_ref().is_some_and(|p| p != &response)
        {
            return Err("unexpected probe result".into());
        }
        previous = Some(response);
        println!("{arch}: 2 GPU-generated functions, 13 tests and protocol 1 passed");
    }
    Ok(())
}
