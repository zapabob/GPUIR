![Hakua, the silver-haired, cat-eared mascot from Strata, holding a glowing processor above her palm. GPUIR — Rust code generation on CUDA.](docs/assets/hakua-gpuir.png)

# GPUIR

**GPUIR is an experimental Rust compiler back end for Windows x64.** It compiles batches of Rust functions on an NVIDIA GPU and emits Windows x64 COFF objects with relocations and unwind metadata that link directly into standard Rust binaries. A restricted subset of Rust futures can also run directly on CUDA.

[Download v0.10.0](https://github.com/zapabob/GPUIR/releases/tag/v0.10.0) · [New in 0.10.0](#new-in-0100) · [Build a library](#build-a-library) · [Try Strata](#try-strata) · [Technical guide](docs/guide.md)

## What runs on the GPU

| Stage | Where it runs |
| --- | --- |
| Parsing, type & borrow checking, monomorphisation, MIR generation | `rustc` on the CPU |
| Layout inspection and batching | GPUIR on the CPU |
| Wide-stream validation & MIR block-target resolution (`prepare_wide`) | CUDA on the GPU |
| x86-64 instruction selection & register / spill allocation | CUDA on the GPU |
| Function sizing, symbol packing & Win64 unwind offset scans | CUDA on the GPU |
| COFF header, relocation & unwind table generation | CUDA on the GPU |
| Panic symbol / source-location lookup & archive writing | `rustc` / host |

**Rust support is partial and full GPU compilation remains in progress.** In strict mode (`GPUIR_GPU_ONLY=1`), any unsupported function stops the build without silently falling back. In split mode (`GPUIR_SPLIT=native`), CUDA compiles the functions you select and LLVM compiles the rest. See the [technical guide](docs/guide.md#limits-of-direct-generation) for exact boundaries.

## New in 0.10.0

- **Owned vectors, strings and growth.** Move, construct and drop `Vec<T>` and `String` buffers using Rust's `Global` allocator, including `Vec::with_capacity`, `push_mut`, loops, branches, aggregates, floating-point values, zero-sized types and Win64 unwind cleanup across multiple owned pushes and control-flow joins.
- **Custom destructors.** Lower `Drop` implementations with looping/branching control flow, scalar fields, multiple mutable references, validated local element destructors and transitive local function calls. Destructors that can panic or make indirect calls along their call graph are rejected.
- **128-bit and narrow integer codegen.** Support `u8`/`i8`/`u16`/`i16` casts, bit operations, arithmetic and overflow checks; saturating `add`/`sub`/`mul` across ten integer types; and checked/saturating arithmetic, rotations, byte swaps, bit reversals, zero counts and population counts on `u128` and `i128` (baseline x86-64 instructions only, no optional POPCNT/LZCNT/TZCNT required).
- **Larger functions and GPU-side pipeline passes.** Expand limits to **128 blocks, 512 instructions, 64 locals, 48 panic sites and 32 KiB per function** with register spilling and Win64 large-frame unwind records. Move function sizing/relocation packing, Win64 unwind offset scans and COFF request validation, and wide MIR block-target resolution (`prepare_wide`) onto CUDA.
- **Strata two-function path.** Emit static string literals (up to 512 bytes) behind RIP-relative addresses so `bench/strata_geometry.rs` compiles both `scalar_bytes` and `ggml_type_geometry` on CUDA.

## Verified on both GPUs (v0.10.0)

Tested on **RTX 3080 (`sm_86`)** and **RTX 5060 Ti (`sm_120`)** with pinned `nightly-2026-12-30` and CUDA Toolkit 13.5:

| Check | Result per GPU |
| --- | --- |
| Dual-device regression suite (`bench/dual.rs`) | **558 distinct functions** across 37 crates (39 groups including `-Cpanic=abort` variants), **10 unsupported crates rejected** |
| Object parity | **39 / 39 COFF objects** byte-identical across `sm_86` and `sm_120` |
| Object layout (`bench/layout.rs`) | **8,193 functions and symbols** matched serial reference |
| Wide-stream & MIR-block boundary suite (`tests/native/wide_slots.rs`) | Passed (512-block `BlockScan`, 48/49 panic sites, 63-arg type table, 4 KiB / 32 KiB limits, legacy parity and negative tests) |
| Strata isolated two-function runner (`bench/strata_geometry.rs`) | 2 GPU-generated functions, 13 tests and protocol 1 passed |
| Standalone Cargo crate (`cargo test --locked --offline`) | 9 / 9 passed in debug and release |

The function count counts each function once even when tested under both unwind and abort panic strategies.

## Build a library

Requirements: Windows x64, Rustup, Visual Studio 2022 Build Tools (C++ x64 tools and Windows SDK), CUDA Toolkit 13.5 and an NVIDIA GPU (`sm_86` or `sm_120` in the supplied scripts).

Open **Command Prompt** at the repository root (or an x64 Native Tools prompt if Visual Studio is installed in a custom location). The source archive contains neither the toolchain nor prebuilt binaries.

```bat
set "RUSTUP_HOME=%CD%\target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
rustup toolchain install nightly-2026-12-30 --profile minimal --component rustc-dev,llvm-tools-preview,rustfmt,clippy --no-self-update
call build-backend.cmd
call build-native.cmd
set "GPUIR_NATIVE=%CD%\target\gpuir-native.exe"
set "GPUIR_GPU_ONLY=1"
call gpu-rustc.cmd --edition=2021 --crate-type=rlib -Copt-level=2 -Clto=off -Ccodegen-units=1 -Coverflow-checks=no --out-dir target examples\kernels.rs
rustc --edition=2021 tests\native\backend.rs --extern kernels=target\libkernels.rlib -o target\check-kernels.exe
target\check-kernels.exe
```

Look for `GPUIR CUDA leaves=5` from the compiler and `65536 inputs passed` from the test. Rebuild `rustc_codegen_gpuir.dll` and `gpuir-native.exe` together whenever updating revisions or the pinned nightly toolchain, because GPUIR uses private `rustc` interfaces and versioned wire formats.

The local Rustup installation lives under `target`, so `cargo clean` removes it. Open a fresh prompt before running the tests below to clear strict-mode variables.

## Try Strata

The [Strata runner](bench/strata.rs) builds the GGUF preflight helper from a [pinned Strata revision](https://github.com/zapabob/Strata/tree/4b6a340d757d344969846df129b417b51636f44d/terminal/crates/strata-gguf-preflight) without modifying your checkout. You need both test cards, Git, a local clone containing that revision and an existing NVMe directory without spaces.

```bat
set STRATA_REPO=C:\src\Strata
set GPUIR_NVME_DIR=D:\GPUIR-temp
strata-test.cmd
```

CUDA compiles `scalar_bytes` and LLVM compiles the rest; the runner checks 65,537 inputs against an LLVM reference, runs the helper's tests and compares protocol 1 output. To test the two-function development build (`scalar_bytes` and `ggml_type_geometry`), run `bench/strata_geometry.rs` as documented in the [technical guide](docs/guide.md#test-the-two-function-development-build). Both cover the GGUF helper only — the desktop app and inference engine have separate builds.

## Check both GPUs

| Command | What it checks |
| --- | --- |
| `dual-test.cmd` | Full dual-GPU codegen, execution, COFF parity, rejection tests and `wide_slots` boundary checks |
| `device-test.cmd` | [CUDA polling and scheduling](docs/guide.md#run-a-batch-of-futures-on-cuda) against a Rust reference |
| `peer-test.cmd nvme` | [Two-way NVMe transfer](docs/guide.md#share-work-between-two-different-gpus) of suspended tasks between two different GPUs |
| `strata-test.cmd` | Mixed CUDA and LLVM build of the Strata GGUF preflight helper |

Set `GPUIR_NVME_DIR` to an existing local NVMe directory for the transfer and Strata tests. The two cards tested here report no direct CUDA peer access; the NVMe path uses a 64 KiB host buffer and requires no graphics SLI.

## Known limitations

- No full GPU front end yet (`rustc` remains on the CPU for parsing, type/borrow checking, traits, monomorphisation and MIR).
- Direct generation enforces hard per-function bounds (128 scalar blocks, 512 instructions, 64 locals, 48 panic sites, 32 KiB machine code, 512-byte embedded literals).
- Arbitrary user assertions, panicking or indirect-calling element destructors, reference-counted element drops and general ABI/MIR patterns outside the documented subsets are rejected in strict mode.
- No general v0.10.0 runtime speed benchmark against LLVM is published here. The [v0.6.0 CSV](bench/results/v0.6.0.csv) covers a specific combined-update workload only.

## Explore further

- [Technical guide](docs/guide.md) — wire protocol details, wide/narrow arithmetic, ownership/unwind rules, CUDA futures and Strata export instructions.
- [Inspect the shared C and Rust IR](docs/guide.md#explore-the-ir) with `cargo test --offline --locked`.
- [Other compilation modes](docs/guide.md#other-compilation-modes) — hybrid `gpucc` and Cargo fallback workflows.
