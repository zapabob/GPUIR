//! Direct generator tests for limits that optimised Rust may fold away.
use std::io::Write;
use std::process::{Command, Stdio};

fn generate(uuid: &str, ops: &[[u32; 4]], expected: i32) {
    check(uuid, ops, false, expected);
}

fn check<const N: usize>(uuid: &str, ops: &[[u32; N]], graph: bool, expected: i32) {
    check_types(uuid, ops, u32::from(graph), expected);
}

fn check_types<const N: usize>(uuid: &str, ops: &[[u32; N]], abi: u32, expected: i32) {
    let mut words = vec![0xc000_0001, 8, ops.len() as u32, 2, abi, 0];
    for op in ops {
        words.extend(op);
        words.resize(words.len() + 12 - N, 0);
    }
    run(uuid, words, expected);
}

fn run(uuid: &str, words: Vec<u32>, expected: i32) {
    check_frame(uuid, words, expected, false);
}

fn check_frame(uuid: &str, words: Vec<u32>, expected: i32, large: bool) {
    let output = invoke(uuid, words, expected);
    if expected == 0 {
        let n = u32::from_le_bytes(output[..4].try_into().unwrap()) as usize;
        assert_eq!(output.len(), n + 8);
        if large {
            assert_eq!(&output[4..11], &[0x48, 0x81, 0xec, 8, 4, 0, 0]);
            assert_eq!(&output[n - 4..n + 4], &[0x48, 0x81, 0xc4, 8, 4, 0, 0, 0xc3]);
            return;
        }
        assert_eq!(&output[4..8], &[0x48, 0x83, 0xec, 120]);
        assert_eq!(&output[n - 1..n + 4], &[0x48, 0x83, 0xc4, 120, 0xc3]);
    }
}

fn invoke(uuid: &str, words: Vec<u32>, expected: i32) -> Vec<u8> {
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
    if expected != 0 {
        assert!(out.stdout.is_empty());
    }
    out.stdout
}

fn long_stream(uuid: &str) {
    // Reverse the chain so liveness advances just one edge per reverse scan.
    let mut words = vec![0xc0000001, 8, 512, 2, 1, 0];
    let mut targets = Vec::new();
    for i in 0..510 {
        let target = match i {
            0 => 509,
            1 => 510,
            _ => i - 1,
        };
        words.extend([26, 0, 255, 255, target, 0, 0, 0, 0, 0, 0, 0]);
        targets.push(target);
    }
    words.extend([1, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
    words.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    let output = invoke(uuid, words.clone(), 0);
    // An undefined read must propagate all the way back to the entry.
    words[6 + 510 * 12 + 2] = 3;
    invoke(uuid, words, 3);
    let code = &output[4..output.len() - 4];
    let start = code
        .windows(5)
        .position(|w| w[0] == 0xe9 && w[1..] == (508i32 * 5).to_le_bytes())
        .unwrap();
    for (i, t) in targets.into_iter().enumerate() {
        let pos = start + 5 * i;
        assert_eq!(code[pos], 0xe9);
        let delta = i32::from_le_bytes(code[pos + 1..pos + 5].try_into().unwrap());
        assert_eq!(pos as i32 + 5 + delta, start as i32 + 5 * t as i32);
    }
    invoke(uuid, vec![0xc0000001, 8, 513, 2, 1, 0], 1);
    for count in [48, 49] {
        let mut words = vec![0xc0000001, 8, count + 1, 2, 0, 0];
        for _ in 0..count {
            words.extend([15, 1, 1, 255, 0, 0, 0, 0, 26, 0, 0, 0]);
        }
        words.extend([1, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
        let result = invoke(uuid, words, if count == 48 { 0 } else { 1 });
        if count == 48 {
            let n = u32::from_le_bytes(result[..4].try_into().unwrap()) as usize;
            assert_eq!(result.len(), 8 + n + 4 * 48);
            assert_eq!(result[4 + n..8 + n], 48u32.to_le_bytes());
            for site in result[8 + n..].chunks_exact(4) {
                let pos = u32::from_le_bytes(site.try_into().unwrap()) as usize;
                assert_eq!(result[4 + pos - 1], 0xe8);
            }
        }
    }
}

fn byte_boundaries(uuid: &str) {
    // The final add and frame take 61 bytes. Each dead signed division
    // contributes 127 bytes and each additional dead add contributes 29.
    for (bytes, divisions, adds) in [
        (4095, 24, 34),
        (4096, 3, 126),
        (4097, 11, 91),
        (32767, 242, 68),
        (32768, 250, 33),
        (32769, 229, 125),
    ] {
        let n = divisions + adds + 1;
        let mut words = vec![0xc0000001, 8, n, 2, 0, 0];
        for i in 0..n {
            words.extend([
                if i < divisions { 12 } else { 1 },
                0,
                1,
                2,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ]);
        }
        let output = invoke(uuid, words, if bytes > 32768 { 3 } else { 0 });
        if bytes <= 32768 {
            assert_eq!(output.len(), bytes + 8);
            assert_eq!(output[..4], (bytes as u32).to_le_bytes());
            assert_eq!(
                &output[bytes - 1..bytes + 4],
                &[0x48, 0x83, 0xc4, 120, 0xc3]
            );
        }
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
        for n in [6, 7, 24] {
            let mut ops: Vec<_> = (3..3 + n).map(|d| [1, d, 1, 2]).collect();
            ops.extend((4..3 + n).map(|r| [5, if r == 2 + n { 0 } else { 3 }, 3, r]));
            let mut words = vec![0xc0000001, 8, ops.len() as u32, 2, 0, 0];
            for op in ops {
                words.extend(op);
                words.extend([0; 8]);
            }
            check_frame(uuid, words, 0, n >= 7);
        }
        generate(uuid, &[[1, 0, 3, 2]], 1);
        generate(uuid, &[[1, 0, 64, 2]], 1);
        generate(uuid, &[[1, 1, 1, 2]], 1);
        // A guard requires a known panic kind and a successor instruction.
        generate(uuid, &[[15, 1, 1, 255], [1, 0, 1, 2]], 1);
        generate(uuid, &[[15, 0, 1, 255]], 1);
        generate(uuid, &[[16, 0, 1, 2]], 1);
        generate(uuid, &[[1, 0, 1, 2]; 48], 0);
        generate(uuid, &[[1, 0, 1, 2]; 49], 0);
        long_stream(uuid);
        byte_boundaries(uuid);
        // Long division sequences use the second pass and still have a hard limit.
        generate(uuid, &[[12, 0, 1, 2]; 48], 0);
        generate(uuid, &[[12, 0, 1, 2]; 512], 3);
        let branch = [27, 0, 1, 255, 1, 3];
        let assign = [1, 0, 1, 2, 0, 0];
        let jump = [26, 0, 255, 255, 4, 0];
        let ret = [28, 0, 0, 255, 0, 0];
        // Extended signatures use a trailing type table. The return place
        // reserves local zero, leaving at most 63 argument positions.
        for (count, types, expected) in [
            (3, vec![0, 0], 1),
            (3, vec![0, 0, 9], 1),
            (63, vec![0; 63], 0),
            (64, vec![0; 64], 1),
        ] {
            let mut request = vec![0xc000_0001, 8, 2, count, 2, 0];
            request.extend([1, 0, 1, count, 0, 0, 0, 0, 0, 0, 0, 0]);
            request.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
            request.extend(types);
            run(uuid, request, expected);
        }
        // Width tags are bytes. Invalid values must not alias valid slots.
        check_types(uuid, &[assign, ret], 1 | (8 << 8) | (8 << 16), 0);
        check_types(uuid, &[assign, ret], 1 | (9 << 8), 1);
        check_types(uuid, &[assign, ret], 1 | (9 << 16), 1);
        check(uuid, &[[1, 9 << 8, 1, 2, 0, 0], ret], true, 1);
        check(uuid, &[[1, (8 << 8) | 64, 1, 2, 0, 0], ret], true, 1);
        check(uuid, &[branch, assign, jump, assign, ret], true, 0);
        // The second edge can reach the return before local zero is defined.
        check(uuid, &[branch, assign, jump, jump, ret], true, 3);
        check(uuid, &[branch, ret], true, 1);
        check(uuid, &[jump, ret], true, 1);
        // A use before the first assignment cannot be fixed by a back edge.
        check(
            uuid,
            &[[1, 0, 3, 2], [1, 3, 1, 2], [26, 0, 255, 255]],
            true,
            3,
        );
        println!("{model} passed frame, liveness and stream limits");
    }
}
