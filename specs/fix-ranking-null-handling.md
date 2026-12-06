# SPEC: Fix Ranking Module Null-Handling Bug

## Problem
The `normalize_value` function in `rsf-core/src/ranking.rs` ignores the `include_nulls` option entirely. Both branches return "NULL", making it impossible to exclude nulls from cardinality counting.

```rust
fn normalize_value(value: &str, options: RankingOptions) -> String {
    if options.treat_empty_as_null && value.trim().is_empty() { "NULL".to_string() } else { value.to_string() }
}
```

## Expected Behavior
When `include_nulls` is false (default), empty strings should be treated as null and excluded from cardinality counting. When `include_nulls` is true, empty strings should count as distinct values.

## Fix Required
Modify `normalize_value` to respect the `include_nulls` option:

```rust
fn normalize_value(value: &str, options: RankingOptions) -> String {
    if options.treat_empty_as_null && value.trim().is_empty() {
        if options.include_nulls { "NULL".to_string() } else { "".to_string() }
    } else {
        value.to_string()
    }
}
```

## Test Cases Required
1. Empty string with `include_nulls=false` → excluded from cardinality count
2. Empty string with `include_nulls=true` → counted as "NULL" distinct value
3. Non-empty strings always counted regardless of null settings
4. Mixed empty and non-empty values produce correct counts

## Files Affected
- `rsf-core/src/ranking.rs` (normalize_value function)
- Add/update tests in same file