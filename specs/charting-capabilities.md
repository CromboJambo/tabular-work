# Charting Capabilities (Timeline First)

## Problem Statement
No charting capabilities exist in the rsf workspace. Users cannot visualize time-series data, create timeline charts, slicers, or candlestick charts from tabular data.

## Expected Behavior
Add charting functionality to rsf-cli starting with timeline charts:
- Timeline/time-series line charts from date/value columns
- Output as SVG or PNG for easy sharing/viewing
- Basic styling options (colors, labels, title)
- Future: slicer charts for interactive filtering, candlestick charts for OHLC data

## Required Fix
New rsf-cli command:
```bash
rsf chart timeline --date-col date --value-col value input.csv -o chart.svg
rsf chart timeline --date-col timestamp --value-col amount --title "Daily Sales" input.csv
```

Implementation should:
1. Parse CSV and extract date/value columns
2. Sort by date if not already sorted
3. Calculate chart dimensions based on data range
4. Generate SVG output with proper scaling
5. Handle missing/invalid dates gracefully

## Test Cases
- Simple timeline with regular intervals → correct SVG output
- Timeline with gaps in dates → handled appropriately
- Multiple value columns → stacked or overlaid charts
- Empty input → appropriate error message
- Large dataset → performance acceptable (sub-second for <10K points)

## Files Affected
- `rsf-cli/src/main.rs` (add chart command)
- New module: `rsf-cli/src/chart.rs` or separate charting crate