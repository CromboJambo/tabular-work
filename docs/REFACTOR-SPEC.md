# Refactor Spec: Modular Reproducible Workspace

## Goal
Restructure `tabular-work/` so that:
- The engine is modular and self-contained in `crates/`
- The analysis reasoning lives in versioned TOML pipelines
- Data and outputs are non-tracked, user-specific folders
- Anyone can clone, build, drop in their own data, and reproduce results

## Target Layout

```
tabular-work/
├── Cargo.toml                    # workspace: members = ["crates/*"]
├── README.md                     # onboarding + reproducibility flow
├── .gitignore                    # data/, output/, target/
├── crates/
│   ├── rsf-core/                 # table model, parsing, types, expressions
│   └── nustage/                  # pipeline engine + CLI (depends on rsf-core)
├── pipelines/                    # versioned analysis definitions
│   ├── warranty-filter.nustage.toml
│   ├── warranty-pivot.nustage.toml
│   ├── warranty-debit-credit.nustage.toml
│   └── vendor-recon.nustage.toml
├── data/                         # .gitignored — ERP exports
└── output/                       # .gitignored — generated CSVs
```

## Crate Responsibilities

### `rsf-core` (library)
- `TypedTable`, `Column`, `FieldValue` model
- CSV/TSV parser (UTF-16 BOM detection, delimiter auto-detect)
- Type inference (`detect_type_hint`)
- Date normalization (M/D/YYYY → YYYY-MM-DD at ingestion)
- Numeric cleaning (commas, parens, leading spaces)
- RFC 4180 CSV output with proper quoting
- Expression language: parser + evaluator (comparisons, arithmetic, logical, IS NULL, IN)

### `nustage` (library + binary)
- `Pipeline`, `Step` enum (filter, group-by, join, sort, select, drop, rename, add-column, remove-duplicates)
- Executor with `TableLoader` for extensible table resolution
- CLI: `import`, `run`, `preview`
- Pipeline chaining via `@name` references
- Path resolution relative to pipeline file location

## Removed/Migrated Crates

| Current | Destination |
|---------|-------------|
| `warranty-pipeline/` | → TOML files in `pipelines/` |
| `tabular-inspect/` | → merged into nustage CLI (`import` command) |
| `formula-engine/` | → `experiments/` (or delete if superseded by rsf-core expr) |
| `formula-tokenizer/` | → `experiments/` (same) |
| `git-sheets/` | → `experiments/` |
| `sro-pivot/` | → `experiments/` (xlsx path, not core TSV workflow) |

## Path Resolution Rules

All paths in pipeline TOML are **relative to the pipeline file's location**:
- `input = "../data/gl.csv"` — one level up from `pipelines/`
- `output = "../output/result.csv"`
- `input = "@warranty-filter"` — sibling `.nustage.toml` in same directory

No CWD dependence. No manifest file. Pipelines are self-contained and relocatable.

## Implementation Steps

1. Create `crates/` dir, move `rsf-core/` and `nustage/` into it
2. Update workspace `Cargo.toml` members
3. Fix all internal path references in code (CWD-relative → pipeline-file-relative)
4. Move existing pipeline TOMLs from `OUTPUT/` to `pipelines/`, update their paths
5. Convert `warranty-pipeline/` logic to TOML (if not already done)
6. Move experimental crates to `experiments/` with `publish = false`
7. Add `.gitignore` entries for `data/`, `output/`
8. Write README with reproducibility flow
9. Verify all pipelines run correctly from new locations

## Non-Goals

- Publishing to crates.io (can happen later, not required for this refactor)
- Adding new pipeline step types
- Changing the expression language
- Supporting xlsx natively (sro-pivot stays in experiments)
