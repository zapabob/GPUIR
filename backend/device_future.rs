//! Emit CUDA source from the same concrete coroutine instructions as Win64.
use crate::native::Batch;
use rustc_middle::ty::Ty;
use std::{collections::BTreeSet, path::Path};

#[derive(Default)]
pub struct Export<'t> {
    pub constructors: Vec<(String, Ty<'t>, u64)>,
    pub polls: Vec<(String, Ty<'t>)>,
    pub children: BTreeSet<String>,
}
enum Function {
    Init,
    Resume,
    Child,
}

fn slot(index: u32, bytes: u64, write: bool) -> Result<String, String> {
    if index < 64 {
        return Ok(format!("r[{index}]"));
    }
    let off = (index >> 8) & 0x7fffff;
    let width = match index & 255 {
        17 => 4,
        49 => 1,
        _ => return Err("unsupported CUDA frame field".into()),
    };
    if index >> 31 != 1 || u64::from(off + width) > bytes {
        return Err("invalid CUDA frame offset".into());
    }
    Ok(if write {
        format!("store<{width}>(frame+{off},")
    } else {
        format!("load<{width}>(frame+{off})")
    })
}
fn operand(index: u32, v: u32, hi: u32, bytes: u64) -> Result<String, String> {
    if index == 255 {
        if hi != 0 {
            return Err("wide CUDA operand".into());
        }
        return Ok(format!("{v}u"));
    }
    slot(index, bytes, false)
}
impl Export<'_> {
    fn function(
        &self,
        batch: &Batch,
        idx: usize,
        kind: Function,
        bytes: u64,
    ) -> Result<String, String> {
        let p = &batch[idx].1;
        let mut body = String::from("unsigned r[64]={};\n");
        let ops = p[5..].as_chunks::<8>().0;
        if ops.iter().any(|s| s[0] == 40) {
            body += "unsigned arg=0;\n";
        }
        if matches!(kind, Function::Init) {
            for j in 1..p[2] {
                body += &format!("r[{}]=input.args[{}];\n", j + 1, j - 1);
            }
        }
        for &[op, d, a, b, x, h, y, k] in p[5..].as_chunks::<8>().0 {
            let lhs = || operand(a, x, h, bytes);
            let rhs = || operand(b, y, k, bytes);
            let expr = match op {
                0 => {
                    if ops.iter().any(|s| matches!(s[0], 20 | 21) && s[1] == d) {
                        body += &format!("bb{d}:;\n");
                    }
                    continue;
                }
                1 | 257 => lhs()?,
                2..=7 => {
                    let sign = ["+", "-", "*", "&", "|", "^"][(op - 2) as usize];
                    format!("{} {sign} {}", lhs()?, rhs()?)
                }
                20 => {
                    body += &format!("goto bb{d};\n");
                    continue;
                }
                21 => {
                    body += &format!("if ({}=={}) goto bb{d};\n", lhs()?, rhs()?);
                    continue;
                }
                22 => {
                    body += &match kind {
                        Function::Init => "return 0;\n".into(),
                        Function::Child => format!("return {};\n", lhs()?),
                        Function::Resume => "return 2;\n".into(),
                    };
                    continue;
                }
                26 if matches!(kind, Function::Resume) => {
                    body += "return 2;\n";
                    continue;
                }
                31 => continue,
                // Child MIR validation proves these loads and the indirect
                // call belong to core's inlined notification path.
                47 if matches!(kind, Function::Child) => continue,
                39 if y == 0 && matches!(kind, Function::Child) => continue,
                38 if y == 1 && matches!(kind, Function::Child) => {
                    body += "++wakes;\n";
                    continue;
                }
                258 if a == 1 && b == 255 && k == 0 && u64::from(y) < bytes => format!("{y}u"),
                39 if y <= 1 && matches!(kind, Function::Resume) => {
                    if y == 0 {
                        body += &format!("arg={};\n", lhs()?);
                    }
                    continue;
                }
                40 if y == 2
                    && matches!(kind, Function::Resume)
                    && batch
                        .get(k as usize)
                        .is_some_and(|(name, _)| self.children.contains(name)) =>
                {
                    body += &format!("if (arg>={bytes}u) return 2;\n");
                    format!("child{k}(frame+arg,wakes)")
                }
                46 if matches!(kind, Function::Resume) => {
                    body += &format!("value={}; return {};\n", rhs()?, lhs()?);
                    continue;
                }
                _ => return Err(format!("unsupported CUDA future instruction {op}")),
            };
            let dest = slot(d, bytes, true)?;
            body += &if d < 64 {
                format!("{dest}={expr};\n")
            } else {
                format!("{dest}{expr});\n")
            };
        }
        Ok(format!("{{\n{body}return 2;\n}}\n"))
    }

    pub fn generate(&self, batch: &Batch, path: &Path) -> Result<String, String> {
        let ([(ctor, t, size)], [(poll, u)]) =
            (self.constructors.as_slice(), self.polls.as_slice())
        else {
            return Err("export a single CUDA future per crate".into());
        };
        if t != u || !(1..=4096).contains(size) || !path.is_absolute() {
            return Err("invalid CUDA future layout or output path".into());
        }
        let find = |name: &str| {
            batch
                .iter()
                .position(|(n, _)| n == name)
                .ok_or("missing future code")
        };
        let init = find(ctor)?;
        let args = batch[init].1[2] - 1;
        if !(1..=3).contains(&args) {
            return Err("expected one to three u32 inputs".into());
        }
        let mut out=format!("#pragma once\n#include <cuda_runtime.h>\n#include <cstdint>\n#include <cooperative_groups.h>\nnamespace gpuir {{\nstruct Input {{ unsigned args[{args}]; }};\nstruct Task {{ unsigned char frame[{size}]; unsigned status,value,wakes,polls,scheduled; }};\n");
        out += include_str!("task.cuh");
        out += include_str!("queue.cuh");
        out += include_str!("scheduler.cuh");
        for name in &self.children {
            let i = find(name)?;
            out += &format!("__device__ unsigned child{i}(unsigned char* frame,unsigned& wakes)");
            out += &self.function(batch, i, Function::Child, 1)?;
        }
        out += "__device__ unsigned construct(unsigned char* frame,Input input)";
        out += &self.function(batch, init, Function::Init, *size)?;
        out += "__device__ unsigned resume(unsigned char* frame,unsigned& value,unsigned& wakes)";
        out += &self.function(batch, find(poll)?, Function::Resume, *size)?;
        out += "}\n";
        Ok(out)
    }
}
