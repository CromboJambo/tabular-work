# PowerQuery-Like Data Cleaning Operations

## Problem Statement
Current rsf-cli tools lack comprehensive data cleaning operations that users expect from Excel/PowerQuery. Users cannot easily convert types, trim whitespace, handle nulls as empty strings, or parse/format dates.

## Expected Behavior
Add transformation operations to nustage pipeline engine and expose via rsf-cli:
- Type conversion (string→integer, string→float, string→date)
- Trim leading/trailing whitespace from string columns
- Replace null/empty values with specified defaults
- Parse date strings into standardized format
- Extract substrings or apply regex transformations

## Required Fix
Extend nustage Step enum with new operations:
```rust
Step::ConvertType { column, target_type }
Step::TrimWhitespace { column }
Step::ReplaceNulls { column, replacement }
Step::ParseDate { column, format }
```

Add CLI commands:
```bash
rsf clean --trim-whitespace col1,col2 input.csv -o cleaned.csv
rsf convert-types "col1:int,col2:float" input.csv -o typed.csv
rsf replace-nulls "col1:" input.csv -o filled.csv
```

## Test Cases
- Trim whitespace from string column → leading/trailing spaces removed
- Convert string to integer → non-numeric values handled gracefully
- Replace nulls with specified value → empty cells filled
- Parse date strings → standardized date format output
- Chain multiple cleaning operations → all applied correctly

## Files Affected
- `nustage/src/pipeline.rs` (extend Step enum)
- `nustage/src/executor.rs` (implement new step handlers)
- `rsf-cli/src/main.rs` (add clean commands)