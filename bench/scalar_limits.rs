//! Exercise the native scalar protocol independently of the MIR producer.
use std::{
    env,
    io::Write,
    process::{Command, Stdio},
};
type Op = [u32; 8];
fn op(code: u32, dst: u32) -> Op {
    [code, dst, 255, 255, 0, 0, 0, 0]
}

fn run(uuid: &str, labels: u32, count: u32, ops: &[Op], expected: i32) -> Vec<u8> {
    let words = [0xc000_0001, 6, count, 0, labels, 0]
        .into_iter()
        .chain(ops.iter().flatten().copied());
    send(uuid, words, expected)
}
fn send(uuid: &str, words: impl Iterator<Item = u32>, expected: i32) -> Vec<u8> {
    let mut child = Command::new(env::var_os("GPUIR_NATIVE").unwrap())
        .env("CUDA_VISIBLE_DEVICES", uuid)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let bytes: Vec<_> = words.flat_map(u32::to_le_bytes).collect();
    child.stdin.take().unwrap().write_all(&bytes).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(expected),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    if expected != 0 {
        assert!(out.stdout.is_empty());
    }
    out.stdout
}

pub fn check(uuid: &str) {
    // All branch displacements must be relative to the end of the jump.
    // Alternate forward and backward references across the old mask boundary.
    for (labels, length) in [(32, 96), (33, 97), (127, 511), (128, 512)] {
        let mut ops = Vec::new();
        let mut code = Vec::new();
        let mut positions = Vec::new();
        let mut jumps = Vec::new();
        for i in 0..labels {
            positions.push(code.len());
            ops.push(op(0, i));
            let dest = if i % 2 == 0 { labels - 1 } else { 0 };
            ops.push(op(20, dest));
            jumps.push((code.len(), dest));
            code.extend([0xe9, 0, 0, 0, 0]);
        }
        while ops.len() < length {
            let dest = (ops.len() as u32) % labels;
            ops.push(op(20, dest));
            jumps.push((code.len(), dest));
            code.extend([0xe9, 0, 0, 0, 0]);
        }
        for (pos, dest) in jumps {
            let displacement = positions[dest as usize] as i32 - pos as i32 - 5;
            code[pos + 1..pos + 5].copy_from_slice(&displacement.to_le_bytes());
        }
        code.push(0xc3);
        let output = run(uuid, labels, length as u32, &ops, 0);
        assert_eq!(output[..4], (code.len() as u32).to_le_bytes());
        assert_eq!(output[4..output.len() - 4], code);
        assert_eq!(output[output.len() - 4..], [0; 4]);
    }
    // All 59 temporaries interfere. The final qword ends at the caller's RSP.
    let mut pressure = vec![op(0, 0), op(257, 0)];
    for i in 5..64 {
        let mut set = op(257, i);
        set[4] = i;
        pressure.push(set);
    }
    for i in 5..64 {
        let mut add = op(258, 0);
        add[2] = 0;
        add[3] = i;
        pressure.push(add);
    }
    let mut ret = op(22, 0);
    ret[2] = 0;
    pressure.push(ret);
    let result = run(uuid, 1, pressure.len() as u32, &pressure, 0);
    let code = &result[4..result.len() - 4];
    assert_eq!(result[..4], (code.len() as u32).to_le_bytes());
    assert!(code.starts_with(&[0x48, 0x81, 0xec, 0x18, 2, 0, 0]));
    assert!(code.ends_with(&[0x48, 0x81, 0xc4, 0x18, 2, 0, 0, 0xc3, 0xc3]));
    for offset in (120u32..536).step_by(8) {
        for prefix in [[0x48, 0x89, 0x84, 0x24], [0x48, 0x8b, 0x8c, 0x24]] {
            assert!(code
                .windows(8)
                .any(|b| b[..4] == prefix && b[4..] == offset.to_le_bytes()));
        }
    }
    run(uuid, 129, 129, &[], 1);
    run(uuid, 1, 513, &[], 1);
    let mut invalid: Vec<_> = (0..128).map(|i| op(0, i)).collect();
    invalid[127] = op(0, 126);
    run(uuid, 128, 128, &invalid, 1);
    invalid[127] = op(20, 127);
    run(uuid, 128, 128, &invalid, 1);
    invalid[127] = op(20, 128);
    run(uuid, 128, 128, &invalid, 1);
    // A valid instruction count can still exceed the machine code buffer.
    let mut huge = vec![op(1, 0); 512];
    huge[0] = op(0, 0);
    run(uuid, 1, 512, &huge, 3);
    // Reject the entire batch if a later function exceeds the byte budget.
    for header in [0xc000_0002, 0xe000_0002, 0xf000_0002] {
        let mut words = vec![header, 6, 2, 0, 1, 0];
        words.extend(op(0, 0));
        words.extend(op(22, 0));
        words.extend([6, 512, 0, 1, 0]);
        words.extend(huge.iter().flatten().copied());
        if header != 0xc000_0002 {
            words.extend([
                4,
                u32::from_le_bytes(*b"good"),
                4,
                u32::from_le_bytes(*b"huge"),
            ]);
        }
        send(uuid, words.into_iter(), 3);
    }
    println!("Scalar labels, displacements, stream and output bounds passed");
}
