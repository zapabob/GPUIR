# GPUIR technical guide

[Back to the project](../README.md) · [Build the compiler](../README.md#build-a-library) · [Run the tests](../README.md#check-both-gpus)

Run all commands from the repository root. Use the pinned nightly for back-end experiments.

## What runs where

| Stage | Work |
| --- | --- |
| rustc on the CPU | Checks types and borrows, specialises generic functions and produces optimised MIR. |
| GPUIR on the CPU | Reads layouts and control flow, then groups supported functions into a batch. |
| CUDA on the GPU | Selects x86-64 instructions and assigns temporary storage. For packed output, CUDA checks function sizes and site counts, then uses a parallel prefix scan to assign offsets for code, long names and per-function records. It writes the code, symbols, sizes and relocation sites into one buffer. |
| CPU and GPU | rustc resolves panic symbols and source locations. CUDA checks relocation requests, computes handler and scope offsets and generates the COFF headers, relocations and Win64 unwind tables. The host checks the layout and writes the object file. |

Build the Rust back end and CUDA generator from the same revision. The back end sets bit 31 of the second-phase frame count to send three words per frame (symbol, end offset and flagged scope count). The generator computes two offsets per frame with a parallel prefix scan. It also accepts the earlier five-word format and checks its supplied offsets. Older generators cannot read compact requests.

## Integer bit operations

The scalar path recognises rustc intrinsics for left and right rotation, byte swapping, bit reversal, population count and leading and trailing zero counts on 8-, 16-, 32- and 64-bit integers. CUDA emits baseline x86-64 instructions. The generated code clears unused bits in narrow arguments, handles zero explicitly for bit scans and uses a fixed number of shifts for population count and bit reversal. It requires no optional POPCNT, LZCNT or TZCNT instructions.

The [examples](../examples/bits.rs) include a loop that feeds one operation into the next. The [differential tests](../tests/native/bits.rs) cover every signed and unsigned byte and 16-bit value, including widening after reversal and truncation before rotation. For 32- and 64-bit integers they compare 65,536 inputs with Rust's integer methods, including zero, single-bit values, their complements and rotation counts beyond the word width.

For `i128` and `u128`, CUDA selects a pair of 64-bit shifts for each rotation. Bit six of the count determines whether the two halves exchange places. Bit scans inspect the other half when the first is empty and return 128 for zero. The [wide examples](../examples/wide_bits.rs) and [tests](../tests/native/wide_bits.rs) cover both rotation directions, byte swapping, bit reversal, population counts, zero counts and combinations of these operations.

## Narrow integer arithmetic

For `u8`, `i8`, `u16` and `i16`, CUDA generates byte or word instructions to test overflow on addition, subtraction and multiplication. It widens operands before division and remainder, preserving the original sign. Rust's MIR checks for a zero divisor and signed division overflow before the generated division runs. Shift counts wrap at the operand width when overflow checks are off.

The [narrow arithmetic library](../examples/narrow.rs) is built with overflow checks enabled in the dual-device suite. Its [caller](../tests/native/narrow.rs) tests every pair of byte values and every 16-bit first operand with a varying second operand. It also compares caught panics and successful arithmetic with Rust's checked operations at the boundaries.

## Saturating arithmetic

For signed and unsigned 8-, 16-, 32- and 64-bit integers, including Win64 `usize` and `isize`, CUDA emits an addition or subtraction followed by a conditional move. Signed overflow selects the lower or upper bound according to the sign of the left operand. Unsigned addition clamps to the maximum and unsigned subtraction to zero. For multiplication the pinned rustc emits a checked product and a branch, which GPUIR lowers using the ordinary overflow instructions.

The [saturating examples](../examples/saturating.rs) include chained operations. The [tests](../tests/native/saturating.rs) compare all byte pairs and a sample of wider pairs with Rust's integer methods, plus 100 boundary pairs per type.

For `u128` and `i128`, the wide instruction stream propagates the carry or borrow into the high word before testing overflow. The multiplication check works on absolute values and tests the cross product and the carry from the low product. A magnitude of 2¹²⁷ fits in a signed result only when the result is negative.

The [wide checked library](../examples/wide_checked.rs) exercises saturation, chained operations, multiplication flags and ordinary arithmetic with overflow checks enabled. Its [caller](../tests/native/wide_checked.rs) compares values with Rust's integer methods and verifies that overflowing operations unwind into the caller.

## Rust results and error handling

The back end accepts `Option<T>` and `Result<T, E>` arguments and return values with 32-bit and 64-bit integer payloads. For `Result<u64, i32>` and `Result<u32, i64>`, the pinned compiler passes a pointer. GPUIR uses rustc’s field offsets and reads only the active variant. Equal-width payloads use a register pair or the corresponding stack slots.

The [scalar tests](../tests/native/scalars.rs) cover pattern matching, propagation of the first error with `?`, signed error widening from `i32` to `i64` and a mixed-width argument in the seventh ABI slot.

The [conversion examples](../examples/conversions.rs) use local implementations of `From` and `Add`, an inherent method and two implementations of a generic function’s trait bound. GPUIR resolves each static call to its concrete implementation. The [tests](../tests/native/conversions.rs) check inlined and separately compiled conversions, including a panic caught by the caller. This path accepts `#[repr(transparent)]` wrappers with a single 32-bit or 64-bit integer field and no destructor. Multi-field errors and 128-bit payloads remain outside this path.

The [compound error examples](../examples/faults.rs) pass records with an offset and an error code through `?`. They include an inlined `From` conversion between two record layouts and a nested `Result<Option<Flagged>, Fault>`. The aggregate back end copies only the fields of the active variant. It preserves the shared storage when `None` is encoded in a Boolean field. The [tests](../tests/native/faults.rs) check all three outcomes of the nested result and which error survives two successive uses of `?`.

The [borrowed string and slice examples](../examples/literals.rs) pass and return a pointer and a 64-bit length using the pinned Rust ABI. On this path each pair uses two of the four incoming argument slots. An empty string has a valid pointer and a length of zero. For `Option<&str>` and `Option<&[T]>`, the null pointer denotes `None`. The back end uses rustc's layout to identify the pointer and avoids reading the inactive length. The [tests](../tests/native/literals.rs) check that borrowed data retains its address, changes made through a returned mutable slice reach the original array, and a slice of zero-sized elements can carry a length greater than 2³².

The length of a string counts UTF-8 bytes. For a slice, it counts elements. Taking `str::as_bytes` preserves both words. The 512-byte literal limit applies to embedded data. Callers may pass longer borrowed strings. These operations do not allocate an owned `String` or `Vec`.

### Moving owned strings and vectors

The [owned buffer examples](../examples/owned.rs) construct empty strings and vectors and transfer existing buffers. They cover `String::into_bytes`, length queries, `mem::take`, `mem::replace`, tuple reordering, `Option<String>` and `Result<Vec<u64>, String>`. CUDA generates the host instructions that move the buffer descriptor. The allocation and its contents stay in the caller's address space.

For `Vec::new` and `String::new`, the backend reads the empty buffer constant from rustc. It preserves the alignment of the dangling pointer and accepts only two complete integer words without relocations. After `mem::take`, the caller can reuse the empty value whilst retaining ownership of the original allocation.

This path checks the pinned compiler's 24-byte vector layout and requires a zero-sized allocator. It moves the two words of internal buffer state together, without depending on their order. The length comes from rustc's field offset. The [caller tests](../tests/native/owned.rs) compare addresses, lengths and capacities, mutate returned buffers and track reference counts across destruction.

The [capacity examples](../examples/capacity.rs) return a fresh `Vec<T>` from `Vec::with_capacity` with a constant or a `usize` argument. This requires the pinned compiler's two-block construction and Rust's `Global` allocator. CUDA emits Win64 code that checks the byte count before multiplication, skips allocation for zero capacity and calls the host programme's Rust allocator. An excessive capacity panics. A null allocation invokes Rust's allocation error handler.

The [buffer release examples](../examples/release_buffers.rs) drop strings and vectors, including `Vec<String>`, `Vec<Vec<u64>>` and `Vec<Vec<String>>`. Each vector must use Rust's `Global` allocator. The generated loop visits initialised elements in order, releases their buffers and then releases the enclosing allocation. The loop uses the length to count elements and the capacity to calculate the allocation size. Empty vectors with reserved capacity still own memory.

Nested buffers may end in plain elements or [local types with a supported Drop implementation](../examples/drop_items.rs). For the latter, the generated loop passes the address of each initialised element to its destructor in index order. The buffer remains allocated until the loop finishes. This also applies when a capacity panic unwinds through an owner of such a buffer.

The supported element is an unpacked local struct with one or more `&mut u32` or `&mut u64` fields. It may also hold read-only `u32`, `u64`, `i32` and `i64` fields. The compiler uses rustc's physical offsets for each field and tracks each reference independently. Stack guards still fit in one pointer. The [caller](../tests/native/drop_items.rs) checks empty allocations, spare capacity, nested vectors and a caught capacity panic.

The [multiple-reference examples](../examples/drop_refs.rs) update two counters and combine three mutable references of different widths in a loop. The CUDA register allocator keeps each pointer live through its last load or store. The [caller](../tests/native/drop_refs.rs) checks the resulting values on normal return and during unwinding. Rebuild the native generator and the Rust back end together for this operand format.

The [control-flow examples](../examples/drop_flow.rs) use a loop, a conditional update and a multiway match inside `Drop`. The [tests](../tests/native/drop_flow.rs) also exercise a Rust `fn()` callback that returns normally or unwinds through a guard.

The [destructor call examples](../examples/drop_calls.rs) pass mutable references and integers to local Rust functions. The compiler checks the specialised MIR of each reachable helper before generating a direct call. Each function must be available in the compilation unit and use supported operations, jumps, switches, direct calls and returns. An assertion, indirect call or cleanup block anywhere along this chain disqualifies the destructor. The [negative test](../tests/native/unsupported_drop_call.rs) places a division by a variable two calls below `Drop`. [Panicking element destructors](../tests/native/unsupported_item_drop.rs) and [reference-counted elements](../tests/native/unsupported_owned.rs) remain unsupported.

The [growth examples](../examples/growth.rs) append integers, floating-point values, arrays, tuples and records to borrowed vectors. For an aggregate, the generated stores follow rustc’s field offsets and leave padding untouched. The back end lowers each supported `push_mut` call in the MIR control flow. A function can append twice, choose between two vectors or append in a loop and return the final length. Each call reads the current pointer and capacity, so the next iteration sees any reallocation. CUDA emits Win64 code for the write, the growth path and any exported `RawVec::grow_one` helper. The host Rust allocator runs only when the vector is full.

The [caller](../tests/native/growth.rs) checks contents, capacity, pointer stability and failed reallocation. The receiver must be a direct mutable vector argument using `Global`. The tests compare floating-point bit patterns, including NaNs and signed zero, and check capacity growth for 2,048-byte aligned elements.

The [owned push examples](../examples/push_owned.rs) move a `String` or a `Vec<u64>` into a vector without copying its allocation. This path accepts a unit-returning function with a mutable vector followed by up to three owned buffers. If growth unwinds, a Win64 termination handler releases the pending value first, then follows the order of the remaining drops in MIR. The compiler must be able to generate each complete drop sequence. A vector containing supported guard elements can move as a whole. Pushing an individual guard or enum payload remains unsupported.

The [allocator test](../tests/native/push_owned.rs) checks pointer identity and deallocation. To trigger a real capacity panic without fabricating an invalid allocation, it pushes into a full `Vec<()>` while a separate `String` or `Vec<String>` is live. This exercises the same handler mechanism with a local cleanup edge.

The [multiple-owner test](../tests/native/push_many.rs) checks five deallocations in order after two successful pushes, a panic on the first push and a panic on the second. It also checks transfers from the second and fourth arguments as the destination grows.

The [chained examples](../examples/push_chain.rs) move two strings or three vectors in succession. The compiler follows moves through temporary variables and clears the saved pointers for owners that have already moved or been destroyed. The [caller](../tests/native/push_chain.rs) triggers capacity overflow at each of three calls with explicit drops between them.

The [branch examples](../examples/push_branch.rs) choose a string or release a buffer according to the vector's length at run time. Where paths meet at a push, generated code checks the live drop flags before saving pointers for the termination handler. The [allocator test](../tests/native/push_branch.rs) checks the order of deallocation on each path, including overflow before and after an explicit drop.

This analysis tracks up to 512 distinct combinations of MIR block, move origins and known flags. One reachable push must account for every owned argument. Each other drop sequence must fit that sequence of buffer types in order. If two sets of saved pointers cannot be distinguished by initialised flags, compilation of this path fails. The [negative test](../tests/native/unsupported_push_flags.rs) keeps a vector of reference-counted values live on one branch, which requires unsupported drop glue.

The [zero-sized examples](../examples/zero_size.rs) construct and extend vectors of unit values and a marker aligned to 128 bytes. Rust reports a capacity of `usize::MAX` for either type. A push increments the logical length without allocating storage. At the limit, the generated code raises a capacity overflow before changing the length. The [test](../tests/native/zero_size.rs) checks allocator calls, alignment and the state after unwinding.

## Limits of direct generation

- The development back end accepts up to four logical arguments, 128 basic blocks and 512 instructions per function on the general path. Each function can produce up to 32,768 bytes of machine code. CUDA reuses the initial 4 KiB of output space for liveness analysis. If any functions exceed 4 KiB, the GPU totals their lengths and emits only those functions again into a separate allocation of exactly that size. This adds a size check on the host and an extra kernel launch for batches with large functions. The allocator reuses seven registers for temporaries with disjoint lifetimes. When they fill up, it reserves a 536-byte Win64 stack frame with room for 52 further eight-byte values. The [spill tests](../tests/native/spills.rs) check calls, division panics and guard destruction during unwinding. Specialised paths have their own limits. The v0.9.0 release accepts 32 blocks and 96 instructions.
- The aggregate path requires constant array indices and at most four argument registers, including any hidden return pointer. It rejects packed records. The block limit includes branches introduced to copy enum variants. The [execution tests](../tests/native/arms.rs) cover a 32-variant enum and a 41-way match. The [protocol tests](../bench/scalar_limits.rs) check jump displacements, missing and duplicate labels, and rejection of oversized batches before any output is written.
- [Wide arithmetic](../tests/native/wide.rs) supports wrapping addition, subtraction and multiplication, bitwise operations, negation, shifts and comparisons on `u128` and `i128` values. The [examples](../examples/wide.rs) include a loop with a conditional update, a multiway `match` and a division guarded by `if b == 0`.
- A function with a 128-bit argument, result or intermediate may combine signed and unsigned integers of different widths. The [examples](../examples/wide.rs) include a signed 32-bit argument followed by a 128-bit argument, a product widened from two smaller arguments and a comparison returning `bool`. The generator truncates each intermediate to its Rust width before extending it for the next operation. For example, `-1i8 as u128` yields `u128::MAX`, whereas `-1i8 as u8 as u128` yields 255.
- The wide integer path accepts up to 63 integer or Boolean arguments under the pinned Rust ABI. A 128-bit value can straddle the last argument register and the first stack slot. For signatures with three or more arguments, the generator saves the register arguments in the Win64 home space and reads unmodified arguments directly from the incoming area. The [examples](../examples/wide.rs) cover a split pair, a loop that updates stack arguments and a function that returns its 63rd argument.
- The [CUDA allocator](../backend/wide_sequence.cuh) follows both successors of a branch and repeats its analysis until the live values at every loop entry are stable. On the wire, the Rust back end sets bit 31 of the wide ABI word and of the first instruction of each MIR block; [`prepare_wide`](../backend/wide_blocks.cuh) validates all wide instructions, types and panic-site counts on the GPU and resolves block-indexed branch targets with a block-wide prefix scan before code generation, while continuing to validate legacy instruction-indexed streams. The development back end accepts up to 512 instructions including branches and checks, 48 panic sites, 64 MIR locals including arguments and the result, and 32,768 bytes of machine code. The [loop example](../examples/wide_flow.rs) carries a 128-bit value through a match with 50 explicit arms. The [boundary tests](../tests/native/wide_slots.rs) verify every jump in a 512-instruction stream, marked MIR block resolution and rejection rules, and the panic site limit independently. They also exercise both sides of the 4 KiB and 32 KiB boundaries. The first seven pairs of 64-bit words fit in a 120-byte frame. If more pairs overlap, the development back end uses a 1,032-byte frame with space for 64 pairs and a separate word for the sign of a division result. The [mixed-width tests](../tests/native/spills.rs) exercise both register and stack arguments and catch signed division failures. At 63 arguments there is no room for additional MIR temporaries. The generator rejects truncated signatures, invalid type codes, invalid branch targets and reads of uninitialised values.
- Expressions may combine division and remainder with other operations, as in `(a / b).wrapping_mul(a % b)`. The [Win64 division loop](../backend/wide_div.cuh) rounds the signed quotient towards zero. The remainder takes the dividend's sign. The back end preserves the order and source locations of Rust's checks for zero divisors and signed overflow. A check shared by several operations runs once. Arbitrary user assertions remain unsupported on this path.

## Run a batch of futures on CUDA

After installing the pinned toolchain, run `device-test.cmd` in Command Prompt on a machine with both test cards. This optional path generates a CUDA header alongside the Win64 library. The [example](../examples/device_future.rs) takes two owned integers and performs arithmetic between zero, one or two suspension points.

The [runner](../bench/device.rs) compiles the header with nvcc. Each task keeps its frame in device memory between launches. A single CUDA thread at a time has exclusive access to the frame. The runner checks 65,539 tasks on each card against a [reference executor](../tests/native/device_future.rs) built with ordinary rustc. It compares the result, task state, wake count, poll count and outstanding notification after each of five rounds. It also checks the Win64 library against the same trace. Logs and generated code are under `target\device` by default. Set `GPUIR_NVME_DIR` to an existing absolute directory on an NVMe drive to put these files and the reference traces there. The runner compares the two files in chunks.

The [CUDA driver](../bench/device.cu) starts each batch with `gpuir::start`. Choose how to continue it.

- `gpuir::step` polls every pending task once per launch.
- `gpuir::drive` polls new tasks and those with a notification. A child that calls `cx.waker().wake_by_ref()` schedules its own task on the device. Repeated notifications count separately but request a single further poll. The per-task poll budget limits work in one launch. If the budget runs out, the task retains its notification.
- `gpuir::dispatch` consumes a queue of task indices. A completed or cancelled task can send an event to another task. Tasks that wake themselves also enter the next queue. Repeated posts reserve one entry per task, with cancellation taking precedence.

The example's first child wakes its parent twice. The second waits for the driver to set a byte in a notification mask. A cancellation mask takes precedence over either event. The masks must remain stable throughout the launch. The tests cover manual polling, budgets of one and four, and a launch with a zero budget.

### Deliver events between tasks

The [queue implementation](../backend/queue.cuh) uses two disjoint buffers. Allocate and zero `1 + 2 * task_count` unsigned words for each queue. Set each queue's capacity to the number of tasks. Use `seed` to schedule the first round. Supply one optional completion route per task as an array of `Event` records, or pass a null pointer to disable routing. Each record names a destination task and carries `Wake`, `Cancel` or both. A zero mask disables that route.

Call `dispatch` once per round and swap the queues. The host can submit several rounds without reading back the queue length. Device code may post events to the next queue from multiple streams. Order producers after the queue has been cleared and before its next consumer using CUDA events. Never write to the queue being consumed.

The linked-task test runs six rounds on each card, with two streams and eight repetitions. It checks queue membership, cancellation, duplicate notifications and the state of every task against a serial Rust executor. The driver submits the rounds. The GPU determines which tasks to poll within each round.

### Run until the queue is empty

On devices that support cooperative launch, [`gpuir::run`](../backend/scheduler.cuh) can initialise the tasks and consume several waves in one kernel launch. The GPU swaps the queues after a grid-wide barrier. It stops when the input queue is empty or the wave limit is reached. The poll budget for each task must be positive.

Pass a device pointer to the input for a new batch. For a subsequent launch, keep the same tasks, queues and `Progress` allocation and pass a null input. The low bit of `Progress::waves` selects the next queue. An empty queue may contain no work even when a task is still waiting. Post new events to that queue between launches. Keep both queues exclusive to the cooperative kernel during a launch. The [test](../bench/scheduler_test.cuh) checks one launch against individual checkpoints and restarts an idle batch.

### Share work between two different GPUs

The [two-card example](../bench/peer.cu) divides 262,147 tasks between two CUDA devices in proportion to their streaming multiprocessor counts. Each card starts its share, exchanges the task frames with the other card and finishes the incoming work. The two cards retain separate memory allocations. This is application-level CUDA scheduling. It does not enable graphics SLI or change the driver.

From Command Prompt, choose an existing directory on a local NVMe drive and expose exactly two CUDA devices. For example, if `D:` is your NVMe volume, run

```bat
mkdir D:\GPUIR-temp
set "GPUIR_NVME_DIR=D:\GPUIR-temp"
call peer-test.cmd
```

| Mode | Transfer policy |
| --- | --- |
| `peer-test.cmd` or `peer-test.cmd nvme` | Require an NVMe file in both directions. |
| `peer-test.cmd auto` | Query peer access separately for each direction. Use NVMe when the driver reports no access. |
| `peer-test.cmd direct` | Require CUDA peer access in both directions. Exit with code 3 if unavailable. |

The [transfer code](../backend/peer.cuh) uses a temporary file with unbuffered, write-through I/O and deletes it on close. A single 64 KiB pageable window transfers the payload in chunks. CUDA, Windows and the compiler still use host memory. This route does not provide direct GPU-to-storage DMA. The program compares 256 device-computed checksums before using the transferred data. These checks detect many accidental errors but cannot guarantee correct operation on faulty hardware.

The test pair reported no direct peer access in either direction. We verified bidirectional NVMe transfers, refusal of a SATA destination and rejection of a direct-only request. The direct transfer path still needs a compatible pair.

### Export a header

To generate the header yourself, follow the build instructions, set `GPUIR_NATIVE` and `GPUIR_GPU_ONLY` as shown in the README, then run these commands. Choose a fresh absolute output path each time.

```bat
set "GPUIR_CUDA_FUTURE=%CD%\target\task.cuh"
call gpu-rustc.cmd --edition=2021 --crate-type=rlib -Cpanic=abort -Copt-level=2 -Clto=off -Ccodegen-units=1 -Coverflow-checks=no --out-dir target examples\device_future.rs
set "GPUIR_CUDA_FUTURE="
```

Export requires a single concrete coroutine with one to three owned `u32` inputs and a `u32` result. The polling wrapper makes the resume function available to the compiler. The back end recognises the pinned compiler's inlined `Context::waker` and `Waker::wake_by_ref` calls in a child future. Cloning a waker, invoking arbitrary host callbacks, performing I/O and retaining borrowed inputs or destructors are unsupported. Cancelling a task discards its remaining computation.

## Test coverage

| Area | What the tests cover |
| --- | --- |
| [Scalars](../tests/native/scalars.rs) and [loops](../tests/native/backend.rs) | Arithmetic, floating-point comparisons, slice access, empty inputs and updates through mutable references |
| [Integer bit operations](../tests/native/bits.rs) | Rotations, byte and bit reversal, zero counts, population count and loop-carried values |
| [128-bit bit operations](../tests/native/wide_bits.rs) | Rotations across the word boundary, single-bit values and their complements, scans, reversal and chained operations |
| [Narrow arithmetic](../tests/native/narrow.rs) | Signed and unsigned overflow flags, wrapping operations, shifts, comparisons and arithmetic panics |
| [Saturating arithmetic](../tests/native/saturating.rs) | Addition, subtraction, multiplication and chained saturation across ten integer types |
| [128-bit overflow](../tests/native/wide_checked.rs) | Signed and unsigned saturation, product flags, carry propagation and arithmetic panics |
| [Aggregates](../tests/native/aggregates.rs) | Generic records, nested tuples, fixed arrays, explicit enum tags and selected two-variant layouts that use a spare field value |
| [Strings and slices](../tests/native/literals.rs) | Literal and borrowed references, optional values, UTF-8 byte lengths and mutable slice returns |
| [Ownership](../tests/native/owned.rs) | Existing string and vector buffers, replacement through a mutable reference, nested owners and caller-side destruction |
| [Buffer release](../tests/native/release_buffers.rs) | Deallocation counts and layouts, conditional ownership transfer and preservation of scalar results |
| [Capacity](../tests/native/capacity.rs) | Constant and variable capacities, over-aligned elements, allocator calls, forced allocation failure and overflow panics |
| [Calls](../tests/native/callbacks.rs) | Recursion, function pointers, virtual dispatch and a panic crossing 64 recursive frames |
| [Destructors](../tests/native/guards.rs) | Up to three live guards, normal return and six unwind paths |
| [Destructor control flow](../tests/native/drop_flow.rs) | Mixed-width fields, loops, branching and unit-returning callbacks |
| [Multiple references](../tests/native/drop_refs.rs) | Separate mutable fields, nested vectors and capacity panic cleanup |
| [Destructor calls](../tests/native/drop_calls.rs) | Nested local calls, mutable arguments and normal and exceptional exits |
| [Futures](../tests/native/futures.rs) | 65,536 inputs, two suspension points, wake counts, cancellation and cleanup after a panic |
| [Object layout](../bench/layout.rs) | Code alignment and symbol names for 8,193 functions, checked against a serial implementation |

For a separate [COFF boundary test](../bench/coff.rs), leave `GPUIR_NATIVE` set and run the following on a machine with CUDA devices 0 and 1.

```bat
rustc --edition=2021 --test bench\coff.rs -o target\coff-test.exe
target\coff-test.exe
```

The test checks all 65,534 synthetic relocation records at the supported limit. It also checks rejection of 65,535 records and inconsistent cleanup descriptors.

## Strata build details

After building the compiler, run the following in Command Prompt. Use an existing NVMe directory without spaces. The [runner](../bench/strata.rs) reads the helper's Git tree from [Strata at 4b6a340d7](https://github.com/zapabob/Strata/tree/4b6a340d757d344969846df129b417b51636f44d/terminal/crates/strata-gguf-preflight). Your local clone must contain that tree. The checkout stays untouched.

```bat
set STRATA_REPO=C:\src\Strata
set GPUIR_NVME_DIR=D:\GPUIR-temp
strata-test.cmd
```

For each card, the runner compiles the original library and command-line sources unchanged. CUDA generates the x86-64 code for `scalar_bytes` within the library. LLVM handles the remaining functions and the command-line program. A separate test harness compares 65,537 inputs with an LLVM reference alongside the helper’s eleven tests. The runner also checks that a missing selection fails and that both executables return the same protocol 1 response for a small GGUF file.

The runner sets `GPUIR_SPLIT=native` and `GPUIR_FUNCTIONS=scalar_bytes`. Supply a comma-separated list of local free-function paths to select other functions. Use one code generation unit, disable incremental compilation and LTO, and pass `-Zinline-mir=no` to keep the selected function available. Missing or unsupported selections fail the build. These settings apply to the pinned nightly compiler.

Look under the printed evidence directory for `sm_86\release\strata-gguf-preflight.exe` and `sm_120\release\strata-gguf-preflight.exe`. This test covers the helper only. The desktop application and inference engine have separate builds.


### Export the tested helper for a Strata build

To use the existing GPUIR compiler without rebuilding its DLL, run the following from the GPUIR directory with the two variables above set. Choose an existing absolute output directory which does not already contain `strata-gguf-preflight.exe`.

```bat
set "GPUIR_STRATA_OUT=D:\GPUIR-temp\staging"
call strata-test.cmd
if errorlevel 1 exit /b 1
```

The export checks the helper tree at Strata's committed HEAD against the pinned tree. Uncommitted edits are excluded. It builds the test runner in a private NVMe directory. After both cards pass and the probe responses match, it writes the x86-64 executable generated using the RTX 3080 to `%GPUIR_STRATA_OUT%\strata-gguf-preflight.exe`. The final `GPUIR_STRATA_EXE=` line gives its path. Wait for a successful exit before using the file. Clear `GPUIR_STRATA_OUT` to restore the normal test command.

### Test the two-function development build

The [development runner](../bench/strata_geometry.rs) selects both `scalar_bytes` and `ggml_type_geometry`. The latter returns an optional tuple containing a static string and two integers. The [literal tests](../tests/native/literals.rs) cover empty strings, embedded NULs and multibyte UTF-8. The aggregate path accepts string literals up to 512 bytes. The GPU emits the bytes behind a jump and uses a RIP-relative address, so the string remains valid after the function returns. Single-definition constant tuples containing strings can be copied as a whole, without allocating a virtual register for each field.

Use a separate development checkout with the matching compiler DLL and CUDA executable built from the same revision. Keep the stable compiler directory untouched. In a Command Prompt with the pinned Rust toolchain active, set `STRATA_REPO` and `GPUIR_NVME_DIR` as above and run the following from the development checkout.

```bat
set "GPUIR_DEV_BACKEND=%CD%\target\rustc_codegen_gpuir.dll"
set "GPUIR_DEV_NATIVE=%CD%\target\gpuir-native.exe"
set "TEMP=%GPUIR_NVME_DIR%"
set "TMP=%TEMP%"
rustc --edition=2021 -Dwarnings bench\strata_geometry.rs -o target\geometry.exe
target\geometry.exe
```

The runner creates a fresh evidence directory for each run. Each card must report both selected functions and `GPUIR CUDA layout=2` for the library and the comparison harness. It checks both functions against LLVM on 65,537 inputs each, runs the eleven upstream tests and compares protocol 1 responses. The executables stay under `sm_86` and `sm_120` in that directory. This test does not export a binary to the stable build.

## Explore the IR

The standalone tool needs only Rust and Cargo. Run these examples in PowerShell to inspect an expression and emit a CUDA device function with overflow checks.

```powershell
cargo test --offline --locked
Get-Content examples/formula.c | cargo run --offline -- c ir
Get-Content examples/formula.rs | cargo run --offline -- rust-check cuda
```

### Input and output

The CLI reads one function from standard input. Choose `c`, `rust-wrap`, `rust-check` or `mir` as the input language and `ir`, `c` or `cuda` as the output. To compile several functions together, use the following in Command Prompt.

```bat
cargo build --offline
rustc --crate-type lib -C overflow-checks=no --emit mir examples\choose.rs -o target\choose.mir
target\debug\gpuir batch mir target\choose.mir c examples\formula.c > target\pair.c
```

A batch accepts 1–128 language and file pairs. It validates every input before emitting C. Symbols follow the input order, starting at `gpuir_0`. The single-function symbol is `gpuir`. A call to `int gpuir_0(unsigned a, unsigned b, unsigned *out)` returns 1 on success. Checked arithmetic returns 0 on failure and leaves the writable output unchanged.

The source readers accept the signatures in [examples](../examples), two unsigned 32-bit arguments, decimal constants, parentheses, addition, subtraction and multiplication. A single conditional may compare the arguments using equality or unsigned less-than. The textual MIR reader accepts a limited subset of rustc output. Its format is compiler-dependent. The input limit is 65,536 bytes, expression depth is limited to 64 and each block may contain up to 1,024 instructions.

The first two value identifiers denote the arguments. Instruction `i` defines value `i + 2`. Each operand refers to an earlier value, except the immediate in a constant instruction. Wrapping arithmetic is modulo 2³². Checked evaluation retains the first failure. The printed IR is intended for inspection and may change.

## Other compilation modes

Open a fresh Command Prompt to leave strict mode. These optional paths can use a separate Win64-capable build of gpucc. Set `GPUCC` to its absolute path or place it at `..\gpucc\build-win\gpucc.exe`. The source archive omits gpucc, the Rust toolchain and compiled binaries.

| Command | What it checks |
| --- | --- |
| `backend-test.cmd` | Loops, references, cross-crate linking, borrow errors and rejection of unsupported types |
| `feature-test.cmd` | Generics, slices, tuples, structures, checked arithmetic and panic handling |
| `split-test.cmd` | A mixed executable, virtual calls, async cancellation, cleanup and field offsets |
| `native-test.cmd` | Direct CUDA generation, comparison with LLVM and a second set of recurrence tests |
| `native.cmd` | Four functions from the standalone tool, compiled through gpucc |
| `smoke.cmd` | CUDA device execution against a C reference in an x64 developer prompt |

The graph back end can emit C for gpucc and use LLVM adapters for some calling conventions and panic paths. A panic in an adapter may have a different source location or backtrace. The graph path limits each function to 4,096 locals and 4,096 basic blocks.

For a mixed executable, build the DLL first, then run

```bat
call gpu-split.cmd --edition=2021 -Copt-level=2 -Coverflow-checks=no examples\split.rs -o target\split.exe
target\split.exe
```

Split mode selects local free functions whose names begin with `gpu_` and which survive optimisation. It sends them to gpucc and leaves the rest to LLVM. An unsupported selected function stops the build. The [example](../examples/split.rs) uses a non-unwinding virtual method with the signature `extern "C" fn(&self, u32) -> u32`. Use a single code generation unit without incremental compilation or LTO.

For Cargo, `cargo-hybrid.cmd` allows an entire unsupported crate to fall back to LLVM. It reports the reason on standard error. Use a fresh target directory when changing the DLL or compilation mode. The wrapper assumes a project path without spaces.

```bat
call cargo-hybrid.cmd run --release --offline --locked --manifest-path tests\mixed\Cargo.toml --target-dir target\mixed
```

## Performance measurements

The [published measurements](../bench/results/v0.6.0.csv) are from **v0.6.0**. They measure CPU execution of the [example workload](../bench/runtime.rs), excluding compilation and process start-up. On a Ryzen 5 5500F, the median for one million calls each to `mix` and `combined` was 19.28 ms for code generated on an RTX 5060 Ti, 23.89 ms with update composition disabled and 21.11 ms for LLVM.

The [harness](../bench/native.rs) rotated the running order and collected 24 samples per configuration. All 72 checksums agreed. The result depends on combining two updates to the same exclusive reference. It does not establish a general speed advantage over LLVM or measure v0.9.0. Run `native-test.cmd` to repeat the comparison.
