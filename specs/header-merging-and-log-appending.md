# Header Merging and Log Appending

## Problem Statement
Current rsf-cli tools cannot combine multiple CSV files with different headers or append log entries together. Users must manually edit headers or write custom scripts.

## Expected Behavior
Provide CLI commands to:
- Merge CSV files with different headers (union of all columns)
- Append log entries from multiple files into unified timeline
- Handle missing values for rows without certain columns
- Preserve column order from primary file

## Required Fix
Add new commands to rsf-cli:
```bash
rsf merge-headers --primary file1.csv --secondary file2.csv -o merged.csv
rsf append-logs log1.csv log2.csv --time-col timestamp -o combined.log.csv
```

Implementation should:
1. Parse headers from all input files
2. Build union of columns (preserving primary file order)
3. For each row, fill missing columns with empty strings or null values
4. Support time-based sorting for log appending

## Test Cases
- Two files with completely different headers → merged CSV has all columns
- Files with overlapping headers → duplicate columns eliminated
- Log files with timestamps → sorted by timestamp after append
- Empty rows in secondary file → handled gracefully
- Missing values → represented as empty strings or explicit null markers

## Files Affected
- `rsf-cli/src/main.rs` (add new commands)
- New module: `rsf-cli/src/merge.rs`