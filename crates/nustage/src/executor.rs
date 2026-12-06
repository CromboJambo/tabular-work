//! Executor — applies a `Pipeline` to a table, step by step.
//!
//! This is the "checkout": given a pipeline (the route) and a data file
//! (the terrain), replay the steps to produce the working table. Each step
//! runs on a `rsf::TypedTable`, so operations are type-aware.

use rsf::expr::Expr;
use rsf::{Column, FieldValue, TypedTable};

use crate::pipeline::{JoinKey, Step};
use crate::topology::TopologySignature;

/// Result of executing one step.
#[derive(Debug, Clone)]
pub struct StepResult {
    /// The table after this step.
    pub table: TypedTable,
    /// Topology signature of the output table.
    pub topology: TopologySignature,
    /// Rows in before the step.
    pub rows_in: usize,
    /// Rows out after the step.
    pub rows_out: usize,
}

/// Error from executing a step.
#[derive(Debug, Clone, PartialEq)]
pub enum StepError {
    /// The referenced column does not exist in the current table.
    ColumnNotFound { column: String, available: Vec<String> },
    /// The expression could not be parsed.
    ExprParse(String),
    /// The expression is not a valid row predicate.
    InvalidPredicate(String),
    /// An aggregation function is not supported.
    UnknownAgg(String),
    /// The step configuration is invalid (missing required fields, etc.).
    InvalidStep(String),
}

impl std::fmt::Display for StepError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StepError::ColumnNotFound { column, available } => write!(
                f,
                "column '{}' not found (available: {})",
                column,
                available.join(", ")
            ),
            StepError::ExprParse(s) => write!(f, "expression parse error: {s}"),
            StepError::InvalidPredicate(s) => write!(f, "invalid predicate: {s}"),
            StepError::UnknownAgg(s) => write!(f, "unknown aggregation: {s}"),
            StepError::InvalidStep(s) => write!(f, "invalid step configuration: {s}"),
        }
    }
}

impl std::error::Error for StepError {}

fn headers(table: &TypedTable) -> Vec<String> {
    table.columns.iter().map(|c| c.name.clone()).collect()
}

fn available(table: &TypedTable) -> Vec<String> {
    headers(table)
}

/// Apply a single step to a table.
pub fn apply_step_with_loader(table: &TypedTable, step: &Step, load_table: &TableLoader) -> Result<StepResult, StepError> {
    let rows_in = table.row_count();
    let out = match step {
        Step::FilterRows { condition } => filter_rows(table, condition)?,
        Step::AddColumn { name, expr } => add_column(table, name, expr)?,
        Step::GroupBy {
            group_cols,
            value_col,
            agg,
            aggregations,
        } => {
            // Resolve to a list of (col, agg, output_name) specs
            let specs: Vec<(String, String, String)> = match &aggregations {
                Some(specs) => specs.iter().map(|s| {
                    let name = s.as_name.clone().unwrap_or_else(|| format!("{}_{}", s.col, s.agg));
                    (s.col.clone(), s.agg.to_lowercase(), name)
                }).collect(),
                None => {
                    let vc = value_col.clone().ok_or_else(|| StepError::InvalidStep(
                        "group-by requires either 'aggregations' or 'value_col'".to_string()
                    ))?;
                    let a = agg.clone().ok_or_else(|| StepError::InvalidStep(
                        "group-by requires either 'aggregations' or 'agg'".to_string()
                    ))?;
                    vec![(vc.clone(), a.to_lowercase(), format!("{}_{}", vc, a.to_lowercase()))]
                }
            };
            group_by_multi(table, &group_cols, &specs)?
        },
        Step::RenameColumn { from, to } => rename_column(table, from, to)?,
        Step::SelectColumns { columns } => select_columns(table, columns)?,
        Step::DropColumns { columns } => drop_columns(table, columns)?,
        Step::SortBy { column, desc } => sort_by(table, column, *desc)?,
        Step::RemoveDuplicates => remove_duplicates(table),
        Step::Join { table: join_path, on, how, prefix } => {
            let right_table = load_table(join_path).map_err(|e| StepError::InvalidStep(e))?;
            join_tables(table, &right_table, on, how, prefix.as_deref())?
        },
    };
    let rows_out = out.row_count();
    let topology = TopologySignature::derive(&headers(&out), &to_raw(&out));
    Ok(StepResult {
        table: out,
        topology,
        rows_in,
        rows_out,
    })
}

fn to_raw(table: &TypedTable) -> Vec<Vec<String>> {
    table.rows.iter().map(|r| r.iter().map(|v| v.as_str()).collect()).collect()
}

fn filter_rows(table: &TypedTable, condition: &str) -> Result<TypedTable, StepError> {
    let names = headers(table);
    validate_refs(condition, &names)?;
    let expr = Expr::parse(condition, &names)
        .map_err(|e| StepError::ExprParse(e.to_string()))?;
    Ok(table.where_clause(&expr))
}

/// Validate that every identifier in a condition/expression refers to a
/// column of the table.
///
/// The rsf parser degrades unknown identifiers to string literals instead
/// of erroring (so `amount > missing_col` parses fine and silently matches
/// nothing). This check catches that class of drift *before* execution,
/// which is what makes rebase conflicts loud instead of silent.
fn validate_refs(src: &str, names: &[String]) -> Result<(), StepError> {
    for id in extract_identifiers(src) {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&id)) {
            return Err(StepError::ColumnNotFound {
                column: id,
                available: names.to_vec(),
            });
        }
    }
    Ok(())
}

/// Extract bare identifiers from an expression source string, skipping
/// quoted string literals and SQL keywords.
fn extract_identifiers(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_str = false;
    let mut cur = String::new();
    for c in src.chars() {
        if in_str {
            if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            c if c.is_ascii_alphabetic() || c == '_' => cur.push(c),
            _ => {
                if !cur.is_empty() {
                    if !matches!(
                        cur.to_uppercase().as_str(),
                        "AND" | "OR" | "NOT" | "IS" | "IN" | "NULL"
                    ) {
                        out.push(cur.clone());
                    }
                    cur.clear();
                }
            }
        }
    }
    if !cur.is_empty()
        && !matches!(
            cur.to_uppercase().as_str(),
            "AND" | "OR" | "NOT" | "IS" | "IN" | "NULL"
        )
    {
        out.push(cur);
    }
    out
}

fn add_column(table: &TypedTable, name: &str, expr: &str) -> Result<TypedTable, StepError> {
    let names = headers(table);
    
    // Detect formula syntax (starts with "=") vs expression syntax
    let trimmed = expr.trim_start();
    if trimmed.starts_with('=') {
        return add_formula_column(table, name, &trimmed[1..]);
    }
    
    validate_refs(expr, &names)?;
    let e = Expr::parse(expr, &names).map_err(|e| StepError::ExprParse(e.to_string()))?;
    let mut out = table.clone();
    // Evaluate the expression per row; infer the new column's type from the
    // first non-null value.
    let mut inferred: Option<rsf::TypeHint> = None;
    let mut new_rows: Vec<Vec<FieldValue>> = Vec::with_capacity(table.rows.len());
    for row in &table.rows {
        let v = evaluate_value(&e, row, &table.columns);
        if inferred.is_none() && !v.is_null() {
            inferred = Some(infer_hint(&v));
        }
        let mut nr = row.clone();
        nr.push(v);
        new_rows.push(nr);
    }
    let type_hint = inferred.unwrap_or_else(|| rsf::TypeHint::Unknown);
    out.columns.push(Column::new(name, type_hint));
    out.rows = new_rows;
    Ok(out)
}

/// Evaluate a formula expression using the formula engine with column-name resolution.
/// Supports Excel-style functions like SUM, IF, AVERAGE, etc.
fn add_formula_column(table: &TypedTable, name: &str, expr: &str) -> Result<TypedTable, StepError> {
    let names = headers(table);
    
    // Parse the formula once (structure is the same for all rows)
    let parser = formula_engine::FormulaParser::new();
    let ast = parser.parse(expr).map_err(|e| StepError::ExprParse(e))?;
    
    // Evaluate per row, resolving cell references to actual column values
    let mut out = table.clone();
    let mut inferred: Option<rsf::TypeHint> = None;
    let mut new_rows: Vec<Vec<FieldValue>> = Vec::with_capacity(table.rows.len());
    
    for (row_idx, row) in table.rows.iter().enumerate() {
        // Build cell map for this specific row using Excel-style addressing
        // For pipeline formulas, row number is always 1 (current row)
        let mut row_cells = std::collections::HashMap::new();
        for (col_idx, _col_name) in names.iter().enumerate() {
            // Convert column index to Excel letter (A=0, B=1, ...)
            let cell_letter = ((col_idx as u8) + b'A') as char;
            let cell_ref = format!("{}{}", cell_letter, 1);
            
            match &row[col_idx] {
                FieldValue::Integer(n) => {
                    row_cells.insert(cell_ref, formula_engine::CellValue::Number(*n as f64));
                }
                FieldValue::Float(f) => {
                    row_cells.insert(cell_ref, formula_engine::CellValue::Number(*f));
                }
                FieldValue::Text(s) => {
                    row_cells.insert(cell_ref, formula_engine::CellValue::Text(s.clone()));
                }
                FieldValue::Boolean(b) => {
                    row_cells.insert(cell_ref, formula_engine::CellValue::Boolean(*b));
                }
                FieldValue::Null => {
                    row_cells.insert(cell_ref, formula_engine::CellValue::Empty);
                }
            }
        }
        
        // Evaluate the formula for this row against its cell map
        let result = formula_engine::evaluate(expr, &row_cells);
        match result {
            Ok(formula_engine::CellValue::Number(n)) => {
                if n.fract() == 0.0 && n.abs() < i64::MAX as f64 {
                    let v = FieldValue::Integer(n as i64);
                    if inferred.is_none() { inferred = Some(rsf::TypeHint::Integer); }
                    let mut nr = row.clone();
                    nr.push(v);
                    new_rows.push(nr);
                } else {
                    let v = FieldValue::Float(n);
                    if inferred.is_none() { inferred = Some(rsf::TypeHint::Float); }
                    let mut nr = row.clone();
                    nr.push(v);
                    new_rows.push(nr);
                }
            }
            Ok(formula_engine::CellValue::Text(s)) => {
                let v = FieldValue::Text(s);
                if inferred.is_none() { inferred = Some(rsf::TypeHint::Unknown); }
                let mut nr = row.clone();
                nr.push(v);
                new_rows.push(nr);
            }
            Ok(formula_engine::CellValue::Boolean(b)) => {
                let v = FieldValue::Boolean(b);
                if inferred.is_none() { inferred = Some(rsf::TypeHint::Boolean); }
                let mut nr = row.clone();
                nr.push(v);
                new_rows.push(nr);
            }
            Ok(formula_engine::CellValue::Empty) => {
                let v = FieldValue::Null;
                if inferred.is_none() { inferred = Some(rsf::TypeHint::Unknown); }
                let mut nr = row.clone();
                nr.push(v);
                new_rows.push(nr);
            }
            Ok(formula_engine::CellValue::Formula(f)) => {
                // Formula that evaluates to another formula — treat as text
                let v = FieldValue::Text(f);
                if inferred.is_none() { inferred = Some(rsf::TypeHint::Unknown); }
                let mut nr = row.clone();
                nr.push(v);
                new_rows.push(nr);
            }
            Err(e) => {
                return Err(StepError::ExprParse(format!("formula error: {}", e)));
            }
        }
    }
    
    let type_hint = inferred.unwrap_or_else(|| rsf::TypeHint::Unknown);
    out.columns.push(Column::new(name, type_hint));
    out.rows = new_rows;
    Ok(out)
}

/// Evaluate an expression to a single FieldValue (not a boolean).
///
/// Arithmetic operators (Add/Sub/Mul/Div) produce a numeric value via
/// `FieldValue::apply_arith`; comparison operators (Eq/Neq/Gt/Lt/Ge/Le)
/// in value context yield a Boolean.
fn evaluate_value(expr: &Expr, row: &[FieldValue], columns: &[Column]) -> FieldValue {
    use rsf::expr::{BinOp, Expr::*};
    match expr {
        Column(name) => {
            if let Some(idx) = columns.iter().position(|c| &c.name == name) {
                row.get(idx).cloned().unwrap_or(FieldValue::Null)
            } else {
                FieldValue::Null
            }
        }
        Literal(v) => v.clone(),
        Negate(inner) => {
            let v = evaluate_value(inner, row, columns);
            match FieldValue::as_f64(&v) {
                Some(n) if n.fract() == 0.0 && n.abs() < i64::MAX as f64 => {
                    FieldValue::Integer(-(n as i64))
                }
                Some(n) => FieldValue::Float(-n),
                None => FieldValue::Null,
            }
        }
        BinaryOp(l, op, r) => {
            let lv = evaluate_value(l, row, columns);
            let rv = evaluate_value(r, row, columns);
            match op {
                rsf::expr::BinOp::Add | rsf::expr::BinOp::Sub | rsf::expr::BinOp::Mul | rsf::expr::BinOp::Div => {
                    FieldValue::apply_arith(&lv, &rv, op)
                }
                _ => FieldValue::Boolean(compare_values(&lv, &rv, op)),
            }
        }
        LogicalOp(_, l, r) => FieldValue::Boolean(l.evaluate(row, columns) && r.evaluate(row, columns)),
        Not(inner) => FieldValue::Boolean(!inner.evaluate(row, columns)),
        NullCheck(name, is_not) => {
            if let Some(idx) = columns.iter().position(|c| &c.name == name) {
                let is_null = row.get(idx).map_or(true, |v| v.is_null());
                FieldValue::Boolean(*is_not != is_null)
            } else {
                FieldValue::Null
            }
        }
        In(name, values) => {
            if let Some(idx) = columns.iter().position(|c| &c.name == name) {
                let v = row.get(idx).cloned().unwrap_or(FieldValue::Null);
                FieldValue::Boolean(values.contains(&v))
            } else {
                FieldValue::Null
            }
        }
    }
}

/// Compare two field values with a binary operator (mirrors rsf's semantics).
fn compare_values(l: &FieldValue, r: &FieldValue, op: &rsf::expr::BinOp) -> bool {
    use rsf::expr::BinOp::*;
    match (l, r) {
        (FieldValue::Null, FieldValue::Null) => matches!(op, Eq),
        (FieldValue::Null, _) | (_, FieldValue::Null) => matches!(op, Neq),
        _ => {
            if let (Some(a), Some(b)) = (as_f64(l), as_f64(r)) {
                return match op {
                    Eq => (a - b).abs() < 1e-9,
                    Neq => (a - b).abs() >= 1e-9,
                    Gt => a > b,
                    Lt => a < b,
                    Ge => a >= b,
                    Le => a <= b,
                    // Arithmetic ops are routed to apply_arith by evaluate_value
                    // before reaching here; they never arrive as a comparison.
                    Add | Sub | Mul | Div => false,
                };
            }
            let ls = l.as_str();
            let rs = r.as_str();
            match op {
                Eq => ls == rs,
                Neq => ls != rs,
                Gt => ls > rs,
                Lt => ls < rs,
                Ge => ls >= rs,
                Le => ls <= rs,
                Add | Sub | Mul | Div => false,
            }
        }
    }
}

fn as_f64(v: &FieldValue) -> Option<f64> {
    match v {
        FieldValue::Integer(n) => Some(*n as f64),
        FieldValue::Float(f) => Some(*f),
        FieldValue::Text(s) => {
            // Handle comma thousands separators and accounting-style negatives
            let cleaned = clean_number_str(s);
            cleaned.parse::<f64>().ok()
        }
        _ => None,
    }
}

/// Clean a numeric string: strip commas, handle "(1,234.56)" → "-1234.56".
fn clean_number_str(s: &str) -> String {
    let s = s.trim();
    if s.starts_with('(') && s.ends_with(')') {
        let inner: String = s[1..s.len()-1].chars().filter(|&c| c != ',').collect();
        return format!("-{}", inner);
    }
    s.chars().filter(|&c| c != ',').collect()
}

fn infer_hint(v: &FieldValue) -> rsf::TypeHint {
    match v {
        FieldValue::Null => rsf::TypeHint::Unknown,
        FieldValue::Integer(_) => rsf::TypeHint::Integer,
        FieldValue::Float(_) => rsf::TypeHint::Float,
        FieldValue::Boolean(_) => rsf::TypeHint::Boolean,
        FieldValue::Text(_) => rsf::TypeHint::Unknown,
    }
}

fn group_by(
    table: &TypedTable,
    group_cols: &[String],
    value_col: &str,
    agg: &str,
) -> Result<TypedTable, StepError> {
    // Validate group columns exist.
    let names = headers(table);
    for gc in group_cols {
        if !names.contains(gc) {
            return Err(StepError::ColumnNotFound {
                column: gc.clone(),
                available: available(table),
            });
        }
    }
    if !names.contains(&value_col.to_string()) {
        return Err(StepError::ColumnNotFound {
            column: value_col.to_string(),
            available: available(table),
        });
    }
    let agg = agg.to_lowercase();
    if !matches!(agg.as_str(), "sum" | "count" | "min" | "max" | "avg") {
        return Err(StepError::UnknownAgg(agg));
    }

    // Group rows by the concatenated group-column string, preserving first-seen order.
    let mut order: Vec<String> = Vec::new();
    let mut groups: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for (i, row) in table.rows.iter().enumerate() {
        let key: String = group_cols
            .iter()
            .map(|gc| {
                let idx = table.find_column(gc).unwrap();
                row.get(idx).map(|v| v.as_str()).unwrap_or_else(|| "NULL".to_string())
            })
            .collect::<Vec<_>>()
            .join("\x1f");
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(i);
    }

    let value_idx = table.find_column(value_col).unwrap();
    let mut out = TypedTable::new();
    for gc in group_cols {
        let src = table.find_column(gc).unwrap();
        out.columns.push(table.columns[src].clone());
    }
    let agg_name = format!("{value_col}_{agg}");
    out.columns.push(Column::new(agg_name, rsf::TypeHint::Float));

    for key in &order {
        let indices = &groups[key];
        let mut out_row: Vec<FieldValue> = Vec::new();
        for gc in group_cols {
            let idx = table.find_column(gc).unwrap();
            out_row.push(table.rows[indices[0]].get(idx).cloned().unwrap_or(FieldValue::Null));
        }
        let vals: Vec<f64> = indices
            .iter()
            .filter_map(|&i| {
                table.rows[i]
                    .get(value_idx)
                    .and_then(|v| as_f64(v))
            })
            .collect();
        let agg_val = match agg.as_str() {
            "count" => indices.len() as f64,
            "sum" => vals.iter().sum::<f64>(),
            "min" => vals.iter().cloned().fold(f64::INFINITY, f64::min),
            "max" => vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
            "avg" => {
                if vals.is_empty() {
                    f64::NAN
                } else {
                    vals.iter().sum::<f64>() / vals.len() as f64
                }
            }
            _ => unreachable!(),
        };
        out_row.push(FieldValue::Float(agg_val));
        out.rows.push(out_row);
    }
    Ok(out)
}

/// Group rows by columns, applying multiple aggregations.
fn group_by_multi(
    table: &TypedTable,
    group_cols: &[String],
    specs: &[(String, String, String)],  // (col, agg, output_name)
) -> Result<TypedTable, StepError> {
    let names = headers(table);
    
    // Validate all columns exist
    for gc in group_cols {
        if !names.contains(gc) {
            return Err(StepError::ColumnNotFound {
                column: gc.clone(),
                available: available(table),
            });
        }
    }
    for (col, agg, _) in specs {
        if !names.contains(&col.to_string()) {
            return Err(StepError::ColumnNotFound {
                column: col.clone(),
                available: available(table),
            });
        }
        if !matches!(agg.as_str(), "sum" | "count" | "min" | "max" | "avg") {
            return Err(StepError::UnknownAgg(agg.clone()));
        }
    }

    // Group rows by the concatenated group-column string, preserving first-seen order.
    let mut order: Vec<String> = Vec::new();
    let mut groups: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for (i, row) in table.rows.iter().enumerate() {
        let key: String = group_cols
            .iter()
            .map(|gc| {
                let idx = table.find_column(gc).unwrap();
                row.get(idx).map(|v| v.as_str()).unwrap_or_else(|| "NULL".to_string())
            })
            .collect::<Vec<_>>()
            .join("\x1f");
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(i);
    }

    // Build output table with group columns + one column per aggregation
    let mut out = TypedTable::new();
    for gc in group_cols {
        let src = table.find_column(gc).unwrap();
        out.columns.push(table.columns[src].clone());
    }
    for (_, _, name) in specs {
        out.columns.push(rsf::Column::new(name.clone(), rsf::TypeHint::Float));
    }

    // Pre-resolve column indices
    let value_indices: Vec<usize> = specs.iter()
        .map(|(col, _, _)| table.find_column(col).unwrap())
        .collect();

    for key in &order {
        let indices = &groups[key];
        let mut out_row: Vec<FieldValue> = Vec::new();
        
        // Group columns (take from first row in group)
        for gc in group_cols {
            let idx = table.find_column(gc).unwrap();
            out_row.push(table.rows[indices[0]].get(idx).cloned().unwrap_or(FieldValue::Null));
        }
        
        // Aggregations
        for (spec_idx, (_, agg, _)) in specs.iter().enumerate() {
            let vals: Vec<f64> = indices
                .iter()
                .filter_map(|&i| {
                    table.rows[i]
                        .get(value_indices[spec_idx])
                        .and_then(|v| as_f64(v))
                })
                .collect();
            
            let agg_val = match agg.as_str() {
                "count" => indices.len() as f64,
                "sum" if !vals.is_empty() => vals.iter().sum(),
                "min" if !vals.is_empty() => *vals.iter().min_by(|a, b| a.partial_cmp(b).unwrap()).unwrap(),
                "max" if !vals.is_empty() => *vals.iter().max_by(|a, b| a.partial_cmp(b).unwrap()).unwrap(),
                "avg" if !vals.is_empty() => vals.iter().sum::<f64>() / vals.len() as f64,
                _ => 0.0,
            };
            out_row.push(FieldValue::Float(agg_val));
        }
        
        out.rows.push(out_row);
    }

    Ok(out)
}

/// Join two tables on one or more key columns.
fn join_tables(
    left: &TypedTable,
    right: &TypedTable,
    on: &[JoinKey],
    how: &str,
    prefix: Option<&str>,
) -> Result<TypedTable, StepError> {
    let how = how.to_lowercase();
    if !matches!(how.as_str(), "inner" | "left" | "right" | "full") {
        return Err(StepError::InvalidStep(format!("unknown join type: {}", how)));
    }

    // Resolve left and right key column indices
    let left_keys: Vec<usize> = on.iter().map(|k| match k {
        JoinKey::Single(name) => left.find_column(name).ok_or_else(|| StepError::ColumnNotFound {
            column: name.to_string(),
            available: headers(left),
        }),
        JoinKey::Paired { left: l, .. } => left.find_column(l).ok_or_else(|| StepError::ColumnNotFound {
            column: l.to_string(),
            available: headers(left),
        }),
    }).collect::<Result<Vec<_>, _>>()?;

    let right_keys: Vec<usize> = on.iter().map(|k| match k {
        JoinKey::Single(name) => right.find_column(name).ok_or_else(|| StepError::ColumnNotFound {
            column: name.to_string(),
            available: headers(right),
        }),
        JoinKey::Paired { right: r, .. } => right.find_column(r).ok_or_else(|| StepError::ColumnNotFound {
            column: r.to_string(),
            available: headers(right),
        }),
    }).collect::<Result<Vec<_>, _>>()?;

    // Build index on right table for fast lookup
    let mut right_index: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for (i, row) in right.rows.iter().enumerate() {
        let key: String = right_keys.iter()
            .map(|&k| row.get(k).map(|v| v.as_str()).unwrap_or_else(|| "NULL".to_string()))
            .collect::<Vec<_>>()
            .join("\x1f");
        right_index.entry(key).or_default().push(i);
    }

    // Determine output columns: all left columns + right columns (excluding join keys from right, unless prefixed)
    let mut out_cols: Vec<rsf::Column> = left.columns.clone();
    let prefix_str = prefix.unwrap_or("");
    
    // Right columns to include (skip the key columns on the right side)
    let right_key_names: Vec<String> = on.iter().map(|k| match k {
        JoinKey::Single(name) => name.clone(),
        JoinKey::Paired { right: r, .. } => r.clone(),
    }).collect();

    for (i, col) in right.columns.iter().enumerate() {
        if right_key_names.contains(&col.name) && prefix_str.is_empty() {
            continue; // Skip duplicate key column from right
        }
        let new_name = if prefix_str.is_empty() {
            col.name.clone()
        } else {
            format!("{}{}", prefix_str, col.name)
        };
        out_cols.push(rsf::Column::new(&new_name, col.field_type.clone()));
    }

    // Map right column indices to output positions
    let mut right_col_map: Vec<(usize, usize)> = Vec::new(); // (right_idx, out_idx)
    let mut out_idx = left.columns.len();
    for (i, col) in right.columns.iter().enumerate() {
        if right_key_names.contains(&col.name) && prefix_str.is_empty() {
            continue;
        }
        right_col_map.push((i, out_idx));
        out_idx += 1;
    }

    let mut out = TypedTable::new();
    out.columns = out_cols;

    // Track which right rows were matched (for right/full joins)
    let mut right_matched = vec![false; right.rows.len()];

    for (li, lrow) in left.rows.iter().enumerate() {
        let key: String = left_keys.iter()
            .map(|&k| lrow.get(k).map(|v| v.as_str()).unwrap_or_else(|| "NULL".to_string()))
            .collect::<Vec<_>>()
            .join("\x1f");

        let matches = right_index.get(&key);
        
        match matches {
            Some(r_indices) => {
                for &ri in r_indices {
                    right_matched[ri] = true;
                    let mut out_row: Vec<FieldValue> = lrow.clone();
                    for &(r_idx, o_idx) in &right_col_map {
                        let val = right.rows[ri].get(r_idx).cloned().unwrap_or(FieldValue::Null);
                        // Insert at correct position (out_row may be shorter than out_cols if we're appending)
                        while out_row.len() <= o_idx {
                            out_row.push(FieldValue::Null);
                        }
                        out_row[o_idx] = val;
                    }
                    out.rows.push(out_row);
                }
            }
            None => {
                if how == "inner" {
                    continue; // Skip left rows with no match in inner join
                }
                // Left/right/full: include left row with nulls for right columns
                let mut out_row: Vec<FieldValue> = lrow.clone();
                while out_row.len() < out.columns.len() {
                    out_row.push(FieldValue::Null);
                }
                out.rows.push(out_row);
            }
        }
    }

    // For right/full joins: include unmatched right rows
    if how == "right" || how == "full" {
        for (ri, rrow) in right.rows.iter().enumerate() {
            if right_matched[ri] {
                continue;
            }
            let mut out_row: Vec<FieldValue> = vec![FieldValue::Null; left.columns.len()];
            for &(r_idx, o_idx) in &right_col_map {
                let val = rrow.get(r_idx).cloned().unwrap_or(FieldValue::Null);
                while out_row.len() <= o_idx {
                    out_row.push(FieldValue::Null);
                }
                out_row[o_idx] = val;
            }
            while out_row.len() < out.columns.len() {
                out_row.push(FieldValue::Null);
            }
            out.rows.push(out_row);
        }
    }

    Ok(out)
}

fn rename_column(table: &TypedTable, from: &str, to: &str) -> Result<TypedTable, StepError> {
    let mut out = table.clone();
    match out.columns.iter_mut().find(|c| c.name == from) {
        Some(c) => c.name = to.to_string(),
        None => {
            return Err(StepError::ColumnNotFound {
                column: from.to_string(),
                available: available(table),
            })
        }
    }
    Ok(out)
}

fn select_columns(table: &TypedTable, columns: &[String]) -> Result<TypedTable, StepError> {
    let names = headers(table);
    let indices: Vec<usize> = columns
        .iter()
        .map(|c| {
            table.find_column(c).ok_or_else(|| StepError::ColumnNotFound {
                column: c.clone(),
                available: names.clone(),
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(table.select_columns(&indices))
}

fn drop_columns(table: &TypedTable, columns: &[String]) -> Result<TypedTable, StepError> {
    let names = headers(table);
    let drop: Vec<usize> = columns
        .iter()
        .map(|c| {
            table.find_column(c).ok_or_else(|| StepError::ColumnNotFound {
                column: c.clone(),
                available: names.clone(),
            })
        })
        .collect::<Result<_, _>>()?;
    let keep: Vec<usize> = (0..table.column_count())
        .filter(|i| !drop.contains(i))
        .collect();
    Ok(table.select_columns(&keep))
}

fn sort_by(table: &TypedTable, column: &str, desc: bool) -> Result<TypedTable, StepError> {
    let idx = table
        .find_column(column)
        .ok_or_else(|| StepError::ColumnNotFound {
            column: column.to_string(),
            available: available(table),
        })?;
    let mut out = table.clone();
    out.rows.sort_by(|a, b| {
        let av = a.get(idx).map(FieldValue::as_str);
        let bv = b.get(idx).map(FieldValue::as_str);
        // Numeric-aware compare when both parse as f64.
        match (av.as_ref().and_then(|s| s.parse::<f64>().ok()), bv.as_ref().and_then(|s| s.parse::<f64>().ok())) {
            (Some(an), Some(bn)) => an.partial_cmp(&bn).unwrap_or(std::cmp::Ordering::Equal),
            _ => av.cmp(&bv),
        }
    });
    if desc {
        out.rows.reverse();
    }
    Ok(out)
}

fn remove_duplicates(table: &TypedTable) -> TypedTable {
    let mut seen: std::collections::HashSet<Vec<String>> = std::collections::HashSet::new();
    let mut out = TypedTable::new();
    out.columns = table.columns.clone();
    for row in &table.rows {
        let key: Vec<String> = row.iter().map(|v| v.as_str()).collect();
        if seen.insert(key) {
            out.rows.push(row.clone());
        }
    }
    out
}

/// Execute a full pipeline over an initial table, returning the final table
/// and the per-step ledger.
/// Load a table from a path or pipeline reference.
pub type TableLoader = dyn Fn(&str) -> Result<TypedTable, String> + Send + Sync;

pub fn run_pipeline(
    table: &TypedTable,
    steps: &[Step],
) -> Result<(TypedTable, Vec<StepResult>), (usize, StepError)> {
    // Default loader: only supports direct file paths
    let loader: Box<TableLoader> = Box::new(|path: &str| {
        if path.starts_with('@') {
            return Err("Pipeline references (@name) not supported with default loader".to_string());
        }
        load_table_from_path(path)
    });
    run_pipeline_with_loader(table, steps, &*loader)
}

/// Backward-compatible wrapper for apply_step (used by rebase module).
/// Uses a default file-only loader.
pub fn apply_step(table: &TypedTable, step: &Step) -> Result<StepResult, StepError> {
    let loader: Box<TableLoader> = Box::new(|path: &str| {
        if path.starts_with('@') {
            return Err("Pipeline references (@name) not supported with default loader".to_string());
        }
        load_table_from_path(path)
    });
    apply_step_with_loader(table, step, &*loader)
}

pub fn run_pipeline_with_loader(
    table: &TypedTable,
    steps: &[Step],
    load_table: &TableLoader,
) -> Result<(TypedTable, Vec<StepResult>), (usize, StepError)> {
    let mut current = table.clone();
    let mut ledger = Vec::with_capacity(steps.len());
    for (i, step) in steps.iter().enumerate() {
        match apply_step_with_loader(&current, step, load_table) {
            Ok(res) => {
                current = res.table.clone();
                ledger.push(res);
            }
            Err(e) => return Err((i, e)),
        }
    }
    Ok((current, ledger))
}

/// Load a TypedTable from a CSV/TSV file path with type detection.
fn load_table_from_path(path: &str) -> Result<TypedTable, String> {
    let path_buf = std::path::PathBuf::from(path);
    let table = rsf::load_csv(&path_buf).map_err(|e| format!("Failed to load {}: {}", path, e))?;
    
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

    Ok(rsf::TypedTable::from_untyped(&headers, &rows, &profiles))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{JoinKey, Step};
    use crate::rebase::build_typed;

    /// Three order rows: qty * price = 200, 150, 250.
    fn order_table() -> TypedTable {
        let headers = vec![
            "id".to_string(),
            "qty".to_string(),
            "price".to_string(),
        ];
        let rows = vec![
            vec!["1".to_string(), "2".to_string(), "100".to_string()],
            vec!["2".to_string(), "3".to_string(), "50".to_string()],
            vec!["3".to_string(), "1".to_string(), "250".to_string()],
        ];
        build_typed(&headers, &rows)
    }

    fn last_col(out: &TypedTable) -> Vec<&FieldValue> {
        let idx = out.column_count() - 1;
        out.rows.iter().map(|r| &r[idx]).collect()
    }

    /// The canonical case: `qty * price` must produce real derived values,
    /// not nulls or text, through the full public pipeline path.
    #[test]
    fn test_add_column_derives_real_values() {
        let table = order_table();
        let steps = vec![Step::AddColumn {
            name: "total".to_string(),
            expr: "qty * price".to_string(),
        }];
        let (out, _ledger) = run_pipeline(&table, &steps).expect("pipeline should run");
        assert_eq!(out.column_count(), 4);
        assert_eq!(out.columns[3].name, "total");
        let totals = last_col(&out);
        assert_eq!(totals[0], &FieldValue::Integer(200));
        assert_eq!(totals[1], &FieldValue::Integer(150));
        assert_eq!(totals[2], &FieldValue::Integer(250));
    }

    /// Unary minus in a value expression: `-qty` negates the column.
    #[test]
    fn test_add_column_unary_minus() {
        let table = order_table();
        let steps = vec![Step::AddColumn {
            name: "neg".to_string(),
            expr: "-qty".to_string(),
        }];
        let (out, _) = run_pipeline(&table, &steps).expect("pipeline should run");
        let negs = last_col(&out);
        assert_eq!(negs[0], &FieldValue::Integer(-2));
        assert_eq!(negs[1], &FieldValue::Integer(-3));
        assert_eq!(negs[2], &FieldValue::Integer(-1));
    }

    /// Binary minus in a value expression: `qty - price` subtracts.
    #[test]
    fn test_add_column_binary_minus() {
        let table = order_table();
        let steps = vec![Step::AddColumn {
            name: "diff".to_string(),
            expr: "qty - price".to_string(),
        }];
        let (out, _) = run_pipeline(&table, &steps).expect("pipeline should run");
        let diffs = last_col(&out);
        // 2 - 100 = -98, 3 - 50 = -47, 1 - 250 = -249
        assert_eq!(diffs[0], &FieldValue::Integer(-98));
        assert_eq!(diffs[1], &FieldValue::Integer(-47));
        assert_eq!(diffs[2], &FieldValue::Integer(-249));
    }

    /// A derived arithmetic column can feed a later filter step.
    #[test]
    fn test_add_column_then_filter() {
        let table = order_table();
        let steps = vec![
            Step::AddColumn {
                name: "total".to_string(),
                expr: "qty * price".to_string(),
            },
            Step::FilterRows {
                condition: "total > 150".to_string(),
            },
        ];
        let (out, _) = run_pipeline(&table, &steps).expect("pipeline should run");
        // Only rows with total 200 and 250 survive (150 is not > 150).
        assert_eq!(out.row_count(), 2);
    }

    /// Formula syntax (=B1*C1) uses the formula engine with Excel-style cell references.
    #[test]
    fn test_formula_column_syntax() {
        let table = order_table();
        let steps = vec![Step::AddColumn {
            name: "total".to_string(),
            expr: "=B1*C1".to_string(), // qty * price using formula syntax with cell refs
        }];
        let (out, _) = run_pipeline(&table, &steps).expect("pipeline should run");
        assert_eq!(out.column_count(), 4);
        let totals = last_col(&out);
        assert_eq!(totals[0], &FieldValue::Integer(200));
        assert_eq!(totals[1], &FieldValue::Integer(150));
        assert_eq!(totals[2], &FieldValue::Integer(250));
    }

    /// Formula with SUM function using Excel-style cell references.
    #[test]
    fn test_formula_sum_function() {
        let table = order_table();
        let steps = vec![Step::AddColumn {
            name: "sum_total".to_string(),
            expr: "=SUM(B1,C1)".to_string(), // qty + price using SUM formula with cell refs
        }];
        let (out, _) = run_pipeline(&table, &steps).expect("pipeline should run");
        assert_eq!(out.column_count(), 4);
        let sums = last_col(&out);
        assert_eq!(sums[0], &FieldValue::Integer(102)); // 2 + 100
        assert_eq!(sums[1], &FieldValue::Integer(53)); // 3 + 50
        assert_eq!(sums[2], &FieldValue::Integer(251)); // 1 + 250
    }
}