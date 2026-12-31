//! Require both target architectures and check the device selected by CUDA itself.
mod layout;
mod scalar_limits;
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
    layout::check(uuid, name, arch)?;
    scalar_limits::check(uuid);
    for (case, test, count) in [
        ("kernels", "backend", 5),
        ("recurrences", "recurrences", 5),
        ("scalars", "scalars", 40),
        ("bits", "bits", 52),
        ("conversions", "conversions", 16),
        ("records", "records", 5),
        ("layout", "layout", 3),
        ("features", "features", 12),
        ("features_abort", "features", 12),
        ("checked", "checked", 3),
        ("integer_checks", "integer_checks", 8),
        ("narrow", "narrow", 70),
        ("saturating", "saturating", 40),
        ("wide", "wide", 48),
        ("wide_checked", "wide_checked", 17),
        ("wide_bits", "wide_bits", 16),
        ("wide_flow", "wide_flow", 2),
        ("literals", "literals", 15),
        ("owned", "owned", 24),
        ("capacity", "capacity", 5),
        ("growth", "growth", 24),
        ("push_owned", "push_owned", 11),
        ("push_many", "push_many", 8),
        ("push_chain", "push_chain", 9),
        ("push_branch", "push_branch", 10),
        ("zero_size", "zero_size", 7),
        ("release_buffers", "release_buffers", 10),
        ("drop_items", "drop_items", 10),
        ("drop_flow", "drop_flow", 7),
        ("drop_refs", "drop_refs", 7),
        ("drop_calls", "drop_calls", 9),
        ("unsupported_owned", "", 0),
        ("unsupported_push", "", 0),
        ("unsupported_push_flags", "", 0),
        ("callbacks", "callbacks", 7),
        ("guards", "guards", 6),
        ("futures", "futures", 8),
        ("aggregates", "aggregates", 20),
        ("faults", "faults", 11),
        ("arms", "arms", 2),
        ("spills", "spills", 6),
        ("unsupported_aggregate", "", 0),
        ("unsupported_result", "", 0),
        ("guards_abort", "guards", 6),
        ("unsupported_future", "", 0),
        ("unsupported_drop", "", 0),
        ("unsupported_item_drop", "", 0),
        ("unsupported_drop_call", "", 0),
        ("unsupported", "", 0),
    ] {
        let (source, panic) = if let Some(base) = case.strip_suffix("_abort") {
            (base, "-Cpanic=abort")
        } else {
            (case, "-Cpanic=unwind")
        };
        let lib = dir.join(format!("lib{case}.rlib"));
        let mut build = compiler()?;
        build
            .env("CUDA_VISIBLE_DEVICES", uuid)
            .env("GPUIR_GPU_ONLY", "1")
            .env("GPUIR_ALLOW_LLVM", "1")
            .env_remove("GPUIR_SPLIT")
            .env_remove("GPUIR_COMPOSE")
            .env_remove("GPUCC")
            .arg(format!("-Zcodegen-backend={}", plugin.display()))
            .arg("--crate-type=rlib")
            .arg(panic)
            .arg(
                if matches!(
                    case,
                    "checked" | "integer_checks" | "narrow" | "wide_checked"
                ) {
                    "-Coverflow-checks=yes"
                } else {
                    "-Coverflow-checks=no"
                },
            )
            .arg(if count == 0 {
                format!("tests/native/{case}.rs")
            } else {
                format!("examples/{source}.rs")
            })
            .arg("-o")
            .arg(&lib);
        let isolated = match case {
            "unsupported_owned" => Some("choose"),
            "unsupported_push" => Some("push_shared"),
            "unsupported_push_flags" => Some("push_twice"),
            _ => None,
        };
        if let Some(function) = isolated {
            // Reject the selected body independently of compiler-generated drop glue.
            build
                .env_remove("GPUIR_GPU_ONLY")
                .env("GPUIR_SPLIT", "native")
                .env("GPUIR_FUNCTIONS", function);
        }
        let result = build.output()?;
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        fs::write(dir.join(format!("{case}.log")), &log)?;
        if count == 0 {
            if result.status.success()
                || isolated.is_some_and(|f| !log.contains(&format!("GPUIR CUDA selected={f}")))
                || !log.contains(
                    if matches!(
                        case,
                        "unsupported_aggregate"
                            | "unsupported_result"
                            | "unsupported_owned"
                            | "unsupported_push"
                            | "unsupported_push_flags"
                    ) {
                        "unsupported aggregate ABI or MIR"
                    } else if case == "unsupported_future" {
                        "unsupported poll layout"
                    } else if matches!(
                        case,
                        "unsupported_drop" | "unsupported_item_drop" | "unsupported_drop_call"
                    ) {
                        "unsupported destructor body"
                    } else {
                        "unsupported type u128"
                    },
                )
                || log.contains("LLVM fallback")
                || lib.exists()
            {
                return Err(format!("expected rejection: {log}").into());
            }
            println!("{arch} rejected {case} crate with LLVM fallback requested");
            continue;
        }
        let frames = match case {
            "guards" | "guards_abort" => 4,
            "capacity" => 5,
            "growth" => 24,
            "push_owned" => 11,
            "push_many" => 8,
            "push_chain" => 9,
            "push_branch" => 10,
            "zero_size" => 5,
            "release_buffers" => 9,
            "drop_items" => 8,
            "drop_flow" => 5,
            "drop_refs" => 5,
            "drop_calls" => 8,
            "callbacks" => count,
            "futures" => 5,
            "features" | "features_abort" => 3,
            "spills" => 5,
            "scalars" => 1,
            "conversions" => 9,
            "wide" => 30,
            "wide_checked" => 17,
            "wide_bits" => 16,
            "wide_flow" => 1,
            _ => 0,
        };
        if !result.status.success()
            || !log
                .lines()
                .any(|s| s == format!("GPUIR CUDA device={name} {arch}"))
            || !log
                .lines()
                .any(|s| s == format!("GPUIR CUDA leaves={}", count - frames))
            || (frames > 0
                && !log
                    .lines()
                    .any(|s| s == format!("GPUIR CUDA frames={frames}")))
            || !log
                .lines()
                .any(|s| s == format!("GPUIR CUDA layout={count}"))
            || !log.lines().any(|s| {
                s.starts_with("GPUIR CUDA coff=")
                    && s.contains(&format!(" frames={frames} scopes="))
                    && (case != "push_owned" || s.split_whitespace().any(|v| v == "scopes=4"))
                    && (case != "push_many" || s.split_whitespace().any(|v| v == "scopes=4"))
                    && (case != "push_chain" || s.split_whitespace().any(|v| v == "scopes=8"))
                    && (case != "push_branch" || s.split_whitespace().any(|v| v == "scopes=8"))
                    && (!matches!(case, "drop_items" | "drop_flow" | "drop_calls")
                        || s.split_whitespace().any(|v| v == "scopes=2"))
                    && (case != "drop_refs" || s.split_whitespace().any(|v| v == "scopes=1"))
            })
            || (case == "wide_flow"
                && !log.lines().any(|s| {
                    s.strip_prefix("GPUIR CUDA wide_max_ops=")
                        .and_then(|n| n.parse::<usize>().ok())
                        .is_some_and(|n| (49..=512).contains(&n))
                }))
            || (case == "wide_flow"
                && !log.lines().any(|s| {
                    s.strip_prefix("GPUIR CUDA extended_bytes=")
                        .and_then(|n| n.parse::<usize>().ok())
                        .is_some_and(|n| (4097..=32768).contains(&n))
                }))
            || (case == "spills" && !log.lines().any(|s| s == "GPUIR CUDA spills=5"))
            || log.contains("LLVM")
            || log.contains("gpucc")
        {
            return Err(format!("unexpected code generation: {log}").into());
        }
        let exe = dir.join(format!("{case}.exe"));
        let caller = compiler()?
            .arg(panic)
            .arg(format!("tests/native/{test}.rs"))
            .arg("--extern")
            .arg(format!("{source}={}", lib.display()))
            .arg("-o")
            .arg(&exe)
            .output()?;
        if !caller.status.success() {
            let diagnostics = format!(
                "{case} caller build failed ({:?})\n{}{}",
                caller.status,
                String::from_utf8_lossy(&caller.stdout),
                String::from_utf8_lossy(&caller.stderr)
            );
            fs::write(dir.join(format!("{case}.build.log")), &diagnostics)?;
            return Err(diagnostics.into());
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
            "aggregates"=>"65536 by-value aggregate cases passed",
            "faults"=>"65536 compound error cases passed",
            "literals"=>"65537 static string and optional tuple cases passed",
            "owned"=>"65536 owned buffer transfers and caller drops passed",
            "push_owned"=>"65536 owned pairs and normal and unwind drops passed",
            "push_many"=>"65536 mixed transfers and five ordered deallocations on return and unwind passed",
            "push_chain"=>"65536 double and triple moves and three distinct unwind sites passed",
            "push_branch"=>"65536 conditional transfers and 12 joined cleanup paths passed",
            "capacity"=>"65536 capacity cases, global allocator and four overflow panics passed",
            "growth"=>"65536 integer pushes, 65536 flow cases, 65536 aggregate pushes, aligned blocks, float bits and failed reallocation passed",
            "zero_size"=>"65536 zero-sized cases, no allocations and three overflow panics passed",
            "release_buffers"=>"65536 buffer release cases passed",
            "drop_items"=>"65536 counter drops, 65536 nested drops and three guarded paths passed",
            "drop_flow"=>"65536 looping drops, two vector paths and eight guard paths passed",
            "drop_refs"=>"65536 two-reference drops, 65536 mixed-width drops and two cleanup paths passed",
            "drop_calls"=>"65536 nested destructor calls, two vector paths and eight stack paths passed",
            "wide_flow"=>"65536 wide switch and loop cases passed",
            "wide_checked"=>"65860 wide pairs per type and 1949 checked cases passed",
            "wide_bits"=>"68352 wide bit cases per type passed",
            "spills"=>"65536 spill cases and four unwinds passed",
            "arms"=>"65536 enum moves and 41-way matches passed",
            "futures"=>"65536 async inputs, two suspensions, wake counts, cancellation and panic cleanup passed",
            "callbacks" => "65536 callback, virtual and recursive cases, four caught panics and four guard drops passed",
            "guards"=>"65536 guard cases and six unwind paths passed",
            "guards_abort"=>"65536 guard cases under abort passed",
            "checked" => "147 arithmetic",
            "integer_checks" => "558 signed",
            "narrow" => "65536 inputs per narrow type and 2730 checked cases passed",
            "saturating" => "65636 saturating pairs per type across ten integer types passed",
            "conversions" => "65536 conversion cases and one caught conversion panic passed",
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
// Compare only the generated object. Archive indices and Rust metadata are host output.
fn object(mut archive: &[u8]) -> Result<&[u8]> {
    archive = archive
        .strip_prefix(b"!<arch>\n")
        .ok_or("bad rlib signature")?;
    let mut found = None;
    while !archive.is_empty() {
        let (header, tail) = archive.split_at_checked(60).ok_or("short archive header")?;
        if &header[58..] != b"`\n" {
            return Err("invalid archive member".into());
        }
        let size = std::str::from_utf8(&header[48..58])?
            .trim()
            .parse::<usize>()?;
        let (member, rest) = tail.split_at_checked(size).ok_or("short archive member")?;
        archive = rest.get(size % 2..).ok_or("missing archive padding")?;
        if member.starts_with(&[0x64, 0x86])
            && member.get(20..28) == Some(b".text\0\0\0")
            && found.replace(member).is_some()
        {
            return Err("multiple native objects".into());
        }
    }
    found.ok_or_else(|| "missing native object".into())
}
fn compare(root: &Path) -> Result<()> {
    let mut count = 0;
    for entry in fs::read_dir(root.join("sm_86"))? {
        let file = entry?;
        if file.path().extension().is_none_or(|ext| ext != "rlib") {
            continue;
        }
        let a = fs::read(file.path())?;
        let b = fs::read(root.join("sm_120").join(file.file_name()))?;
        if object(&a)? != object(&b)? {
            return Err(format!("different COFF objects in {:?}", file.file_name()).into());
        }
        count += 1;
    }
    if count == 0 {
        return Err("no objects to compare".into());
    }
    println!("{count} identical COFF objects");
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
    let root = env::var_os("GPUIR_NVME_DIR")
        .map_or_else(|| Path::new("target").to_owned(), Into::into)
        .join("dual")
        .join(time.to_string());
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
    compare(&root)?;
    println!("Both devices passed");
    Ok(())
}
