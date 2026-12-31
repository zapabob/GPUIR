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

fn check_records(uuid: &str) {
    let counts: Vec<u32> = [0, 1, 48, 7, 47].into_iter().cycle().take(257).collect();
    let n = counts.len() as u32;
    let mut words = vec![0xc000_0000 | n];
    for &count in &counts {
        words.extend([6, count + 2, 0, 1, 0]);
        words.extend(op(0, 0));
        for _ in 0..count {
            words.extend(op(40, 0));
        }
        words.extend(op(22, 0));
    }
    let raw = send(uuid, words.iter().copied(), 0);
    let mut rest = raw.as_slice();
    let mut expected = Vec::new();
    let mut text = 0usize;
    for count in counts {
        let len = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
        text += len.next_multiple_of(16);
        expected.extend_from_slice(&rest[..4]);
        let (code, tail) = rest[4..].split_at(len);
        let (sites, next) = tail.split_at(4 + 4 * count as usize);
        assert_eq!(sites[..4], count.to_le_bytes());
        for bytes in sites[4..].chunks_exact(4) {
            let offset = u32::from_le_bytes(bytes.try_into().unwrap()) as usize;
            assert_eq!(code[offset - 1], 0xe8);
        }
        expected.extend_from_slice(sites);
        rest = next;
    }
    assert!(rest.is_empty());
    words[0] = 0xe000_0000 | n;
    for i in 0..n - 1 {
        words.extend([
            4,
            u32::from_le_bytes(format!("f{i:03}").as_bytes().try_into().unwrap()),
        ]);
    }
    // The last name puts the first record at an odd address.
    words.push(12);
    words.extend(
        b"long_name_01"
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap())),
    );
    let image = send(uuid, words.into_iter(), 0);
    assert_eq!(image[..4], (text as u32).to_le_bytes());
    assert_eq!(image[4..8], 13u32.to_le_bytes());
    assert_eq!(&image[8 + text + 18 * n as usize + 4 + 13..], expected);
}

pub fn check(uuid: &str) {
    check_records(uuid);
    // Wide checked operations produce full pairs and must be followed by
    // a control transfer. A branch cannot be used as a binary operation.
    for (opcode, dst) in [
        (46, 0),
        (41, 0),
        (45, 0),
        (39, 256),
        (29, 256),
        (38, 64),
        (26, 0),
    ] {
        let mut request = vec![0xc000_0001, 8, 2, 2, 1, 0];
        request.extend([opcode, dst, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
        request.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
        send(uuid, request.into_iter(), 1);
    }
    send(
        uuid,
        [
            0xc000_0001,
            8,
            1,
            2,
            1,
            0,
            33,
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
        ]
        .into_iter(),
        1,
    );
    // Bit intrinsics admit only the width flag and unary forms have no second slot.
    for invalid in [
        54 | 512,
        55 | 1024,
        56 | 65536,
        57 | 0x900,
        58 | 0x1100,
        61 | 0x400,
        62 | 0x900,
        63,
    ] {
        run(uuid, 1, 2, &[op(0, 0), op(invalid, 0)], 1);
    }
    let mut unary = op(60, 0);
    unary[3] = 0;
    run(uuid, 1, 2, &[op(0, 0), unary], 1);
    // Narrow arithmetic cannot also select a 64-bit or floating operand.
    for invalid in [2 | 0x900, 9 | 0xc00, 32 | 0x1100, 36 | 0x1800] {
        run(uuid, 1, 2, &[op(0, 0), op(invalid, 0)], 1);
    }
    // Inline data must end exactly where the address-producing instruction
    // resumes. Truncated records must fail before any code is published.
    let mut text = op(51, 0);
    text[4] = 512;
    let mut chunk = op(29, 0);
    chunk[4] = u32::from_le_bytes(*b"abcd");
    chunk[5] = u32::from_le_bytes(*b"efgh");
    chunk[6] = 8;
    let mut literal = vec![op(0, 0), text];
    literal.extend([chunk; 64]);
    let output = run(uuid, 1, 66, &literal, 0);
    assert_eq!(
        &output[4..16],
        &[0x48, 0x8d, 5, 5, 0, 0, 0, 0xe9, 0, 2, 0, 0]
    );
    assert_eq!(&output[16..528], b"abcdefgh".repeat(64));
    run(uuid, 1, 65, &literal[..65], 1);
    literal[65][6] = 7;
    run(uuid, 1, 66, &literal, 1);
    literal[65] = chunk;
    literal[1][4] = 513;
    run(uuid, 1, 66, &literal, 1);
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
    // A forward jump crosses the inline buffer. Regeneration must preserve
    // the allocated slots and every byte of the original frame and body.
    let mut extended = vec![op(0, 0), op(20, 1)];
    extended.extend([op(257, 0); 250]);
    extended.push(op(0, 1));
    extended.extend_from_slice(&pressure[1..]);
    let larger = run(uuid, 2, extended.len() as u32, &extended, 0);
    let body = &larger[4..larger.len() - 4];
    assert_eq!(&body[..7], &code[..7]);
    assert_eq!(body[7], 0xe9);
    let target = 12 + u32::from_le_bytes(body[8..12].try_into().unwrap()) as usize;
    assert!(target > 4096);
    assert_eq!(&body[target..], &code[7..]);
    // Keep every temporary live solely through its pointer operand. The
    // last one must still land at RSP+528, even for a write through it.
    for store in [false, true] {
        let mut indirect = pressure[..61].to_vec();
        for slot in 5..64 {
            let pointer = 0x40000040 | slot;
            let mut access = op(257, if store { pointer } else { 0 });
            access[2] = if store { 0 } else { pointer };
            indirect.push(access);
        }
        indirect.push(ret);
        let result = run(uuid, 1, indirect.len() as u32, &indirect, 0);
        let mut expected = vec![0x48, 0x8b, 0x94, 0x24];
        expected.extend(528u32.to_le_bytes());
        expected.extend([0x48, if store { 0x89 } else { 0x8b }, 0x02]);
        assert!(result.windows(expected.len()).any(|w| w == expected));
    }
    for invalid in [0x40000000, 0x40000040, 0x40000081, 0x7fffffff] {
        let mut read = op(257, 0);
        read[2] = invalid;
        run(uuid, 1, 2, &[op(0, 0), read], 1);
        run(uuid, 1, 2, &[op(0, 0), op(257, invalid)], 1);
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
    // Cross the inline boundary twice with a small function in between.
    // Raw and packed modes must agree even if GPU allocation order changes.
    let mut huge = vec![op(1, 0); 512];
    huge[0] = op(0, 0);
    let mut raw = Vec::new();
    let mut packed = Vec::new();
    for (index, n) in [512, 2, 400].into_iter().enumerate() {
        let mut ops = huge[..n].to_vec();
        for (i, ins) in ops.iter_mut().enumerate().skip(1) {
            ins[4] = (i + index * 1024) as u32;
        }
        let single = run(uuid, 1, n as u32, &ops, 0);
        let len = u32::from_le_bytes(single[..4].try_into().unwrap()) as usize;
        assert_eq!(len > 4096, n > 2);
        assert_eq!(single.len(), len + 8);
        assert_eq!(single[len + 3], 0xc3);
        for ins in &ops[1..] {
            assert!(single[4..4 + len]
                .windows(10)
                .any(|w| w[..2] == [0x48, 0xb8] && w[2..] == (ins[4] as u64).to_le_bytes()));
        }
        raw.extend([6, n as u32, 0, 1, 0]);
        raw.extend(ops.iter().flatten().copied());
        packed.extend_from_slice(&single[4..4 + len]);
        packed.resize(packed.len().next_multiple_of(16), 0xcc);
    }
    let header = [0xe0000003];
    let name_words = [
        4,
        u32::from_le_bytes(*b"big1"),
        4,
        u32::from_le_bytes(*b"tiny"),
        4,
        u32::from_le_bytes(*b"big2"),
    ];
    let image = send(uuid, header.into_iter().chain(raw).chain(name_words), 0);
    assert_eq!(image[..4], (packed.len() as u32).to_le_bytes());
    assert_eq!(image[8..8 + packed.len()], packed);
    // Reject the entire batch if a later function exceeds the byte budget.
    for header in [0xc000_0002, 0xe000_0002, 0xf000_0002] {
        let mut words = vec![header, 6, 2, 0, 1, 0];
        words.extend(op(0, 0));
        words.extend(op(22, 0));
        words.extend([8, 512, 2, 0, 0]);
        for _ in 0..512 {
            words.extend([12, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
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
