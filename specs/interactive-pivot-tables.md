# Interactive Pivot Tables

## Problem Statement
Current sro-pivot tool only works on Excel exports and lacks interactive category selection for CSV input. Users cannot pivot data by choosing specific categories from the command line.

## Expected Behavior
Provide CLI tool that takes CSV input and allows interactive pivot table creation:
- Select rows/columns to pivot
- Choose aggregation function (sum, count, avg, min, max)
- Filter by category values before pivoting
- Output results as CSV or formatted table

## Required Fix
New rsf-cli command:
```bash
rsf pivot --rows region --cols product --values amount --agg sum input.csv -o pivot.csv
rsf pivot --rows date --cols category --values sales --filter "region=East" input.csv
```

Implementation should:
1. Parse CSV and build internal table representation
2. Apply filters if specified
3. Pivot data based on row/column/value specifications
4. Aggregate values using selected function
5. Output pivoted result

## Test Cases
- Simple pivot with sum aggregation → correct totals
- Pivot with filter applied → filtered data pivoted correctly
- Multiple row dimensions → complex pivot structure
- Missing values → handled appropriately in aggregation
- Large dataset → performance acceptable (sub-second for <1M rows)

## Files Affected
- `rsf-cli/src/main.rs` (add pivot command)
- New module: `rsf-cli/src/pivot.rs` or extend sro-pivot functionality