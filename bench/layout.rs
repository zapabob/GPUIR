//! Compare a multi-block CUDA scan and scatter with an independent serial layout.
use super::{env, Command, Result};
use std::io::Write;
use std::process::Stdio;

pub fn check(uuid: &str, name: &str, arch: &str) -> Result<()> {
    const N: u32 = 8193;
    let mut request = (0xe000_0000 | N).to_le_bytes().to_vec();
    let mut text = Vec::new();
    let mut symbols = Vec::new();
    let mut strings = vec![0; 4];
    let mut metadata = Vec::new();
    let mut names = Vec::new();
    for i in 0..N {
        let a = if i & 1 == 0 { 1 } else { 3u32 };
        let b = if i & 2 == 0 { 1 } else { 7u32 };
        for w in [5, a, b, i, 0] {
            request.extend(w.to_le_bytes());
        }
        let label = match i % 4 {
            0 => format!("f{i}"),
            1 => format!("f{i:07}"),
            2 => format!("f{i:08}"),
            _ => format!("long_function_{i}_{}", "x".repeat(i as usize % 127)),
        };
        names.extend((label.len() as u32).to_le_bytes());
        names.extend(label.bytes());
        if label.len() <= 8 {
            symbols.extend(label.bytes());
            symbols.resize(symbols.len() + 8 - label.len(), 0);
        } else {
            symbols.extend([0; 4]);
            symbols.extend((strings.len() as u32).to_le_bytes());
            strings.extend(label.bytes());
            strings.push(0);
        }
        let start = text.len();
        symbols.extend((start as u32).to_le_bytes());
        symbols.extend([1, 0, 32, 0, 2, 0]);
        for (reg, k) in [(0xc9, a), (0xd2, b)] {
            if k != 1 {
                text.extend([0x69, reg]);
                text.extend(k.to_le_bytes());
            }
        }
        text.extend([0x8d, 4, 0x11]);
        if i != 0 {
            text.push(5);
            text.extend(i.to_le_bytes());
        }
        text.push(0xc3);
        metadata.extend(((text.len() - start) as u32).to_le_bytes());
        metadata.extend([0; 4]);
        text.resize(text.len().next_multiple_of(16), 0xcc);
    }
    request.extend(names);
    let size = strings.len() as u32;
    strings[..4].copy_from_slice(&size.to_le_bytes());
    let mut expected = (text.len() as u32).to_le_bytes().to_vec();
    expected.extend((size - 4).to_le_bytes());
    expected.extend(text);
    expected.extend(symbols);
    expected.extend(strings);
    expected.extend(metadata);
    let mut child = Command::new(env::var_os("GPUIR_NATIVE").ok_or("missing generator")?)
        .env("CUDA_VISIBLE_DEVICES", uuid)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or("missing stdin")?
        .write_all(&request)?;
    let result = child.wait_with_output()?;
    let log = String::from_utf8_lossy(&result.stderr);
    if !result.status.success()
        || !log
            .lines()
            .any(|s| s == format!("GPUIR CUDA device={name} {arch}"))
        || result.stdout != expected
    {
        return Err(format!(
            "{arch} layout mismatch at {:?}, {} of {} bytes, {log}",
            result
                .stdout
                .iter()
                .zip(&expected)
                .position(|(a, b)| a != b),
            result.stdout.len(),
            expected.len()
        )
        .into());
    }
    println!("{arch} CUDA layout matched {N} functions and symbols");
    Ok(())
}
