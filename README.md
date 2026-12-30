![Hakua, the silver-haired, cat-eared mascot from Strata, holding a glowing processor above her palm. GPUIR — Rust code generation on CUDA.](docs/assets/hakua-gpuir.png)

# GPUIR

**GPUIR is an experimental Rust compiler back end for Windows x64.** It batches functions on an NVIDIA GPU and produces a Rust library that runs on the CPU. You can also run a restricted set of Rust futures directly on CUDA.

[Download v0.9.0](https://github.com/zapabob/GPUIR/releases/tag/v0.9.0) · [Build a library](#build-a-library) · [Try Strata](#try-strata) · [Technical guide](docs/guide.md)

## What the GPU compiles

Rustc checks types and borrows, specialises generic functions and produces optimised MIR on the CPU. GPUIR reads the layouts and control flow. CUDA then selects x86-64 instructions, allocates temporary storage and builds COFF objects with relocations and Windows unwind records.

**Rust support is partial.** In strict mode an unsupported function stops the build. In split mode you choose which functions CUDA must compile, and LLVM handles the rest. The [technical guide](docs/guide.md#limits-of-direct-generation) lists the limits of each path.

## New in 0.9.0

- **Error handling.** Follow a multi-field error through two uses of `?` in [faults.rs](examples/faults.rs). The generated code copies only the active variant, including nested values such as `Result<Option<Flagged>, Fault>`.
- **Trait calls.** [conversions.rs](examples/conversions.rs) shows a user-defined `From` conversion, an overloaded `+` operator and two implementations of a generic trait bound.
- **Selective compilation.** Build a function inside an existing Rust crate without extracting it into a separate library. The [Strata example](#try-strata) uses the original source files.

## Build a library

You need Windows x64, Rustup, Visual Studio 2022 Build Tools with the C++ x64 tools and Windows SDK, and an NVIDIA GPU. The supplied scripts target the RTX 3080 (`sm_86`) and RTX 5060 Ti (`sm_120`). We tested CUDA Toolkit 13.5.

Open **Command Prompt** at the repository root. If Visual Studio is in a custom location, use its x64 Native Tools prompt. The source archive includes neither the compiler toolchain nor prebuilt binaries.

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

Look for `GPUIR CUDA leaves=5` in the compiler output and `65536 inputs passed` from the test. The [five functions](examples/kernels.rs) use wrapping arithmetic. Keep overflow checks enabled in code that relies on them.

GPUIR uses private rustc interfaces. Rebuild the DLL and CUDA generator together when changing versions. The local Rustup installation lives under `target`, so `cargo clean` removes it. Open a fresh prompt for the following tests to clear the strict-mode settings.

## Try Strata

The [Strata runner](bench/strata.rs) builds the GGUF preflight tool from a [pinned Strata revision](https://github.com/zapabob/Strata/tree/4b6a340d757d344969846df129b417b51636f44d/terminal/crates/strata-gguf-preflight). It reads the files from Git and leaves your checkout untouched. You need both test cards, Git, a local clone containing that revision and an existing NVMe directory without spaces. Adjust these paths to suit your machine.

```bat
set STRATA_REPO=C:\src\Strata
set GPUIR_NVME_DIR=D:\GPUIR-temp
strata-test.cmd
```

CUDA generates the x86-64 code for `scalar_bytes`. LLVM compiles the remaining functions. The runner compares 65,537 inputs with an LLVM reference, runs the helper’s eleven tests and checks the protocol 1 response. This covers the GGUF helper only. See [build details and output paths](docs/guide.md#strata-build-details).

## Check both GPUs

The [dual-device suite](bench/dual.rs) selects each GPU by UUID and checks the device reported by CUDA. In v0.9.0, each card passed **197 distinct functions** and rejected six unsupported crates. All **17 COFF objects** matched byte for byte across the two cards. The function count includes each function once even when tested under both panic strategies.

| Command | What it checks |
| --- | --- |
| `dual-test.cmd` | Direct code generation, cross-crate execution, object comparison and rejection tests |
| `device-test.cmd` | [CUDA polling and scheduling](docs/guide.md#run-a-batch-of-futures-on-cuda) against a Rust reference |
| `peer-test.cmd nvme` | [Two-way transfer](docs/guide.md#share-work-between-two-different-gpus) of suspended tasks between different GPUs |
| `strata-test.cmd` | A mixed CUDA and LLVM build of the Strata GGUF helper |

Set `GPUIR_NVME_DIR` to an existing local NVMe directory for the transfer test. The two cards tested here reported no direct CUDA peer access. The NVMe path uses a 64 KiB host buffer and requires no graphics SLI.

## Explore further

- [Inspect the shared C and Rust IR](docs/guide.md#explore-the-ir) with Rust and Cargo alone.
- [Choose a compilation mode](docs/guide.md#other-compilation-modes) for existing projects.
- [Read the benchmark methodology](docs/guide.md#performance-measurements). The published timings cover a particular v0.6.0 workload. We have no general speed comparison with LLVM for v0.9.0.
