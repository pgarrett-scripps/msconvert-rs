pub(crate) mod frame_groups;
pub(crate) mod frames;
pub(crate) mod metadata;
pub(crate) mod pasef_frame_msms;
pub(crate) mod precursors;
pub(crate) mod quad_settings;

use std::collections::HashMap;

use serde::Deserialize;

use crate::{TDFPathError, TDFPathLike};

pub(crate) struct SqlReader {
    inner: sage_plus_tdf::MetadataDatabase,
}

impl SqlReader {
    pub(crate) fn open(path: impl TDFPathLike) -> Result<Self, SqlReaderError> {
        let path = path.to_timstof_path()?;
        let inner = sage_plus_tdf::MetadataDatabase::open(path.tdf().as_ref())?;
        Ok(Self { inner })
    }

    pub(crate) fn read_table<T: for<'de> Deserialize<'de>>(
        &self,
        table: &str,
    ) -> Result<Vec<T>, SqlReaderError> {
        self.inner
            .table(table)?
            .into_iter()
            .map(|row| {
                let mut object = serde_json::Map::with_capacity(row.columns().len());
                for (column, value) in row.iter() {
                    object.insert(column.to_owned(), json_value(value, table, column)?);
                }
                serde_json::from_value(serde_json::Value::Object(object))
                    .map_err(SqlReaderError::from)
            })
            .collect()
    }
}

/// Consumer adapter: sage-plus-tdf rows keep SQLite storage types. JSON has no
/// non-finite numbers or bytes, so those values fail the table, as the previous
/// JSON-row reader did, instead of being replaced.
fn json_value(
    value: &sage_plus_tdf::SqlValue,
    table: &str,
    column: &str,
) -> Result<serde_json::Value, SqlReaderError> {
    use sage_plus_tdf::SqlValue;
    Ok(match value {
        SqlValue::Null => serde_json::Value::Null,
        SqlValue::Integer(n) => serde_json::Value::from(*n),
        SqlValue::Real(x) => serde_json::Number::from_f64(*x)
            .map(serde_json::Value::Number)
            .ok_or_else(|| SqlReaderError::UnrepresentableValue {
                table: table.to_owned(),
                column: column.to_owned(),
            })?,
        SqlValue::Text(text) => serde_json::Value::String(text.clone()),
        SqlValue::Blob(_) => {
            return Err(SqlReaderError::UnrepresentableValue {
                table: table.to_owned(),
                column: column.to_owned(),
            });
        }
    })
}

pub(crate) trait ReadableSqlTable: for<'de> Deserialize<'de> {
    fn table_name() -> &'static str;

    fn from_sql_reader(reader: &SqlReader) -> Result<Vec<Self>, SqlReaderError>
    where
        Self: Sized,
    {
        Ok(reader.read_table::<Self>(Self::table_name())?)
    }
}

pub(crate) trait ReadableSqlHashMap {
    fn table_name() -> &'static str;

    fn from_sql_reader(reader: &SqlReader) -> Result<HashMap<String, String>, SqlReaderError>
    where
        Self: Sized,
    {
        #[derive(Deserialize)]
        struct KvRow {
            #[serde(rename = "Key")]
            key: String,
            #[serde(rename = "Value")]
            value: String,
        }
        let rows = reader.read_table::<KvRow>(Self::table_name())?;
        Ok(rows.into_iter().map(|r| (r.key, r.value)).collect())
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SqlReaderError {
    #[error("{0}")]
    TDFPathError(#[from] TDFPathError),
    #[error("{0}")]
    Native(#[from] sage_plus_tdf::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("TDF table {table} column {column} holds a non-finite REAL or BLOB value")]
    UnrepresentableValue { table: String, column: String },
}

impl std::fmt::Debug for SqlReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqlReader").finish_non_exhaustive()
    }
}
