3. Run it:
   ```bash
   nustage run pipelines/my-analysis.nustage.toml
   ```

4. Your result is in `output/my_analysis.csv`. The pipeline TOML is what you commit.

## Pipeline Reference

### Basic Structure

```toml
name = "pipeline-name"           # Human-readable name
input = "../data/file.csv"       # Path relative to THIS file
output = "../output/result.csv"  # Optional: where to write results

[[steps]]                        # Steps execute in order
type = "..."
# step-specific fields...
```

### Available Steps

**filter-rows**: Keep rows matching a condition
```toml
type = "filter-rows"
condition = 'Account >= "51400" AND Account < "51500"'
```

**select-columns**: Pick specific columns
```toml
type = "select-columns"
columns = ["Date", "Account", "Debit (Domestic)"]
```

**sort-by**: Order rows
```toml
type = "sort-by"
column = "Date"
descending = false
```

**group-by**: Aggregate with one or more metrics
```toml
type = "group-by"
group_cols = ["Account", "Date"]
aggregations = [
    { col = "Debit (Domestic)", agg = "sum", as = "Total Debits" },
    { col = "Credit (Domestic)", agg = "sum", as = "Total Credits" },
]
```
Aggregations: `sum`, `count`, `min`, `max`, `avg`

**join**: Combine with another table
```toml
type = "join"
table = "../data/vendors.csv"       # or "@other-pipeline"
on = [{ left = "Vendor ID", right = "ID" }]  # array required
how = "left"                        # inner | left | right | full
prefix = "vendor_"                  # optional: avoid column name collisions
```

**add-column**: Compute a new field
```toml
type = "add-column"
name = "Net Amount"
expression = 'Debit - Credit'
```

### Pipeline Chaining

Reference another pipeline's output as input:
```toml
input = "@warranty-filter"   # Runs warranty-filter first if needed
```

Each pipeline stays a pure function. Chaining is composition — no hidden state.

### Path Resolution

All paths in pipeline TOMLs are **relative to the pipeline file itself**:
- `../data/file.csv` → `data/file.csv` (one level up from pipelines/)
- `../output/result.csv` → `output/result.csv`
- `@name` → sibling pipeline `name.nustage.toml` in the same directory

This means you can move the entire workspace and everything still works.

## CLI Commands

```bash
nustage import <file>          # Inspect a data file (columns, types, sample rows)
nustage run <pipeline.toml>    # Execute a pipeline
nustage preview <pipeline.toml>  # Show first N rows without writing output
```

## Design Principles

1. **The transformation chain is the versioned object** — commit the TOML, not the CSV
2. **Full f64 precision** through computation; rounding only at explicit output formatting
3. **Type system tracks what something IS** (Float, Text, Date); linters/formatters decide how to DISPLAY it
4. **No data ownership** — the tool facilitates reasoning about external data without claiming stewardship
5. **Transparent by default** — every step is visible, inspectable, and reproducible

## Distribution

```bash
cargo install nustage
```

That's the onboarding path. Rust toolchain required. No binaries to download, no cloud services, no telemetry.

---

**Contact**: [projects@crombo.dev](mailto:projects@crombo.dev) · **Security**: [Private vulnerability reporting](https://github.com/CromboJambo/tabular-work/security/advisories/new)

## Discussions

Discussions open when there is enough signal from users to justify the thread. If you have a use case that does not fit an issue, or want to explore a feature direction before committing to it, say so — that is how threads start.
