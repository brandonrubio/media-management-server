---
name: rust-skills
description: >
  Curated Rust rules for the non-obvious parts: unsafe/FFI, async pitfalls,
  API and error design, 2024-edition changes, Cargo/lint/CI setup. Use when
  writing or reviewing Rust, editing Cargo.toml, fixing Send/lifetime errors,
  or writing async or unsafe code.
license: MIT
metadata:
  author: leonardomso (trimmed to 89 of 268 rules)
---

# Rust Skills (curated)

89 rules kept from the upstream rust-skills set (MIT, Copyright (c) 2025 Leonardo Maldonado, https://github.com/leonardomso/rust-skills; see LICENSE). Basics that rustfmt, clippy and general Rust knowledge already cover (naming conventions, `Rc` vs `Arc`, doc-comment style, collection choice) were dropped; see TRIAGE.md.

## How to use

1. Scan the index for the categories the task touches.
2. Open only the rules that bear on the code in front of you.
3. When rules conflict, safety (unsafe, errors, ownership) beats API design, which beats performance. Never apply a performance rule without a measurement (`perf-profile-first`).
4. When reviewing, cite the rule id with each finding.

## Index

### Ownership

- [`own-borrow-over-clone`](rules/own-borrow-over-clone.md) - Borrow with `&T` and clone only to store, send across threads, or share via `Arc`

### Errors

- [`err-anyhow-app`](rules/err-anyhow-app.md) - Use `anyhow` for application error handling
- [`err-expect-bugs-only`](rules/err-expect-bugs-only.md) - Reserve `expect()` for violated invariants that indicate bugs; return `Result` for user input, I/O, network, and database failures
- [`err-source-chain`](rules/err-source-chain.md) - Preserve error chains with `#[source]` or `source()` method
- [`err-thiserror-lib`](rules/err-thiserror-lib.md) - Use `thiserror` for library error types

### Memory

- [`mem-assert-type-size`](rules/mem-assert-type-size.md) - Use static assertions to guard against accidental type size growth
- [`mem-box-large-variant`](rules/mem-box-large-variant.md) - Box large enum variants to reduce overall enum size
- [`mem-drop-order`](rules/mem-drop-order.md) - Know and control drop order: struct fields drop top-to-bottom, locals in reverse
- [`mem-global-allocator`](rules/mem-global-allocator.md) - For allocation-heavy applications, try a different global allocator and keep it only if benchmarks improve
- [`mem-take-replace`](rules/mem-take-replace.md) - Use `mem::take` / `mem::replace` to move a value out of a `&mut` without cloning

### Unsafe & FFI

- [`unsafe-extern-block`](rules/unsafe-extern-block.md) - In Rust 2024, wrap `extern` blocks in `unsafe extern { }` and annotate each item as `safe` or `unsafe`.
- [`unsafe-maybeuninit`](rules/unsafe-maybeuninit.md) - Use `MaybeUninit<T>` for uninitialized memory; never use `mem::uninitialized()` or `mem::zeroed()` for types with validity invariants.
- [`unsafe-minimize-scope`](rules/unsafe-minimize-scope.md) - Keep `unsafe` blocks as small as possible — mark only the operation that requires unsafety, not the surrounding safe code.
- [`unsafe-miri-ci`](rules/unsafe-miri-ci.md) - Run `cargo miri test` in CI for every crate that contains `unsafe` code.
- [`unsafe-no-mangle-unsafe`](rules/unsafe-no-mangle-unsafe.md) - In Rust 2024, write `#[unsafe(no_mangle)]`, `#[unsafe(export_name = "...")]`, and `#[unsafe(link_section = "...")]` — not the bare attribute forms.
- [`unsafe-safety-comment`](rules/unsafe-safety-comment.md) - Write a `// SAFETY:` comment above every `unsafe` block and a `# Safety` section in every `unsafe fn`.
- [`unsafe-send-sync-manual`](rules/unsafe-send-sync-manual.md) - Document the invariants when manually implementing `Send` or `Sync`; prefer letting the compiler derive them automatically.
- [`unsafe-sound-abstractions`](rules/unsafe-sound-abstractions.md) - Keep every safe function sound: no input to it may cause undefined behavior. Mark functions `unsafe` only when the caller must uphold a UB-relevant invariant

### API design

- [`api-avoid-statics`](rules/api-avoid-statics.md) - Pass correctness-relevant state explicitly instead of keeping it in a library's `static` items
- [`api-dont-leak-types`](rules/api-dont-leak-types.md) - Prefer `std` types in public APIs; expose third-party types only when they give a clear benefit
- [`api-must-use`](rules/api-must-use.md) - Mark types and functions with `#[must_use]` when ignoring results is likely a bug
- [`api-newtype-safety`](rules/api-newtype-safety.md) - Use newtypes to prevent mixing semantically different values
- [`api-no-glob-reexports`](rules/api-no-glob-reexports.md) - Re-export items one by one, not with `pub use module::*`
- [`api-non-exhaustive`](rules/api-non-exhaustive.md) - Use `#[non_exhaustive]` on public enums and structs for forward compatibility
- [`api-parse-dont-validate`](rules/api-parse-dont-validate.md) - Parse into validated types at boundaries
- [`api-sans-io`](rules/api-sans-io.md) - Take `impl Read`/`impl Write` (or their async counterparts) instead of files or paths for one-shot I/O
- [`api-sealed-trait`](rules/api-sealed-trait.md) - Use sealed traits to prevent external implementations while allowing use
- [`api-serde-optional`](rules/api-serde-optional.md) - Make serde a feature flag, not a hard dependency for library crates
- [`api-types-send`](rules/api-types-send.md) - Make public types and the futures they produce `Send`, and assert it so it stays that way
- [`api-typestate`](rules/api-typestate.md) - Use typestate pattern to encode state machine invariants in the type system

### Async

- [`async-async-fn-bounds`](rules/async-async-fn-bounds.md) - Use `AsyncFn`/`AsyncFnMut`/`AsyncFnOnce` bounds instead of `F: Fn() -> Fut, Fut: Future`
- [`async-bounded-channel`](rules/async-bounded-channel.md) - Use bounded channels to apply backpressure and prevent unbounded memory growth
- [`async-cancel-safety`](rules/async-cancel-safety.md) - Ensure futures used in `tokio::select!` branches are cancellation-safe
- [`async-cancellation-token`](rules/async-cancellation-token.md) - Use `CancellationToken` for graceful shutdown and task cancellation
- [`async-clone-before-await`](rules/async-clone-before-await.md) - Clone the `Arc` handle, not its contents, before moving it into a spawned task; keep owned handles across `.await` and borrow after it
- [`async-fn-in-trait`](rules/async-fn-in-trait.md) - Use native `async fn` in traits (stable 1.75) instead of the `async_trait` macro
- [`async-future-size`](rules/async-future-size.md) - Track the size of futures on hot paths and keep large values out of their state machines
- [`async-joinset-structured`](rules/async-joinset-structured.md) - Use `JoinSet` for managing dynamic collections of spawned tasks
- [`async-no-lock-await`](rules/async-no-lock-await.md) - Release `Mutex`/`RwLock` guards before `.await`: take what you need, drop the lock, do the async work, then lock briefly to write back
- [`async-spawn-blocking`](rules/async-spawn-blocking.md) - Use `spawn_blocking` for CPU-intensive work
- [`async-yield-points`](rules/async-yield-points.md) - Add `yield_now().await` points to long CPU-bound loops in async code so they do not starve other tasks

### Concurrency

- [`conc-atomic-ordering`](rules/conc-atomic-ordering.md) - Use the weakest correct memory `Ordering` for every atomic operation
- [`conc-scoped-threads`](rules/conc-scoped-threads.md) - Use `std::thread::scope` to borrow stack data across threads

### Numeric

- [`num-cast-try-from`](rules/num-cast-try-from.md) - Convert numbers with `From` for widening and `TryFrom` for narrowing; keep `as` for casts you know are lossless or intentionally truncating
- [`num-float-compare`](rules/num-float-compare.md) - Compare floats with a tolerance and order them with `total_cmp`; `==` on computed floats is almost always wrong
- [`num-overflow-explicit`](rules/num-overflow-explicit.md) - Handle integer overflow explicitly: `checked_`/`saturating_`/`wrapping_`/`overflowing_`

### Types

- [`type-deref-coercion`](rules/type-deref-coercion.md) - Implement `Deref`/`DerefMut` only for smart-pointer and transparent wrapper types
- [`type-no-stringly`](rules/type-no-stringly.md) - Model fixed value sets as enums and semantic values as validated newtypes, and parse strings once at the boundary
- [`type-repr-transparent`](rules/type-repr-transparent.md) - Use `#[repr(transparent)]` for newtypes in FFI contexts

### Traits

- [`trait-associated-type-vs-generic`](rules/trait-associated-type-vs-generic.md) - Use an associated type when each impl has exactly one output type; use a generic parameter when a type can implement the trait for many input types
- [`trait-dyn-vs-generic`](rules/trait-dyn-vs-generic.md) - Default to generics and `impl Trait`; use `dyn Trait` only for mixed types, runtime choice, or plug-ins
- [`trait-object-safety`](rules/trait-object-safety.md) - Keep a trait dyn-compatible (object-safe) when you need `dyn Trait`

### Serde

- [`serde-default-compat`](rules/serde-default-compat.md) - Use `#[serde(default)]` for optional and backward-compatible fields
- [`serde-deny-unknown-fields`](rules/serde-deny-unknown-fields.md) - Reject unexpected keys with `#[serde(deny_unknown_fields)]`
- [`serde-enum-representation`](rules/serde-enum-representation.md) - Choose enum tagging deliberately: externally, internally, adjacently tagged, or untagged
- [`serde-try-from-validate`](rules/serde-try-from-validate.md) - Validate while deserializing with `#[serde(try_from = "Raw")]`

### Patterns

- [`pat-if-let-chains`](rules/pat-if-let-chains.md) - Use `if let` chains to combine pattern bindings and conditions

### Macros

- [`macro-cfg-select`](rules/macro-cfg-select.md) - Use `cfg_select!` (stable since Rust 1.95) to pick one compile-time branch instead of stacked `#[cfg]` or the `cfg-if` crate
- [`macro-pin-impl-crate`](rules/macro-pin-impl-crate.md) - Pin a companion proc-macro crate to your crate's exact version with `=x.y.z`
- [`macro-prefer-functions`](rules/macro-prefer-functions.md) - Reach for a macro only when a function or generic cannot express it
- [`macro-private-helpers`](rules/macro-private-helpers.md) - Hide macro-generated helper items behind a `#[doc(hidden)] pub mod __private`
- [`macro-proc-error-spans`](rules/macro-proc-error-spans.md) - Report proc-macro errors as spanned compile errors, never by panicking
- [`macro-proc-two-crate`](rules/macro-proc-two-crate.md) - Put procedural macros in a dedicated `proc-macro = true` crate and re-export from the facade
- [`macro-rules-hygiene`](rules/macro-rules-hygiene.md) - Rely on `macro_rules!` hygiene and use `$crate` for paths to your crate's items

### Closures

- [`closure-disjoint-capture`](rules/closure-disjoint-capture.md) - Capture only what you use; lean on edition-2021 disjoint closure captures

### Naming

- [`name-weasel-words`](rules/name-weasel-words.md) - Name types for what they do; replace `Service`, `Manager`, `Factory`, and similar empty words with a specific noun

### Testing

- [`test-loom-concurrency`](rules/test-loom-concurrency.md) - Use `loom` to exhaustively test lock-free and concurrent code
- [`test-no-tautological`](rules/test-no-tautological.md) - Test properties and independently known values, not a restatement of the code under test
- [`test-utils-feature-gated`](rules/test-utils-feature-gated.md) - Put mocks, fake data, and safety-check overrides behind a `test-util` feature

### Observability

- [`obs-error-chain`](rules/obs-error-chain.md) - Log errors with their full source chain, and log each error exactly once
- [`obs-library-facade`](rules/obs-library-facade.md) - Libraries emit through the tracing/log facade and never install a subscriber
- [`obs-no-sensitive-data`](rules/obs-no-sensitive-data.md) - Redact or skip secrets and PII before they reach a log; never log them raw

### Performance

- [`perf-black-box-bench`](rules/perf-black-box-bench.md) - Use black_box in benchmarks
- [`perf-io-buffering`](rules/perf-io-buffering.md) - Wrap `Read`/`Write` in `BufReader`/`BufWriter` for many small operations
- [`perf-profile-first`](rules/perf-profile-first.md) - Profile under a realistic workload, then optimize only the measured hot spot
- [`perf-release-profile`](rules/perf-release-profile.md) - Optimize release profile settings

### Project & Cargo

- [`proj-build-rs-minimal`](rules/proj-build-rs-minimal.md) - Keep `build.rs` minimal, deterministic, and idempotent
- [`proj-dependency-cooldown`](rules/proj-dependency-cooldown.md) - Set a minimum publish age so the resolver skips brand-new dependency versions
- [`proj-feature-additive`](rules/proj-feature-additive.md) - Design Cargo features to be strictly additive
- [`proj-lib-main-split`](rules/proj-lib-main-split.md) - Keep `main.rs` minimal, logic in `lib.rs`
- [`proj-msrv-declare`](rules/proj-msrv-declare.md) - Declare `rust-version` (MSRV) in Cargo.toml and test it in CI
- [`proj-workspace-deps`](rules/proj-workspace-deps.md) - Use workspace dependency inheritance for consistent versions across crates

### Lints

- [`lint-build-warnings`](rules/lint-build-warnings.md) - Deny warnings in CI with `build.warnings` instead of `RUSTFLAGS=-Dwarnings`
- [`lint-cargo-lints`](rules/lint-cargo-lints.md) - Configure Cargo's own lints in `[lints.cargo]` and deny unused dependencies
- [`lint-cfg-check`](rules/lint-cfg-check.md) - Enable `unexpected_cfgs` and declare known cfgs to catch feature-gate typos
- [`lint-clippy-groups`](rules/lint-clippy-groups.md) - Keep clippy's default groups on — `correctness` at deny; `suspicious`, `style`, `complexity`, and `perf` at warn — set them once in `[lints.clippy]`, and fail CI on their warnings
- [`lint-expect-over-allow`](rules/lint-expect-over-allow.md) - Use `#[expect(lint, reason = "...")]` instead of `#[allow]` when overriding a lint for one item
- [`lint-workspace-lints`](rules/lint-workspace-lints.md) - Configure lints at workspace level for consistent enforcement

### Anti-patterns

- [`anti-over-abstraction`](rules/anti-over-abstraction.md) - Start concrete; add generics or traits when a second real use case appears
