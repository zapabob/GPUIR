//! Synthetic v4 record tests. Exercise COFF limits without linking synthetic code.
use std::io::{Read, Write};
use std::process::{Command, Stdio};

fn tables(device: &str, words: &[u32]) -> std::process::Output {
    batch(device, 1, words)
}

fn batch(device: &str, n: u32, words: &[u32]) -> std::process::Output {
    let mut child = Command::new(std::env::var_os("GPUIR_NATIVE").unwrap())
        .env("CUDA_VISIBLE_DEVICES", device)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(&(0xf0000000 | n).to_le_bytes()).unwrap();
    for _ in 0..n {
        for v in [5u32, 1, 1, 0, 0] {
            input.write_all(&v.to_le_bytes()).unwrap();
        }
    }
    for i in 0..n {
        input.write_all(&8u32.to_le_bytes()).unwrap();
        input.write_all(format!("f{i:07}").as_bytes()).unwrap();
    }
    let mut phase = vec![0; 16 + 42 * n as usize];
    child
        .stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut phase)
        .unwrap();
    assert_eq!(phase[..4], (12 + 42 * n).to_le_bytes());
    let bytes: Vec<_> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    input.write_all(&bytes).unwrap();
    drop(input);
    child.wait_with_output().unwrap()
}

#[test]
fn compact_frames() {
    let n = 1025u32;
    let mut full = vec![16 * n, n, 0, 0, n, 0, 0];
    let mut compact = full.clone();
    compact[4] |= 1 << 31;
    let mut ranges = Vec::new();
    let mut handlers = 0;
    let mut offsets = Vec::new();
    for i in 0..n {
        let (flags, count) = [(0, 0), (1 << 31, 2), (1 << 30, 0), (0, 1)][i as usize % 4];
        let frame = [i, 16, flags | count];
        let first = ranges.len() as u32 / 3;
        full.extend(frame);
        full.extend([handlers, first]);
        compact.extend(frame);
        if count > 0 {
            offsets.push((i, 8 + 16 * (handlers + first)));
            handlers += 1;
        }
        for j in 0..count {
            ranges.extend([j + 1, j + 2, 12]);
        }
    }
    for request in [&mut full, &mut compact] {
        request[5] = handlers;
        request[6] = ranges.len() as u32 / 3;
        request.extend(&ranges);
    }
    for device in ["0", "1"] {
        let legacy = batch(device, n, &full);
        let result = batch(device, n, &compact);
        assert!(legacy.status.success() && result.status.success());
        assert_eq!(legacy.stdout, result.stdout);
        for &(i, offset) in &offsets {
            let start = 144 + 12 * i as usize + 8;
            assert_eq!(result.stdout[start..start + 4], offset.to_le_bytes());
        }
        for (request, idx) in [
            (&compact, 5),
            (&full, 7 + 5 * 512 + 4),
            (&compact, 7 + 3 * 1024),
        ] {
            let mut bad = request.clone();
            bad[idx] += 1;
            let out = batch(device, n, &bad);
            assert_eq!(out.status.code(), Some(5));
            assert!(out.stdout.is_empty());
        }
        for bad in [
            &[16, 1, 1, 0, 0, 0, 0, 16, 0][..],
            &[16, 1, 1, 0, 0, 0, 0, 0, 1],
            &[16, 1, 0, 1, 0, 0, 0, 4, 0, 0, 0],
            &[16, 1, 0, 1, 0, 0, 0, 5, 0, 0, 16],
            &[16, 1, 0, 0, 0, 0, 1, 0, 1, 2],
        ] {
            let out = tables(device, bad);
            assert_eq!(out.status.code(), Some(5));
            assert!(out.stdout.is_empty());
        }
    }
}

#[test]
fn relocation_limit() {
    for device in ["0", "1"] {
        let mut request = vec![16, 1, 65534, 0, 0, 0, 0];
        for i in 0..65534 {
            request.extend([i % 12, 0]);
        }
        let result = tables(device, &request);
        eprintln!("{}", String::from_utf8_lossy(&result.stderr));
        assert!(result.status.success());
        assert_eq!(result.stdout.len(), 64 + 655340);
        assert_eq!(result.stdout[52..54], 65534u16.to_le_bytes());
        for (i, r) in result.stdout[64..].as_chunks::<10>().0.iter().enumerate() {
            assert_eq!(*r, [(i % 12) as u8, 0, 0, 0, 0, 0, 0, 0, 4, 0]);
        }
        for bad in [
            &[16, 1, 65535, 0, 0, 0, 0][..],
            &[16, 1, 0, 0, 1, 1, 1, 0, 8, 1, 0, 1, 1, 2, 9],
            &[16, 1, 0, 0, 1, 1, 0, 0, 8, 0, 0, 0],
        ] {
            let rejected = tables(device, bad);
            assert_eq!(rejected.status.code(), Some(5));
            assert!(rejected.stdout.is_empty());
        }
    }
}

#[test]
fn spill_records() {
    let large = 1u32 << 31;
    for device in ["0", "1"] {
        for count in [0, 1] {
            let mut request = vec![16, 1, 0, 0, 1, count, count, 0, 16, large | count, 0, 0];
            if count == 1 {
                request.extend([7, 9, 10]);
            }
            let result = tables(device, &request);
            assert!(result.status.success());
            let data = &result.stdout;
            assert_eq!(data[152..156], 8u32.to_le_bytes());
            let xdata = &data[144 + 42..];
            assert_eq!(xdata[..8], [1, 4, 1, 0, 4, 0xe2, 0, 0]);
            assert_eq!(
                xdata[8..16],
                [if count == 1 { 17 } else { 1 }, 7, 2, 0, 7, 1, 67, 0]
            );
            if count == 1 {
                assert_eq!(xdata[20..24], 1u32.to_le_bytes());
            }
        }
        // Large functions still need a matching end address in .pdata.
        for len in [4097, 32768, 32769] {
            let out = tables(device, &[len, 1, 0, 0, 1, 0, 0, 0, len, large, 0, 0]);
            if len > 32768 {
                assert_eq!(out.status.code(), Some(5));
                assert!(out.stdout.is_empty());
            } else {
                assert!(out.status.success());
                assert_eq!(out.stdout[148..152], len.to_le_bytes());
            }
        }
        let wide = 1 << 30;
        let frame = tables(device, &[16, 1, 0, 0, 1, 0, 0, 0, 16, wide, 0, 0]);
        assert!(frame.status.success());
        assert_eq!(frame.stdout[152..156], 8u32.to_le_bytes());
        assert_eq!(&frame.stdout[144 + 42 + 8..], &[1, 7, 2, 0, 7, 1, 129, 0]);
        for invalid in [
            &[16, 1, 0, 0, 1, 0, 0, 0, 16, wide | large, 0, 0][..],
            &[16, 1, 0, 0, 1, 1, 1, 0, 16, wide | 1, 0, 0, 7, 9, 10],
        ] {
            let rejected = tables(device, invalid);
            assert_eq!(rejected.status.code(), Some(5));
            assert!(rejected.stdout.is_empty());
        }
        let bad = tables(device, &[16, 1, 0, 0, 1, 0, 0, 0, 16, large | 49, 0, 0]);
        assert_eq!(bad.status.code(), Some(5));
        assert!(bad.stdout.is_empty());
    }
}
