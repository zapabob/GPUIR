//! Direct generator tests for limits that optimised Rust may fold away.
use std::io::Write;
use std::process::{Command, Stdio};

fn generate(uuid: &str, ops: &[[u32; 4]], expected: i32) {
    let mut words = vec![0xc000_0001, 8, ops.len() as u32, 2, 0, 0];
    for op in ops {
        words.extend(op);
        words.extend([0u32; 8]);
    }
    let mut child = Command::new(std::env::var_os("GPUIR_NATIVE").unwrap())
        .env("CUDA_VISIBLE_DEVICES", uuid)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let data: Vec<_> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    child.stdin.take().unwrap().write_all(&data).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(expected));
    if expected == 0 {
        let n = u32::from_le_bytes(out.stdout[..4].try_into().unwrap()) as usize;
        assert_eq!(out.stdout.len(), n + 8);
        assert_eq!(&out.stdout[4..8], &[0x48, 0x83, 0xec, 120]);
        assert_eq!(&out.stdout[n - 1..n + 4], &[0x48, 0x83, 0xc4, 120, 0xc3]);
    } else {
        assert!(out.stdout.is_empty());
    }
}

fn main() {
    let devices = Command::new("nvidia-smi")
        .args(["--query-gpu=uuid,name", "--format=csv,noheader"])
        .output()
        .unwrap();
    assert!(devices.status.success());
    let list = String::from_utf8(devices.stdout).unwrap();
    for model in ["NVIDIA GeForce RTX 3080", "NVIDIA GeForce RTX 5060 Ti"] {
        let (uuid, _) = list
            .lines()
            .filter_map(|s| s.split_once(", "))
            .find(|(_, name)| *name == model)
            .unwrap();
        // Build N independent results, then fold them. Both original inputs
        // remain live until the last independent operation.
        for n in [6, 7] {
            let mut ops: Vec<_> = (3..3 + n).map(|d| [1, d, 1, 2]).collect();
            ops.extend((4..3 + n).map(|r| [5, if r == 2 + n { 0 } else { 3 }, 3, r]));
            generate(uuid, &ops, if n == 6 { 0 } else { 3 });
        }
        generate(uuid, &[[1, 0, 3, 2]], 1);
        generate(uuid, &[[1, 0, 64, 2]], 1);
        generate(uuid, &[[1, 1, 1, 2]], 1);
        // A guard requires a known panic kind and a successor instruction.
        generate(uuid, &[[15, 1, 1, 255], [1, 0, 1, 2]], 1);
        generate(uuid, &[[15, 0, 1, 255]], 1);
        generate(uuid, &[[16, 0, 1, 2]], 1);
        generate(uuid, &[[1, 0, 1, 2]; 48], 0);
        generate(uuid, &[[1, 0, 1, 2]; 49], 1);
        // Signed division expands far enough to overflow the 4 KiB code buffer
        // even though the request is within the instruction count limit.
        generate(uuid, &[[12, 0, 1, 2]; 48], 3);
        println!("{model} passed frame, liveness and stream limits");
    }
}
