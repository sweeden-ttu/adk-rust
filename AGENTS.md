# ADK-Rust Agent Guide

Rust Agent Development Kit — a modular workspace for building AI agents.

## Dev Setup

- Rust 1.85.0+, edition 2024. Use `make setup` or `devenv shell`
- `sccache` for compilation cache (`RUSTC_WRAPPER=sccache`)
- Copy `.env.example` to `.env` for API keys
- Incremental compilation is disabled for `sccache` compatibility

## Build/Lint/Test Commands

```bash
# Quality gates (run all before commit)
cargo fmt --all                              # format
cargo clippy --workspace --all-targets -- -D warnings  # lint
cargo nextest run --workspace                # test

# Using devenv shortcuts
devenv shell check   # fast workspace check
devenv shell test    # run all tests
devenv shell clippy  # lint with -D warnings
devenv shell fmt     # format

# Single test (most common)
cargo nextest run -p <crate> <test_name>     # by name
cargo nextest run -p <crate> --test <test-file>  # by test file
cargo test -p <crate> <test_name>            # cargo test (slower)

# Single crate
cargo check -p adk-core
cargo test -p adk-agent
```

## Code Style Guidelines

### Imports & Organization
- Use fully qualified paths for traits: `use std::sync::Arc;`
- Group std imports before crate imports
- Use `use crate::` for internal modules
- Prefer `impl Trait` over generic params when possible

### Types & Memory
- Use `Arc<T>` for shared ownership across async boundaries
- Use `tokio::sync::RwLock` for async-safe interior mutability
- Prefer `&str` over `String` in function parameters
- Use `impl Into<String>` for flexible string inputs
- Avoid `Clone` where possible; use `Arc` instead

### Naming Conventions
- Crate names: `adk-*`, module names: `adk_core`, `adk_agent`
- Types: `UpperCamelCase`, traits: `UpperCamelCase` ending in `Trait` if not obvious
- Functions/methods: `snake_case`
- Constants: `SCREAMING_SNAKE_CASE`
- Private fields: `snake_case`, public fields: `UpperCamelCase`

### Formatting
- Run `cargo fmt` before committing (automatic with `devenv shell fmt`)
- Collapse `if` statements per clippy `collapsible_if`
- Inline `format!` args: `info!(status = 200)` not `info!(status = "{}", 200)`
- Use method references over closures: `.iter().map(Method::ref)` not `.iter().map(|x| x.method())`

### Error Handling
- Use `thiserror` for library errors
- Include actionable guidance in messages:
```rust
#[error("actionable guidance: {details}. Try doing X instead.")]
WithGuidance { details: String },
```
- Use `adk_core::AdkError` for agent/tool errors

### Logging
- Use `tracing` (never `println!`/`eprintln!`)
- Lowercase messages: `info!("starting generation")`
- Dot-notation fields: `info!(status.code = 200, "request completed")`
- Errors: `error = %err`, complex types: `field = ?value`
- See `adk-gemini/AGENTS.md` for full tracing conventions

### Serialization
- REST/SSE: `#[serde(rename_all = "camelCase")]`
- A2A protocol: `#[serde(rename_all = "lowercase")]`
- Optional fields: `#[serde(skip_serializing_if = "Option::is_none")]`

### Core Trait Implementation

**Agent**: `sub_agents()` returns `&[]`, `description()` returns `&str`, `run()` returns `Result<EventStream>`

**Tool**: `execute(Arc<dyn ToolContext>, Value) -> Result<Value>`

**Llm**: `generate_content(LlmRequest, bool) -> Result<LlmResponseStream>`

### Feature Gates
```rust
#[cfg(feature = "my-feature")]
pub mod my_module;

#[cfg(feature = "my-feature")]
pub use my_module::MyType;
```

## Testing

- Prefer `cargo nextest run` over `cargo test` (10x faster)
- Unit tests: `#[cfg(test)]` in source files
- Integration tests: `tests/*.rs`
- Property tests: `tests/*_property_tests.rs` with `proptest`
- Mark API-dependent tests `#[ignore]`
- Run single crate tests: `cargo test -p adk-<crate>`

## Commit & PR

- Conventional commits: `feat(gemini): add streaming`, `fix(realtime): correct audio handling`
- Branch: `prefix/description` (feat/, fix/, docs/, refactor/, test/, chore/)
- All quality gates must pass before merge

## Crate-Specific Guides

- `adk-gemini/AGENTS.md` — Logging/tracing patterns
