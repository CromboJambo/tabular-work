# SPEC: Fix Regex Compilation Error Handling

## Problem
Regex patterns in `rsf-core/src/ranking.rs` use `.unwrap()` without error handling. If a pattern is malformed, it panics instead of returning an error.

```rust
fn regex_int() -> Regex { Regex::new(r"^[+-]?\d+$").unwrap() }
fn regex_float() -> Regex { Regex::new(r"^[+-]?[\d.]+$").unwrap() }
// etc.
```

## Expected Behavior
Regex compilation errors should be propagated as proper errors, not panics. This makes the code more robust and easier to debug in production.

## Fix Required
Change regex compilation functions to return `Result<Regex, RegexError>`:

```rust
fn regex_int() -> Result<Regex, RegexError> {
    Regex::new(r"^[+-]?\d+$")
}
```

Update callers to handle the error appropriately (propagate up or log).

## Test Cases Required
1. Valid patterns compile successfully
2. Malformed pattern returns error instead of panicking
3. All existing regex tests pass

## Files Affected
- `rsf-core/src/ranking.rs` (regex compilation functions and callers)

## Status: COMPLETED (2026-10-25)
Fixed: Changed all regex helper functions to return RsfResult<Regex> with proper error handling via map_err. Updated detect_type_hint() to propagate errors through the ? operator. Updated compute_profiles() to handle Result correctly by replacing closure with explicit for loop. All tests pass.