# GPUIR

GPUIR is an experimental Rust compiler back end for Windows x64. It uses an NVIDIA GPU to generate x86-64 machine code. **The resulting program runs on the CPU.**

The repository also includes a standalone command-line tool for exploring a small, typed intermediate representation shared by C and Rust. You can try it with Rust and Cargo alone.

## Direct CUDA verification (unreleased)

Run `dual-test.cmd` after installing the pinned toolchain described below. It requires both an RTX 3080 and an RTX 5060 Ti. The runner selects each card by UUID, checks the model and compute capability reported by the CUDA generator, and compares the resulting CPU code with Rust reference implementations. It compares the complete generated COFF objects byte for byte, including relocations and unwind records. It fails if either device is missing or if the objects differ. Each run writes its own logs under `target\dual`.

CUDA now lays out the functions in the text section. A parallel prefix sum computes the 16-byte aligned code offsets and the offsets of long symbol names. The GPU writes the function bodies, padding, function symbols and long names. The [layout test](bench/layout.rs) compares all these bytes with an independent serial implementation for 8,193 functions on each card. It includes names of eight and nine bytes, either side of the COFF inline name limit.

The host runs the Rust front end, lowers MIR and checks the returned layout. Once rustc has resolved the panic symbols and source locations, the same CUDA process generates the COFF headers, relocations and unwind tables. The host supplies the remaining symbol and source data and writes the file. Rebuild the generator and the back end together. The back end requires version 4 of the generator protocol.

The [COFF boundary test](bench/coff.rs) uses synthetic relocation requests on CUDA devices 0 and 1. It checks all 65,534 records at the supported limit and rejects a count of 65,535 and inconsistent cleanup descriptors. With `GPUIR_NATIVE` set to the generator, run `rustc --edition=2021 --test bench/coff.rs -o target/coff-test.exe` followed by `target\coff-test.exe`.

To test another library, build the DLL and CUDA generator, then run these commands in Command Prompt.

```bat
set "GPUIR_NATIVE=%CD%\target\gpuir-native.exe"
set "GPUIR_GPU_ONLY=1"
call gpu-rustc.cmd --edition=2021 --crate-type=rlib -Copt-level=2 -Clto=off -Ccodegen-units=1 -Coverflow-checks=no --out-dir target examples\scalars.rs
set "GPUIR_GPU_ONLY="
```

With `GPUIR_GPU_ONLY=1`, CUDA must emit every function in the library. The back end rejects split builds, standalone object output and LLVM fallback. The host runs rustc, checks types and borrows, lowers MIR and packages the object files. CUDA analyses live values, assigns temporary storage and emits x86-64 instructions and branch fixups. The test driver and the generated code run on the CPU.

The suite checks 105 functions on each card. It covers loops, floating-point comparisons, checked integer arithmetic, selected generic functions, records, tuples and multiple slices, including 8-bit and 16-bit elements. For 128-bit integers, the [wide integer tests](tests/native/wide.rs) cover wrapping addition and subtraction, bitwise operations and a full-width constant. These operations require a single binary expression with no overflow checks remaining in MIR. The [feature tests](tests/native/features.rs) also run with both panic strategies. Generated failure paths transfer control to existing Rust runtime functions. The unwind test checks that the caller drops its guard. The abort test checks the diagnostic and exit status in a separate process.

The [aggregate tests](tests/native/aggregates.rs) pass records, nested tuples, fixed-size arrays and enums by value. The back end uses rustc’s field offsets, including those of generic records whose fields rustc has reordered. It handles explicit unsigned tags and selected two-variant enums where an otherwise invalid field value identifies the empty variant. For instance, the tests distinguish `None`, `Some(false)` and `Some(true)` inside an optional record. This path requires constant array indices and at most four argument registers, including any hidden return pointer. Packed records are rejected.

The [call tests](tests/native/callbacks.rs) exercise recursive calls, function pointers and virtual calls through two implementations of a trait. CUDA emits the calls, stack adjustments and register saves. CUDA writes the corresponding Win64 unwind records to `.pdata` and `.xdata` in parallel across functions. A panic can cross these frames to reach a handler in the caller. The tests include a divide-by-zero panic under 64 levels of recursion. The callback bodies and concrete trait implementations in the driver are compiled by ordinary rustc.

The [guard tests](tests/native/guards.rs) use two CUDA-generated `Drop` implementations. A function can own up to three local guards, each holding a single mutable reference to a `u32` or `u64`. The destructor must reduce to one non-panicking basic block. During unwinding, Windows uses the scope table to invoke the destructors for the guards that are still live. Tests cover failures before, during and after an inner scope, as well as division by zero. With `panic=abort`, the tests check destruction on normal return only.

The [async tests](tests/native/futures.rs) exercise an immediately ready `async fn` and a pinned task that suspends twice. The back end reads rustc's coroutine layout and MIR. CUDA emits the state transitions, calls through the waker and code for dropping a suspended task. The driver counts notifications, cancels at each suspension point and checks that a panic during either notification drops the guard exactly once. The driver and its waker implementation use ordinary rustc.

This path is experimental. It covers selected `Poll<u32>` tasks and a single-boolean child future returning `Poll<()>`. The two-stage example saves one guard across both suspension points. It uses the pinned nightly's opaque type aliases to expose the constructor, polling and cancellation functions for testing. Other layouts, including `Poll<u128>`, can be rejected.

The general instruction path accepts up to four logical arguments, 32 basic blocks and 96 instructions per function. It shares seven temporary slots amongst values with disjoint lifetimes. Some functions exceed these limits even after optimisation. The specialised paths have separate limits.

Rust support remains partial. The suite checks that division by a variable `u128` divisor fails to compile even when fallback is requested. Arbitrary trait implementations, destructors which may panic and other coroutine layouts can also prevent direct generation. Keep overflow checks enabled when required by your program.

## Try the command-line tool

From the project directory in PowerShell, run

```powershell
cargo test --offline --locked
Get-Content examples/formula.c | cargo run --offline -- c ir
Get-Content examples/formula.rs | cargo run --offline -- rust-check cuda
```

The first example prints the instructions for a small arithmetic expression. The second emits a CUDA device function with overflow checks. Neither command requires a GPU.

## Build a Rust library on the GPU

You will need Windows x64, Rustup, the Visual Studio 2022 Build Tools with the x64 C++ tools and Windows SDK, and an NVIDIA GPU with a compatible CUDA Toolkit. The CUDA build script targets `sm_86` and `sm_120`. We tested it with CUDA 13.5. If Visual Studio is installed elsewhere, start an x64 Native Tools command prompt first.

The back end uses [private rustc interfaces](https://doc.rust-lang.org/beta/unstable-book/language-features/rustc-private.html). Use the pinned compiler for both the DLL and its clients. Run the following in a fresh **Command Prompt** at the repository root. Check each command succeeds before continuing.

```bat
set "RUSTUP_HOME=%CD%\target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
rustup toolchain install nightly-2026-12-30 --profile minimal --component rustc-dev,llvm-tools-preview,rustfmt,clippy --no-self-update
call build-backend.cmd
call build-native.cmd
set "GPUIR_NATIVE=%CD%\target\gpuir-native.exe"
call gpu-rustc.cmd --edition=2021 --crate-type=rlib -Copt-level=2 -Clto=off -Ccodegen-units=1 -Coverflow-checks=no --out-dir target examples\kernels.rs
rustc --edition=2021 tests\native\backend.rs --extern kernels=target\libkernels.rlib -o target\check-kernels.exe
target\check-kernels.exe
```

Look for `GPUIR CUDA leaves=5` during compilation and `65536 inputs passed` during the test. This example uses wrapping arithmetic deliberately. Leave overflow checks enabled for code that relies on them. The local toolchain lives under `target`, so `cargo clean` removes it.

### How code generation works

1. rustc checks types and borrows, specialises generic functions and produces optimised MIR.
2. GPUIR examines the control flow on the host. For supported functions it derives an arithmetic expression or a loop recurrence, then sends a batch of instruction selection requests to CUDA.
3. The GPU generates Win64 instructions. The host packages them in COFF objects and rustc builds the library.

The direct path supports selected unsigned arithmetic, sums over a range, conditional updates of two variables and certain `Option<u32>` and `Result<u32, u32>` returns. It can combine successive updates to the same exclusive reference. Set `GPUIR_COMPOSE=0` to disable that optimisation. Direct generation currently applies to ordinary `rlib` builds.

### Other compilation paths

The five functions above can be compiled without an external C compiler on the GPU. The wider test suite requires a **separate Win64-capable build of gpucc**, which is not bundled. Set `GPUCC` to the absolute path of a trusted executable or place it at `..\gpucc\build-win\gpucc.exe` relative to this repository.

| Command | What it checks |
| --- | --- |
| `backend-test.cmd` | Loops, references, cross-crate linking, borrow errors and rejection of unsupported types |
| `feature-test.cmd` | Generics, slices, tuples, structures, checked arithmetic and panic handling |
| `split-test.cmd` | A mixed executable, virtual calls, async cancellation, cleanup and field offsets |
| `native-test.cmd` | Direct CUDA generation, comparison with LLVM and a second set of recurrence tests |
| `native.cmd` | Four functions from the standalone tool, compiled through gpucc |
| `smoke.cmd` | CUDA device execution against a C reference in an x64 developer prompt |

For functions outside the direct path, the host can emit C and pass it to gpucc. This route supports selected integer widths, slice indexing, structure fields, conditional branches and calls within a crate. Strict mode rejects unsupported input. Some Rust calling conventions and panic paths still require an LLVM-compiled adapter. The compiler reports when it uses one. A panic originates in the adapter, so its source location and backtrace may differ.

For a mixed executable, build the DLL first, then run

```bat
call gpu-split.cmd --edition=2021 -Copt-level=2 -Coverflow-checks=no examples\split.rs -o target\split.exe
target\split.exe
```

Split mode selects local free functions whose names begin with `gpu_` and which survive optimisation. It sends them to gpucc and leaves the rest to LLVM. An unsupported selected function stops the build. The [example](examples/split.rs) uses a non-unwinding virtual method with the signature `extern "C" fn(&self, u32) -> u32`. Use a single code generation unit without incremental compilation or LTO.

For Cargo, `cargo-hybrid.cmd` allows an entire unsupported crate to fall back to LLVM. It reports the reason on standard error. Use a fresh target directory when changing the DLL or compilation mode. The wrapper assumes a project path without spaces.

```bat
call cargo-hybrid.cmd run --release --offline --locked --manifest-path tests\mixed\Cargo.toml --target-dir target\mixed
```

## Performance on the example workload

On a Ryzen 5 5500F, the median time for one million calls each to `mix` and `combined` was **19.28 ms** for code generated on an RTX 5060 Ti and **21.11 ms** for LLVM. With update composition disabled, GPUIR took **23.89 ms**. These figures measure CPU execution. Compilation and process start-up are excluded.

The [harness](bench/native.rs) rotates the running order, warms up each process and checks the results. We used 24 samples per configuration with optimisation level 2, one code generation unit and LTO disabled. All 72 checksums agreed. GPUIR combines the effects of two calls in this example, even though the individual entry points remain available. The results depend on that optimisation and do not establish a general advantage over LLVM.

See the [workload](bench/runtime.rs), [input functions](examples/kernels.rs) and [raw measurements](bench/results/v0.6.0.csv). Run `native-test.cmd` to reproduce the comparison on one or two GPUs. Each run has its own directory under `target\bench06`. The older `benchmark.cmd` measures compilation through gpucc with direct generation disabled and requires two GPUs.

## Standalone IR reference

The CLI reads one function from standard input. Choose `c`, `rust-wrap`, `rust-check` or `mir` as the input language and `ir`, `c` or `cuda` as the output. To compile several functions together, use the following in Command Prompt.

```bat
cargo build --offline
rustc --crate-type lib -C overflow-checks=no --emit mir examples\choose.rs -o target\choose.mir
target\debug\gpuir batch mir target\choose.mir c examples\formula.c > target\pair.c
```

A batch accepts 1–128 language and file pairs. It validates every input before emitting C. Symbols follow the input order, starting at `gpuir_0`. The single-function symbol is `gpuir`. A call to `int gpuir_0(unsigned a, unsigned b, unsigned *out)` returns 1 on success. Checked arithmetic returns 0 on failure and leaves the writable output unchanged.

The source readers accept the signatures in [examples](examples), two unsigned 32-bit arguments, decimal constants, parentheses, addition, subtraction and multiplication. A single conditional may compare the arguments using equality or unsigned less-than. The textual MIR reader accepts a limited subset of rustc output. Its format is compiler-dependent. The input limit is 65,536 bytes, expression depth is limited to 64 and each block may contain up to 1,024 instructions.

The first two value identifiers denote the arguments. Instruction `i` defines value `i + 2`. Each operand refers to an earlier value, except the immediate in a constant instruction. Wrapping arithmetic is modulo 2³². Checked evaluation retains the first failure. The printed IR is intended for inspection and may change.

## Limitations

GPUIR does not yet implement the full Rust language on the GPU. General enum layouts, arbitrary trait calls, general asynchronous code and unrestricted drop glue remain outside the direct path. The older graph path limits each function to 4,096 locals and 4,096 basic blocks. The standalone reader has a smaller scope and does not perform Rust borrow checking. Use the pinned rustc back end for Rust programs.
