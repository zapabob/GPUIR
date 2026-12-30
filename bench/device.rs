//! Compare CUDA-resident coroutines with a trace from the pinned stock rustc.
use std::{
    env, fs,
    io::Read,
    path::Path,
    process::{Command, Output},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn run(cmd: &mut Command) -> Result<Output> {
    let o = cmd.output()?;
    if !o.status.success() {
        return Err(format!(
            "{:?}\n{}{}",
            cmd.get_program(),
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
        .into());
    }
    Ok(o)
}
fn rustc() -> Result<Command> {
    let mut c = Command::new(env::var("BENCH_RUSTC")?);
    c.args([
        "--edition=2021",
        "-Dwarnings",
        "-Cpanic=abort",
        "-Coverflow-checks=no",
        "-Ccodegen-units=1",
        "-Copt-level=2",
        "-Clto=off",
    ])
    .env_remove("GPUIR_CUDA_FUTURE");
    Ok(c)
}
fn main() -> Result<()> {
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let root = match env::var_os("GPUIR_NVME_DIR") {
        Some(dir) => std::path::PathBuf::from(dir).join("device"),
        None => env::current_dir()?.join("target/device"),
    }
    .join(id.to_string());
    if !root.is_absolute() {
        return Err("absolute output path required".into());
    }
    fs::create_dir_all(&root)?;
    println!("Evidence {}", root.display());
    let src = "examples/device_future.rs";
    let reference = root.join("reference.bin");
    run(rustc()?
        .args(["--crate-type=rlib", src, "--out-dir"])
        .arg(&root))?;
    let driver = root.join("reference.exe");
    run(rustc()?
        .arg("tests/native/device_future.rs")
        .arg("--extern")
        .arg(format!(
            "device_future={}",
            root.join("libdevice_future.rlib").display()
        ))
        .arg("-o")
        .arg(&driver))?;
    run(Command::new(driver).stdout(fs::File::create_new(&reference)?))?;
    if fs::metadata(&reference)?.len() != 65539 * (4 + 4 * 5 * 5 + 2 + 2 * 6 * 6) * 4 {
        return Err("invalid reference trace".into());
    }

    let devices = String::from_utf8(
        run(Command::new("nvidia-smi").args(["--query-gpu=uuid,name", "--format=csv,noheader"]))?
            .stdout,
    )?;
    let backend = fs::canonicalize("target/rustc_codegen_gpuir.dll")?;
    let harness = env::current_dir()?.join("bench/device.cu");
    let mut previous = None;
    for (model, arch) in [
        ("NVIDIA GeForce RTX 3080", "86"),
        ("NVIDIA GeForce RTX 5060 Ti", "120"),
    ] {
        let (uuid, _) = devices
            .lines()
            .filter_map(|l| l.split_once(", "))
            .find(|(_, m)| *m == model)
            .ok_or("missing GPU")?;
        let dir = root.join(arch);
        fs::create_dir(&dir)?;
        let generate = |source: &str, header: &Path| -> Result<Command> {
            let mut c = rustc()?;
            c.env("CUDA_VISIBLE_DEVICES", uuid)
                .env("GPUIR_GPU_ONLY", "1")
                .env("GPUIR_ALLOW_LLVM", "1")
                .env_remove("GPUCC")
                .env("GPUIR_CUDA_FUTURE", header)
                .arg(format!("-Zcodegen-backend={}", backend.display()))
                .args(["--crate-type=rlib", source, "--out-dir"])
                .arg(&dir);
            Ok(c)
        };
        let unsupported = dir.join("owned.cuh");
        let owned = generate("tests/native/owned_wake.rs", &unsupported)?.output()?;
        if owned.status.success()
            || unsupported.exists()
            || dir.join("libowned_wake.rlib").exists()
            || !String::from_utf8_lossy(&owned.stderr).contains("unsupported async MIR")
        {
            return Err(format!(
                "unexpected owned wake result: {}",
                String::from_utf8_lossy(&owned.stderr)
            )
            .into());
        }
        fs::write(dir.join("owned.log"), owned.stderr)?;
        let rejected = dir.join("rejected.cuh");
        let bad = generate("examples/futures.rs", &rejected)?.output()?;
        if bad.status.success()
            || rejected.exists()
            || dir.join("libfutures.rlib").exists()
            || !String::from_utf8_lossy(&bad.stderr)
                .contains("CUDA futures require owned u32 inputs and no drop glue")
        {
            return Err(format!(
                "expected rejected external state: {}",
                String::from_utf8_lossy(&bad.stderr)
            )
            .into());
        }
        fs::write(dir.join("rejected.log"), bad.stderr)?;
        let header = dir.join("task.cuh");
        let generated = run(&mut generate(src, &header)?)?;
        let log = String::from_utf8(generated.stderr)?;
        if !log.contains(&format!("GPUIR CUDA device={model} sm_{arch}"))
            || log.contains("fallback")
        {
            return Err(log.into());
        }
        fs::write(dir.join("build.log"), log)?;
        let host = dir.join("host.exe");
        run(rustc()?
            .arg("tests/native/device_future.rs")
            .arg("--extern")
            .arg(format!(
                "device_future={}",
                dir.join("libdevice_future.rlib").display()
            ))
            .arg("-o")
            .arg(&host))?;
        let actual_path = dir.join("host.bin");
        run(Command::new(host).stdout(fs::File::create_new(&actual_path)?))?;
        let mut left = fs::File::open(&reference)?;
        let mut right = fs::File::open(actual_path)?;
        if left.metadata()?.len() != right.metadata()?.len() {
            return Err("trace length mismatch".into());
        }
        let (mut a, mut b) = ([0u8; 16384], [0u8; 16384]);
        loop {
            let len = left.read(&mut a)?;
            if len == 0 {
                break;
            }
            right.read_exact(&mut b[..len])?;
            if a[..len] != b[..len] {
                return Err("generated Win64 future differs from stock rustc".into());
            }
        }
        let code = fs::read(header)?;
        if previous.as_ref().is_some_and(|p| p != &code) {
            return Err("CUDA sources differ".into());
        }
        previous = Some(code);
        let exe = dir.join("step.exe");
        let build = run(Command::new("nvcc")
            .current_dir(&dir)
            .args([
                "-std=c++17",
                "-O2",
                "-I.",
                "-Xcompiler",
                "/utf-8",
                "-Xcompiler",
                "/Zc:preprocessor",
            ])
            .arg(format!("-arch=sm_{arch}"))
            .arg(&harness)
            .arg("-o")
            .arg(&exe))?;
        fs::write(dir.join("nvcc.log"), [build.stdout, build.stderr].concat())?;
        let actual = String::from_utf8(
            run(Command::new(exe)
                .env("CUDA_VISIBLE_DEVICES", uuid)
                .arg(&reference))?
            .stdout,
        )?;
        if !actual.starts_with(&format!("{model} sm_{arch} matched 65539"))
            || !actual.contains("linked queues passed")
            || !actual.contains("device scheduler passed")
        {
            return Err(actual.into());
        }
        fs::write(dir.join("result.log"), &actual)?;
        print!("{actual}");
    }
    Ok(())
}
