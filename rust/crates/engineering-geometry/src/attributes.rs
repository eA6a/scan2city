//! Attribute table for engineering features

use serde::{Deserialize, Serialize};

/// Attribute table (columnar format, like MLT/GeoParquet)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AttributeTable {
    pub columns: Vec<AttributeColumn>,
    pub rows: Vec<AttributeRow>, // One row per feature (or per vertex for vertex attributes)
}

impl AttributeTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_column(mut self, column: AttributeColumn) -> Self {
        self.columns.push(column);
        self
    }

    pub fn with_row(mut self, row: AttributeRow) -> Self {
        self.rows.push(row);
        self
    }

    pub fn column_names(&self) -> Vec<String> {
        self.columns.iter().map(|c| c.name.clone()).collect()
    }

    pub fn get_column_index(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.name == name)
    }

    pub fn get_value(&self, row_idx: usize, col_name: &str) -> Option<&AttributeValue> {
        let col_idx = self.get_column_index(col_name)?;
        self.rows.get(row_idx).and_then(|row| row.get(col_idx))
    }

    pub fn from_building(building_id: &str, building_kind: &str, residences: i64) -> Self {
        let mut table = Self::new();
        table.columns = vec![
            AttributeColumn {
                name: "building_id".to_string(),
                data_type: AttributeDataType::String,
                unit: None,
                description: Some("Building identifier".to_string()),
                domain: None,
            },
            AttributeColumn {
                name: "kind".to_string(),
                data_type: AttributeDataType::String,
                unit: None,
                description: Some("Building type".to_string()),
                domain: None,
            },
            AttributeColumn {
                name: "residences".to_string(),
                data_type: AttributeDataType::Integer,
                unit: Some("count".to_string()),
                description: Some("Number of residential units".to_string()),
                domain: None,
            },
        ];
        table.rows.push(vec![
            AttributeValue::String(building_id.to_string()),
            AttributeValue::String(building_kind.to_string()),
            AttributeValue::Integer(residences),
        ]);
        table
    }
}

/// Attribute column definition
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttributeColumn {
    pub name: String,
    pub data_type: AttributeDataType,
    pub unit: Option<String>,           // "m", "deg", "m2", "m3", etc.
    pub description: Option<String>,
    pub domain: Option<AttributeDomain>, // Coded values, range, etc.
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttributeDataType {
    Integer,
    Double,
    String,
    Boolean,
    DateTime,
    Geometry,       // Embedded geometry (rare)
    Blob,           // Binary (e.g., photo)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AttributeDomain {
    CodedValues(Vec<CodedValue>),
    Range { min: f64, max: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodedValue {
    pub code: String,
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AttributeValue {
    Integer(i64),
    Double(f64),
    String(String),
    Boolean(bool),
    DateTime(chrono::DateTime<chrono::Utc>),
    Null,
}

impl AttributeValue {
    pub fn as_double(&self) -> Option<f64> {
        match self {
            AttributeValue::Double(d) => Some(*d),
            AttributeValue::Integer(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self {
            AttributeValue::Integer(i) => Some(*i),
            AttributeValue::Double(d) => Some(*d as i64),
            _ => None,
        }
    }

    pub fn as_string(&self) -> Option<&str> {
        match self {
            AttributeValue::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            AttributeValue::Boolean(b) => Some(*b),
            _ => None,
        }
    }
}

pub type AttributeRow = Vec<AttributeValue>;

impl From<i64> for AttributeValue {
    fn from(v: i64) -> Self {
        AttributeValue::Integer(v)
    }
}

impl From<f64> for AttributeValue {
    fn from(v: f64) -> Self {
        AttributeValue::Double(v)
    }
}

impl From<String> for AttributeValue {
    fn from(v: String) -> Self {
        AttributeValue::String(v)
    }
}

impl From<&str> for AttributeValue {
    fn from(v: &str) -> Self {
        AttributeValue::String(v.to_string())
    }
}

impl From<bool> for AttributeValue {
    fn from(v: bool) -> Self {
        AttributeValue::Boolean(v)
    }
}

impl From<chrono::DateTime<chrono::Utc>> for AttributeValue {
    fn from(v: chrono::DateTime<chrono::Utc>) -> Self {
        AttributeValue::DateTime(v)
    }
}