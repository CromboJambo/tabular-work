//! Nustage CLI — data transformation pipeline tool.
//!
//! Usage: nustage <command> [options]
//!
//! Commands:
//!   import <file.csv>          Import CSV, infer types, show schema
//!   run <pipeline.toml>        Execute pipeline on input data
//!   preview <pipeline.toml>    Show intermediate step results
//!   validate <pipeline.toml>   Check pipeline against input schema

use std::path::Path;

fn table_to_typed(table: &rsf::Table) -> rsf::TypedTable {
    let headers: Vec<String> = table.headers().iter().map(|h| h.value.clone()).collect();
    let rows: Vec<Vec<String>> = table.rows().iter().map(|row| {
        row.iter().map(|f| f.value.clone()).collect()
    }).collect();

    // Infer type hints from actual column values
    let profiles: Vec<rsf::ColumnProfile> = headers.iter().enumerate().map(|(col_idx, _)| {
        let col_values: Vec<&str> = rows.iter()
            .filter_map(|row| row.get(col_idx).map(|s| s.as_str()))
            .collect();
        let type_hint = rsf::detect_type_hint(&col_values).unwrap_or(rsf::TypeHint::Unknown);
        let null_count = col_values.iter().filter(|v| v.trim().is_empty()).count();
        let cardinality = col_values.iter().collect::<std::collections::HashSet<_>>().len();

        rsf::ColumnProfile {
            total_rows: table.row_count(),
            null_count,
            cardinality,
            is_constant: cardinality == 1,
            uniqueness_ratio: if table.row_count() > 0 {
                cardinality as f64 / table.row_count() as f64
            } else {
                0.0
            },
            type_hint,
        }
    }).collect();

    rsf::TypedTable::from_untyped(&headers, &rows, &profiles)
}

/// Build a table loader that supports both file paths and @pipeline references.
fn build_table_loader(pipeline_dir: std::path::PathBuf) -> Box<dyn Fn(&str) -> Result<rsf::TypedTable, String> + Send + Sync> {
    Box::new(move |ref_str: &str| {
        if ref_str.starts_with('@') {
            // Resolve @pipeline-name to its output file
            let name = ref_str.trim_start_matches('@');
            let pipeline_path = pipeline_dir.join(format!("{}.nustage.toml", name));
            if !pipeline_path.exists() {
                return Err(format!("Pipeline not found: {}", pipeline_path.display()));
            }
            let toml_str = std::fs::read_to_string(&pipeline_path)
                .map_err(|e| format!("Failed to read {}: {}", pipeline_path.display(), e))?;
            let pipeline: nustage::pipeline::Pipeline = toml::from_str(&toml_str)
                .map_err(|e| format!("Failed to parse {}: {}", pipeline_path.display(), e))?;
            
            // Check if output already exists
            let output_path = match &pipeline.output {
                Some(p) => p.clone(),
                None => return Err(format!("Upstream pipeline '{}' has no output defined", name)),
            };
            let resolved_output = resolve_pipeline_path(&output_path, &pipeline_dir);
            if resolved_output.exists() {
                // Load existing output
                let path_buf = resolved_output;
                let table = rsf::load_csv(&path_buf)
                    .map_err(|e| format!("Failed to load {}: {}", output_path, e))?;
                Ok(table_to_typed(&table))
            } else {
                // Run the upstream pipeline first
                println!("  Running upstream pipeline: {}", name);
                let upstream_input = match &pipeline.input {
                    Some(p) => p.clone(),
                    None => return Err(format!("Upstream pipeline '{}' has no input defined", name)),
                };
                let upstream_input_path = resolve_pipeline_path(&upstream_input, &pipeline_dir);
                let raw_table = rsf::load_csv(&upstream_input_path)
                    .map_err(|e| format!("Failed to load upstream input {}: {}", upstream_input, e))?;
                let typed_input = table_to_typed(&raw_table);
                
                match nustage::executor::run_pipeline(&typed_input, &pipeline.steps) {
                    Ok((result, _)) => {
                        // Write intermediate output
                        if let Some(parent) = resolved_output.parent() {
                            if !parent.as_os_str().is_empty() {
                                std::fs::create_dir_all(parent).ok();
                            }
                        }
                        let csv = result.to_csv();
                        std::fs::write(&resolved_output, &csv)
                            .map_err(|e| format!("Failed to write {}: {}", resolved_output.display(), e))?;
                        println!("  Upstream complete: {} rows -> {}", result.row_count(), resolved_output.display());
                        Ok(result)
                    }
                    Err((step_idx, err)) => Err(format!(
                        "Upstream pipeline '{}' failed at step {}: {}", name, step_idx + 1, err
                    )),
                }
            }
        } else {
            // Direct file path (resolve relative to pipeline dir)
            let path_buf = resolve_pipeline_path(ref_str, &pipeline_dir);
            let table = rsf::load_csv(&path_buf)
                .map_err(|e| format!("Failed to load {}: {}", ref_str, e))?;
            Ok(table_to_typed(&table))
        }
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.len() < 3 {
        print_usage();
        return;
    }

    let command = &args[1];
    let target = &args[2];

    match command.as_str() {
        "import" => cmd_import(target),
        "run" => cmd_run(target),
        "preview" => cmd_preview(target),
        "validate" => cmd_validate(target),
        "help" | "--help" | "-h" => print_usage(),
        _ => {
            eprintln!("Unknown command: {command}");
            print_usage();
        }
    }
}

fn print_usage() {
    println!("nustage — data transformation pipeline tool");
    println!();
    println!("Usage: nustage <command> [options]");
    println!();
    println!("Commands:");
    println!("  import <file.csv>          Import CSV, infer types, show schema");
    println!("  run <pipeline.toml>        Execute pipeline on input data");
    println!("  preview <pipeline.toml>    Show intermediate step results");
    println!("  validate <pipeline.toml>   Check pipeline against input schema");
}

fn cmd_import(path: &str) {
    let table = match rsf::load_csv(&std::path::PathBuf::from(path)) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Failed to import {path}: {e}");
            return;
        }
    };

    println!("Imported: {path}");
    println!("Rows: {}", table.row_count());
    println!("Columns: {}", table.column_count());
    println!();
    println!("Headers:");
    for (i, header) in table.headers().iter().enumerate() {
        println!("  {}: {}", i + 1, header.value);
    }

    // Show first few rows as preview
    if table.row_count() > 0 {
        println!();
        println!("Preview (first {} rows):", std::cmp::min(3, table.row_count()));
        for row in table.rows().iter().take(3) {
            let cells: Vec<String> = row.iter().map(|f| f.value.clone()).collect();
            println!("  {}", cells.join(" | "));
        }
    }
}

/// Resolve an input reference. If it starts with "@", treat it as a pipeline name:
/// find the corresponding .nustage.toml in the same directory, resolve its output path,
/// and run it first if the output doesn't exist yet.

/// Resolve a path from a pipeline TOML relative to the pipeline file's directory.
fn resolve_pipeline_path(path_str: &str, base_dir: &std::path::Path) -> std::path::PathBuf {
    let p = std::path::Path::new(path_str);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

fn resolve_input(input_ref: &str, current_pipeline_dir: &std::path::Path) -> Result<String, String> {
    if !input_ref.starts_with('@') {
        return Ok(input_ref.to_string());
    }

    let pipeline_name = &input_ref[1..]; // Strip @
    
    // Look for the referenced pipeline in the same directory
    let candidate = current_pipeline_dir.join(format!("{}.nustage.toml", pipeline_name));
    if !candidate.exists() {
        return Err(format!("Referenced pipeline not found: {}", candidate.display()));
    }

    // Load the referenced pipeline to get its output path
    let upstream = nustage::pipeline::Pipeline::load(&candidate)
        .map_err(|e| format!("Failed to load referenced pipeline {}: {}", pipeline_name, e))?;

    let output_path = upstream.output.clone().ok_or_else(|| {
        format!("Referenced pipeline {} has no output defined", pipeline_name)
    })?;

    let resolved_output = resolve_pipeline_path(&output_path, &candidate.parent().unwrap_or(current_pipeline_dir));
    if resolved_output.exists() {
        let canonical = resolved_output.canonicalize()
            .unwrap_or_else(|_| std::env::current_dir().unwrap().join(&resolved_output));
        println!("Using existing output from @{}: {}", pipeline_name, canonical.display());
        return Ok(canonical.to_string_lossy().to_string());
    }

    // Output doesn't exist — run the upstream pipeline first
    println!("Running upstream pipeline @{} ...", pipeline_name);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["run", &candidate.to_string_lossy()])
        .status()
        .map_err(|e| format!("Failed to execute upstream pipeline: {}", e))?;

    if !status.success() {
        return Err(format!("Upstream pipeline @{} failed", pipeline_name));
    }

    if !resolved_output.exists() {
        return Err(format!("Upstream pipeline @{} did not produce output: {}", pipeline_name, resolved_output.display()));
    }

    let canonical = resolved_output.canonicalize()
        .unwrap_or_else(|_| std::env::current_dir().unwrap().join(&resolved_output));
    println!("Upstream @{} complete: {}", pipeline_name, canonical.display());
    Ok(canonical.to_string_lossy().to_string())
}

fn cmd_run(path: &str) {
    let pipeline = match nustage::pipeline::Pipeline::load(Path::new(path)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Failed to load pipeline {path}: {e}");
            return;
        }
    };

    // Determine input file: from pipeline config or CLI arg
    let input_ref = match &pipeline.input {
        Some(f) if !f.is_empty() => f.clone(),
        _ => {
            eprintln!("No input specified in pipeline and no --input argument");
            return;
        }
    };

    // Resolve @pipeline references to actual file paths
    let pipeline_dir = Path::new(path).parent().unwrap_or(Path::new("."));
    let input_file = match resolve_input(&input_ref, pipeline_dir) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("Failed to resolve input: {}", e);
            return;
        }
    };

    let input_path = if std::path::Path::new(&input_file).is_absolute() {
        std::path::PathBuf::from(&input_file)
    } else {
        resolve_pipeline_path(&input_file, pipeline_dir)
    };

    // Load the input CSV and convert to typed table
    let raw_table = match rsf::load_csv(&input_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Failed to load input {input_file}: {e}");
            return;
        }
    };
    let table = table_to_typed(&raw_table);

    println!("Running pipeline: {}", pipeline.name);
    println!("Input: {} ({} rows)", input_file, table.row_count());
    println!("Steps: {}", pipeline.steps.len());
    println!();

    // Build table loader for join steps (supports @pipeline refs and file paths)
    let loader_pipeline_dir = Path::new(path).parent().unwrap_or(Path::new(".")).to_path_buf();
    let loader = build_table_loader(loader_pipeline_dir);

    // Execute the pipeline
    match nustage::executor::run_pipeline_with_loader(&table, &pipeline.steps, &*loader) {
        Ok((result, ledger)) => {
            println!("Pipeline completed successfully");
            println!("Final result: {} rows", result.row_count());
            println!();

            // Show step-by-step results
            for (i, step_result) in ledger.iter().enumerate() {
                println!("  Step {}: {} -> {} rows", i + 1, step_result.rows_in, step_result.rows_out);
            }
            println!();

            // Write output if specified
            if let Some(output_file) = &pipeline.output {
                if !output_file.is_empty() {
                    let out_path = resolve_pipeline_path(output_file, pipeline_dir);
                    if let Some(parent) = out_path.parent() {
                        std::fs::create_dir_all(parent).ok();
                    }
                    let csv_content = result.to_csv();
                    match std::fs::write(&out_path, csv_content) {
                        Ok(_) => println!("Output written to: {}", out_path.display()),
                        Err(e) => eprintln!("Failed to write output {}: {e}", out_path.display()),
                    }
                }
            }

            // Show preview of results
            if result.row_count() > 0 {
                println!();
                println!("Result preview (first {} rows):", std::cmp::min(3, result.row_count()));
                let headers: Vec<String> = result.columns.iter().map(|c| c.name.clone()).collect();
                println!("| {} |", headers.join(" | "));
                for row in result.rows.iter().take(3) {
                    let cells: Vec<String> = row.iter().map(|v| v.as_str()).collect();
                    println!("| {} |", cells.join(" | "));
                }
            }
        }
        Err((step_idx, error)) => {
            eprintln!("Pipeline failed at step {}: {}", step_idx + 1, error);
        }
    }
}

fn cmd_preview(path: &str) {
    let pipeline = match nustage::pipeline::Pipeline::load(Path::new(path)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Failed to load pipeline {path}: {e}");
            return;
        }
    };

    println!("Previewing pipeline: {}", pipeline.name);
    for (i, step) in pipeline.steps.iter().enumerate() {
        println!("  Step {}: {:?}", i + 1, step);
    }
}

fn cmd_validate(path: &str) {
    let pipeline = match nustage::pipeline::Pipeline::load(Path::new(path)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Failed to load pipeline {path}: {e}");
            return;
        }
    };

    println!("Validating pipeline: {}", pipeline.name);
    println!("Steps: {}", pipeline.steps.len());
    // TODO: Validate against input schema
}