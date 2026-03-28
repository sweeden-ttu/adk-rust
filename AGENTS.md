# ADK-Rust Agent Guidelines

Rust Agent Development Kit — modular workspace for building AI agents.

## Quick Commands

```bash
# Quality gates (run before commit)
cargo fmt --all -- --check        # format check
cargo clippy --workspace --all-targets -- -D warnings  # lint
cargo nextest run --workspace     # test

# Single test
cargo nextest run -p adk-core -E 'test test_name'     # by exact name
cargo nextest run -p adk-core -E 'test /pattern/'     # by regex
cargo test -p adk-core test_name                       # basic cargo

# Single crate
cargo check -p adk-gemini
cargo build -p adk-model --features openai
```

## Code Style

### Imports & Formatting
- Use `use crate::` for local modules, `use super::` for parent modules
- Run `cargo fmt --all` automatically after changes (Edition 2024)
- Enable "format on save" in your editor

### Types & Patterns
- Use `Arc<T>` for shared ownership across async boundaries
- Use `tokio::sync::RwLock` for async interior mutability
- Use `&str` over `String` in function params; `impl Into<String>` for flexible input
- Prefer `Pin<Box<dyn Stream<Item = Result<Event>> + Send>>` for async streams
- Use builder pattern for complex configuration structs

### Naming
- Crate names: `adk-*`, modules: `adk_core`, `adk_agent` (snake_case)
- Traits: `Agent`, `Tool`, `Llm` (singular nouns)
- Errors: `MyError` (thiserror derive)

### Error Handling
```rust
use thiserror::Error;

#[derive(Debug, Error)]
pub enum MyError {
    #[error("descriptive: {0}")]
    Variant(String),
    
    #[error("guidance: {details}. Try X.")]
    WithGuidance { details: String },
}
```
- Use `adk_core::AdkError` for agent/tool implementations
- Include actionable guidance in error messages

### Serialization
- REST API: `#[serde(rename_all = "camelCase")]`
- A2A protocol: `#[serde(rename_all = "lowercase")]`
- Optionals: `#[serde(skip_serializing_if = "Option::is_none")]`

### Logging (tracing)
```rust
info!("lowercase message");
info!(status.code = 200, field = value, "completed");
error!(error = %err, "failed");
```
- Lowercase messages, dot-notation fields
- `debug!` details, `info!` status, `warn!` issues, `error!` failures

### Core Traits
- `Agent::run()` returns `Result<EventStream>` (async stream of `Result<Event>`)
- `Tool::execute(Arc<dyn ToolContext>, Value) -> Result<Value>`
- `Llm::generate_content(LlmRequest, bool) -> Result<LlmResponseStream>`
- `Agent::sub_agents()` returns `&[]` for leaves; `description()` returns `&str`

## Testing

- Prefer `cargo nextest run` (parallel, ~10x faster)
- Use `cargo test` only for doctests
- Tests requiring API keys: `#[ignore]`
- Run crate-specific tests first, then workspace if shared code changed

## Feature Flags

```rust
#[cfg(feature = "my-feature")]
pub mod my_module;

#[cfg(feature = "my-feature")]
pub use my_module::MyType;
```

## Dependencies

- Internal crates: `adk-core = { workspace = true }` (workspace inheritance)
- After Cargo changes: `cargo check --workspace`

## Before Commit

1. `cargo fmt --all`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo nextest run --workspace`
4. Update `CHANGELOG.md` for user-facing changes
