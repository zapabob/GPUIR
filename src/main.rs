//! Read one function from stdin and print its IR or CUDA source.
use gpuir::{lower_mir, lower_program, Language, Policy, Program};
use std::io::{self, Read, Write};

fn read(lang: &str, input: impl Read) -> Result<Program, String> {
    let mut src = String::new();
    input
        .take(65537)
        .read_to_string(&mut src)
        .map_err(|e| e.to_string())?;
    match lang {
        "c" => lower_program(&src, Language::C),
        "rust-wrap" => lower_program(&src, Language::Rust(Policy::Wrap)),
        "rust-check" => lower_program(&src, Language::Rust(Policy::Check)),
        "mir" => lower_mir(&src),
        _ => return Err(format!("unknown language {lang}")),
    }
    .map_err(|e| format!("{e:?}"))
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let usage = "usage: gpuir c|rust-wrap|rust-check|mir ir|cuda|c OR gpuir batch LANG FILE ...";
    if args.first().map(String::as_str) == Some("batch") {
        if args.len() < 3 || args.len() > 257 || args.len() % 2 == 0 {
            return Err(usage.into());
        }
        let mut functions = Vec::new();
        for pair in args[1..].as_chunks::<2>().0 {
            let file = std::fs::File::open(&pair[1]).map_err(|e| format!("{} {e}", pair[1]))?;
            functions.push(read(&pair[0], file).map_err(|e| format!("{} {e}", pair[1]))?);
        }
        let unit = Program::batch(&functions).map_err(|e| format!("{e:?}"))?;
        return io::stdout()
            .write_all(unit.as_bytes())
            .map_err(|e| e.to_string());
    }
    let [lang, target] = args.as_slice() else {
        return Err(usage.into());
    };
    let ir = read(lang, io::stdin())?;
    let text = match target.as_str() {
        "ir" => format!("{ir:#?}\n"),
        "c" => ir.c().map_err(|e| format!("{e:?}"))?,
        "cuda" => ir.cuda().map_err(|e| format!("{e:?}"))?,
        _ => return Err(usage.into()),
    };
    io::stdout()
        .write_all(text.as_bytes())
        .map_err(|e| e.to_string())
}
