# SPEC: Fix Silent Data Corruption in reorder_data

## Problem
The `reorder_data` function in `rsf-core/src/ranking.rs` silently corrupts data when a column index isn't found in the mapping. Unmapped columns become empty strings with no error or warning.

```rust
let mut new_row = vec![String::new(); row.len()];
for (old_idx, value) in row.iter().enumerate() {
    if let Some(&new_idx) = old_to_new.get(&old_idx) {
        new_row[new_idx] = value.clone();
    }
}
```

## Expected Behavior
Every column from the input must appear in the output. If a mapping is incomplete, the function should either:
- Return an error indicating which columns couldn't be mapped, OR
- Panic with a clear message (in debug builds)

## Fix Required
Add validation after the mapping loop to detect unmapped indices:

```rust
// After building old_to_new mapping
for old_idx in 0..headers.len() {
    if !old_to_new.contains_key(&old_idx) {
        return Err(anyhow::anyhow!(
            "Column '{}' (index {}) not found in ranked_columns", 
            headers[old_idx], old_idx
        ));
    }
}
```

## Test Cases Required
1. Complete mapping → successful reorder
2. Missing one column from mapping → error with column name
3. Empty input → empty output (existing behavior)

## Files Affected
- `rsf-core/src/ranking.rs` (reorder_data function)