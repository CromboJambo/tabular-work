//! Pipeline model — the transformation DAG that *is* the versioned object.
//!
//! A `Pipeline` is an ordered list of `Step`s. It serializes to the
//! `.nustage.toml` sidecar (the "commit"). Data files are receipts; the
//! pipeline is the route through the data landscape.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// A single transformation operation. The atom that gets committed,
/// branched, and rebased.
/// Join key specification: same-named column on both sides (`on = "Account"`),
/// or different names (`on = { left = "Cust/Vendor", right = "Vendor ID" }`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JoinKey {
    /// Same column name on both tables.
    Single(String),
    /// Different column names: left table uses `left`, right table uses `right`.
    Paired { left: String, right: String },
}

/// A single aggregation specification for group-by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AggregationSpec {
    /// Source column to aggregate.
    pub col: String,
    /// Aggregation function: sum, count, min, max, avg.
    pub agg: String,
    /// Optional custom output column name (defaults to "{col}_{agg}").
    #[serde(rename = "as", default)]
    pub as_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Step {
    /// Keep rows where `condition` (an rsf expression) is true.
    FilterRows {
        condition: String,
    },
    /// Add a new column whose value is `expr` evaluated per row.
    AddColumn {
        name: String,
        expr: String,
    },
    /// Group rows by `group_cols`, applying one or more aggregations.
    /// Supports both single (value_col/agg) and multiple (aggregations) formats.
    GroupBy {
        group_cols: Vec<String>,
        #[serde(default)]
        value_col: Option<String>,
        #[serde(default)]
        agg: Option<String>,
        #[serde(default)]
        aggregations: Option<Vec<AggregationSpec>>,
    },

    /// Join the current table with another table (file or pipeline output).
    Join {
        /// Path to CSV file, or `@pipeline-name` for pipeline chaining.
        table: String,
        /// Join key(s): single column name or left/right pairs.
        on: Vec<JoinKey>,
        /// Join type: "inner", "left", "right", "full". Defaults to "inner".
        #[serde(default = "default_join_how")]
        how: String,
        /// Optional prefix for columns from the right table (avoids name collisions).
        #[serde(default)]
        prefix: Option<String>,
    },
    /// Rename a column.
    RenameColumn {
        from: String,
        to: String,
    },
    /// Keep only the named columns (in the given order).
    SelectColumns {
        columns: Vec<String>,
    },
    /// Drop the named columns.
    DropColumns {
        columns: Vec<String>,
    },
    /// Sort rows by a column.
    SortBy {
        column: String,
        #[serde(default)]
        desc: bool,
    },
    /// Remove duplicate rows (exact match on all columns, first kept).
    RemoveDuplicates,
}

/// An ordered transformation pipeline — the versioned object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pipeline {
    pub name: String,
    #[serde(default)]
    pub input: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
    pub steps: Vec<Step>,
}

fn default_join_how() -> String {
    "inner".to_string()
}

impl Pipeline {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            input: None,
            output: None,
            steps: Vec::new(),
        }
    }

    pub fn push(&mut self, step: Step) -> &mut Self {
        self.steps.push(step);
        self
    }

    /// Serialize to a TOML sidecar string.
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    /// Parse from a TOML sidecar string.
    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }

    /// Write the sidecar to `path`.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_toml().map_err(|e| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, e)
        })?)
    }

    /// Load a sidecar from `path`.
    pub fn load(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let s = std::fs::read_to_string(path)?;
        Ok(Self::from_toml(&s)?)
    }
}

impl Default for Pipeline {
    fn default() -> Self {
        Self::new("pipeline")
    }
}
