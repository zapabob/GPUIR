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

const MIR_BLOCK: u32 = 0x8000_0000;

fn mir_blocks(uuid: &str) {
    // Parity: a marked MIR-block stream with a two-arm SwitchInt (using an
    // unmarked fallthrough to the next comparison), an Assert+Goto block and
    // a Return must match the equivalent pre-resolved legacy stream byte for byte.
    let legacy = vec![
        0xc000_0001,
        8,
        8,
        2,
        1,
        0,
        // bb0 (0): switch v1 on 10 -> bb1 (2), fallthrough -> 1; on 20 -> bb2 (4), else -> bb3 (6)
        27,
        0,
        1,
        255,
        2,
        1,
        0,
        0,
        10,
        0,
        0,
        0,
        27,
        0,
        1,
        255,
        4,
        6,
        0,
        0,
        20,
        0,
        0,
        0,
        // bb1 (2): assert v1; goto bb3 (6)
        15,
        1,
        1,
        255,
        0,
        0,
        0,
        0,
        26,
        0,
        0,
        0,
        26,
        0,
        255,
        255,
        6,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        // bb2 (4): v0 = v1 + v2; goto bb3 (6)
        1,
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
        26,
        0,
        255,
        255,
        6,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        // bb3 (6): v0 = v1; return
        1,
        0,
        1,
        255,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        28,
        0,
        0,
        255,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let mut marked = legacy.clone();
    marked[4] = 1 | MIR_BLOCK;
    marked[6 + 1] |= MIR_BLOCK;
    marked[6 + 4] = 1 | MIR_BLOCK;
    marked[6 + 12 + 4] = 2 | MIR_BLOCK;
    marked[6 + 12 + 5] = 3 | MIR_BLOCK;
    marked[6 + 2 * 12 + 1] |= MIR_BLOCK;
    marked[6 + 3 * 12 + 4] = 3 | MIR_BLOCK;
    marked[6 + 4 * 12 + 1] |= MIR_BLOCK;
    marked[6 + 5 * 12 + 4] = 3 | MIR_BLOCK;
    marked[6 + 6 * 12 + 1] |= MIR_BLOCK;
    assert_eq!(invoke(uuid, marked.clone(), 0), invoke(uuid, legacy, 0));

    // Reject abi==0 with MIR_BLOCK, missing entry mark, empty marks, stray bit 31,
    // out-of-range block, unmarked jumps/arms, invalid fallthroughs and extra dst bits.
    let mut bad_abi = marked.clone();
    bad_abi[4] = MIR_BLOCK;
    invoke(uuid, bad_abi, 1);

    let mut no_entry = marked.clone();
    no_entry[6 + 1] &= !MIR_BLOCK;
    invoke(uuid, no_entry, 1);

    let mut none_marked = vec![0xc000_0001, 8, 1, 2, 1 | MIR_BLOCK, 0];
    none_marked.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    invoke(uuid, none_marked, 1);

    let mut stray_mark = vec![0xc000_0001, 8, 1, 2, 1, 0];
    stray_mark.extend([28, MIR_BLOCK, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    invoke(uuid, stray_mark, 1);

    let mut oob_block = marked.clone();
    oob_block[6 + 4] = 4 | MIR_BLOCK;
    invoke(uuid, oob_block, 1);

    let mut unmarked_goto = marked.clone();
    unmarked_goto[6 + 3 * 12 + 4] = 6;
    invoke(uuid, unmarked_goto, 1);

    let mut unmarked_arm = marked.clone();
    unmarked_arm[6 + 4] = 2;
    invoke(uuid, unmarked_arm, 1);

    let mut skip_fallthrough = marked.clone();
    skip_fallthrough[6 + 5] = 2;
    invoke(uuid, skip_fallthrough, 1);

    let mut head_fallthrough = marked.clone();
    head_fallthrough[6 + 12 + 5] = 2;
    invoke(uuid, head_fallthrough, 1);

    // Unmarked fallthrough from switch at bb0 into non-switch assert at bb1 (with bb1 unmarked
    // as a block start so only the op!=27 check catches it).
    let mut non_switch_fallthrough = vec![0xc000_0001, 8, 3, 2, 1 | MIR_BLOCK, 0];
    non_switch_fallthrough.extend([27, MIR_BLOCK, 1, 255, MIR_BLOCK, 1, 0, 0, 1, 0, 0, 0]);
    non_switch_fallthrough.extend([15, 1, 1, 255, 0, 0, 0, 0, 26, 0, 0, 0]);
    non_switch_fallthrough.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    invoke(uuid, non_switch_fallthrough, 1);

    let mut bad_dst_bit = marked.clone();
    bad_dst_bit[6 + 4 * 12 + 1] |= 0x4000_0000;
    invoke(uuid, bad_dst_bit, 1);

    // 48 vs 49 panic sites in marked mode.
    for count in [48u32, 49] {
        let mut words = vec![0xc000_0001, 8, count + 2, 2, 1 | MIR_BLOCK, 0];
        for i in 0..count {
            words.extend([
                15,
                1 | if i == 0 { MIR_BLOCK } else { 0 },
                1,
                255,
                0,
                0,
                0,
                0,
                26,
                0,
                0,
                0,
            ]);
        }
        words.extend([1, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
        words.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
        invoke(uuid, words, if count == 48 { 0 } else { 1 });
    }

    // 512 single-instruction MIR blocks exercise every BlockScan lane and slot.
    let mut many_legacy = vec![0xc000_0001, 8, 512, 2, 1, 0];
    let mut many_marked = vec![0xc000_0001, 8, 512, 2, 1 | MIR_BLOCK, 0];
    for i in 0..510u32 {
        let target = match i {
            0 => 509,
            1 => 510,
            _ => i - 1,
        };
        many_legacy.extend([26, 0, 255, 255, target, 0, 0, 0, 0, 0, 0, 0]);
        many_marked.extend([
            26,
            MIR_BLOCK,
            255,
            255,
            target | MIR_BLOCK,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ]);
    }
    many_legacy.extend([1, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
    many_legacy.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    many_marked.extend([1, MIR_BLOCK, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
    many_marked.extend([28, MIR_BLOCK, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(invoke(uuid, many_marked, 0), invoke(uuid, many_legacy, 0));

    // Trailing type table validation at the 63rd argument slot (past warp 0).
    for bad_last in [false, true] {
        let mut req = vec![0xc000_0001, 8, 2, 63, 2 | MIR_BLOCK, 0];
        req.extend([1, MIR_BLOCK, 1, 63, 0, 0, 0, 0, 0, 0, 0, 0]);
        req.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
        req.extend(std::iter::repeat_n(0u32, 62));
        req.push(u32::from(bad_last) * 9);
        run(uuid, req, i32::from(bad_last));
    }

    // Legacy straight-line undefined read is rejected on GPU with exit 1.
    let mut undef = vec![0xc000_0001, 8, 1, 2, 0, 0];
    undef.extend([1, 0, 3, 2, 0, 0, 0, 0, 0, 0, 0, 0]);
    invoke(uuid, undef, 1);

    // Batch with a valid wide function followed by an invalid one rejects all output.
    let mut batch = marked;
    batch[0] = 0xc000_0002;
    batch.extend([8, 1, 2, 1 | MIR_BLOCK, 0]);
    batch.extend([28, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    invoke(uuid, batch, 1);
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
        mir_blocks(uuid);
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
