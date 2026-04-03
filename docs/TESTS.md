# Testing Philosophy & Guidelines

**Author**: Testing standards for notifications_v2  
**Last Updated**: March 25, 2026  
**Target Audience**: Developers contributing to this system

---

## Table of Contents

1. [Overview](#overview)
2. [Unit Tests](#unit-tests)
3. [Integration Tests](#integration-tests)
4. [Test Helpers](#test-helpers)
5. [Best Practices](#best-practices)
6. [Running Tests](#running-tests)

---

## Overview

This project uses a **pragmatic testing approach**: test what the compiler can't catch, and test what matters for system correctness.

### Two Types of Tests

**Unit tests**: Pure logic, calculations, algorithms - no external services  
**Integration tests**: Real database interactions, external service calls

The key distinction is whether the test involves external services. If it does, it's an integration test in `tests/`. If it's pure logic, it's a unit test in `src/`.

---

## Unit Tests

### What to Test

Unit tests verify **logic that the compiler cannot validate**.

✅ **Test these:**
- Calculations and algorithms (e.g., `window()`, `buffered_datetime_selection()`)
- Data transformations and formatting (e.g., date serialization/deserialization)
- Edge cases and error conditions (e.g., DST gaps, invalid timezones)
- Business logic with conditional branches

❌ **Don't test these:**
- Simple field getters (the LSP validates them)
- Code the compiler already validates (e.g., type conversions)
- Display implementations (unless critical for correctness)

**Rule of thumb**: If the compiler or LSP can catch it, don't write a test for it.

### Conventions

**Location**: `#[cfg(test)]` modules within the same source file

**Naming**:
- Test functions: `test_<function_name>_<scenario>`
- Variables: Use `expected` and `actual`
- NO assertion messages - keep assertions clean

**Patterns**:
- Use helper functions and closures to reduce boilerplate
- Use table-driven tests for multiple similar cases

---

## Integration Tests

### What to Test

Integration tests verify **interactions with external services**:

- Database operations (queries, aggregations, inserts, updates)
- Full workflow scenarios (scheduling + database persistence)
- Multi-component interactions
- External API calls

### Location

Integration tests live in the `tests/` directory:

```
tests/
├── common_scheduler.rs  # Helpers for scheduler integration tests
├── common_runner.rs     # Helpers for runner integration tests
├── scheduler_integration.rs
└── runner_integration.rs
```

The `common_*.rs` files contain `setup_clean_database()` and seed functions for test data setup.

### Mocking Philosophy

**Default: Use real external services**

Integration tests should interact with real databases and external services by default. This ensures you're testing actual behavior, not simulated behavior.

**When to mock:**

Mock external services only when they are:
- **Unavailable** (e.g., third-party service not accessible in test environment)
- **Prohibitively slow** (e.g., operations that take minutes to complete)
- **Expensive** (e.g., paid API calls that would rack up costs)

---

## Test Helpers

**`create!` macro**: Generic macro for constructing objects from JSON in tests  
**Seed functions**: Helper functions to populate test databases with realistic data

Both available in `tests/common_scheduler.rs` and `tests/common_runner.rs`. See existing tests for usage examples.

---

## Best Practices

- **No assertion messages** - keep assertions clean and simple
- **Use `expected`/`actual` naming** - be consistent across all tests
- **Test edge cases, not just happy paths** - invalid inputs, boundary conditions, error cases
- **Make tests deterministic** - use fixed dates, seeded RNGs, or mock selectors for predictable results
- **Keep tests focused** - each test should verify a single behavior or scenario
- **Use table-driven tests when appropriate** - for multiple similar test cases

---

## Running Tests

| Command | Description |
|---------|-------------|
| `cargo test` | Run all tests (unit + integration) |
| `cargo test --lib` | Run only unit tests |
| `cargo test --test '*'` | Run only integration tests |
| `cargo test test_name` | Run specific test by name |
| `cargo test -- --nocapture` | Run tests with output visible |
| `cargo test -- --test-threads=1` | Run tests serially (useful for database tests) |

---

## Summary

**Key principles:**
- Test logic the compiler can't validate
- Use real external services in integration tests (mock only when necessary)
- Keep assertions clean (no messages, use expected/actual)
- Make tests deterministic and focused

**Test file locations:**
- Unit tests: `#[cfg(test)]` modules in `src/`
- Integration tests: `tests/` directory
- Test helpers: `tests/common_scheduler.rs`, `tests/common_runner.rs`

This testing philosophy balances pragmatism with thoroughness, focusing effort where it matters most.
