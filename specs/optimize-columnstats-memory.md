# SPEC: Optimize ColumnStats Memory Usage

## Problem
The `ColumnStats` struct stores all distinct values in a `HashSet<String>` even though only the count is needed for ranking purposes. For high-cardinality columns (like IDs), this consumes O(n) memory where n = number of rows.

```rust
pub struct ColumnStats {
    pub distinct_values: HashSet<String>,  // Stores ALL values, not just count
}
```

## Expected Behavior
For ranking purposes, we only need to know the cardinality (count of distinct values), not the actual values themselves. Memory usage should be O(1) per column for this purpose.

## Fix Required
Change `ColumnStats` to track only the count:

```rust
pub struct ColumnStats {
    pub distinct_count: usize,  // Just the count, not the values
}
```

Update `analyze_column` to increment a counter instead of inserting into a HashSet.

**Note:** If distinct_values is needed elsewhere (e.g., for value distribution analysis), make it optional or compute on demand.

## Test Cases Required
1. Cardinality ranking still works correctly
2. Memory usage test with high-cardinality column (optional, but valuable)
3. All existing ranking tests pass

## Files Affected
- `rsf-core/src/ranking.rs` (ColumnStats struct and analyze_column function)