# SPEC: Consolidate Duplicate Ranking Logic

## Problem
Ranking logic exists in both `rsf-cli/src/ranking.rs` and `rsf-core/src/ranking.rs`. This duplication means:
- Bug fixes must be applied in two places
- The implementations may drift over time
- Tests exist for one but not the other

## Expected Behavior
Single source of truth for ranking logic, shared between CLI and core library.

## Fix Required
1. Determine which implementation is more complete/correct (likely rsf-core)
2. Remove duplicate code from rsf-cli/src/ranking.rs
3. Have rsf-cli import and use the shared implementation
4. Consolidate tests into a single test suite

If both implementations are needed for different purposes, clearly document the differences and add integration tests to verify they produce consistent results.

## Test Cases Required
1. CLI ranking produces same results as core library ranking
2. All existing CLI ranking tests pass
3. All existing core ranking tests pass

## Files Affected
- `rsf-cli/src/ranking.rs` (deleted - duplicate code)
- `rsf-core/src/ranking.rs` (no changes needed - already the canonical implementation)
- `rsf-cli/src/main.rs` (added ColumnMeta import for test compatibility)

## Status: COMPLETED (2026-10-25)
Fixed: Deleted rsf-cli/src/ranking.rs which contained duplicate ranking logic that was never compiled or used. The CLI already imports all ranking functions from the rsf crate (rsf-core). Added ColumnMeta import to main.rs for test compatibility. Build succeeds and all tests pass.