use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct TableRef {
    pub schema: String,
    pub name: String,
}

impl TableRef {
    pub fn new(schema: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            schema: schema.into(),
            name: name.into(),
        }
    }

    pub fn display_name(&self) -> String {
        format!("{}.{}", self.schema, self.name)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub is_nullable: bool,
    pub default: Option<String>,
    pub is_primary_key: bool,
    pub ordinal_position: i16,
}

#[derive(Debug, Clone, Serialize)]
pub struct Table {
    pub id: TableRef,
    pub columns: Vec<ColumnInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ForeignKeyEdge {
    pub constraint_name: String,
    pub from_table: TableRef,
    pub from_columns: Vec<String>,
    pub to_table: TableRef,
    pub to_columns: Vec<String>,
    pub on_delete: String,
    pub on_update: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableView {
    pub table: Table,
    pub outbound_fks: Vec<ForeignKeyEdge>,
    pub inbound_fks: Vec<ForeignKeyEdge>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SchemaGraph {
    pub tables: Vec<Table>,
    pub foreign_keys: Vec<ForeignKeyEdge>,
}

impl SchemaGraph {
    pub fn find_table(&self, schema: &str, table: &str) -> Option<&Table> {
        self.tables
            .iter()
            .find(|t| t.id.schema == schema && t.id.name == table)
    }

    pub fn outbound_fks(&self, schema: &str, table: &str) -> Vec<ForeignKeyEdge> {
        self.foreign_keys
            .iter()
            .filter(|fk| fk.from_table.schema == schema && fk.from_table.name == table)
            .cloned()
            .collect()
    }

    pub fn inbound_fks(&self, schema: &str, table: &str) -> Vec<ForeignKeyEdge> {
        self.foreign_keys
            .iter()
            .filter(|fk| fk.to_table.schema == schema && fk.to_table.name == table)
            .cloned()
            .collect()
    }

    pub fn table_view(&self, schema: &str, table: &str) -> Option<TableView> {
        let table = self.find_table(schema, table)?.clone();
        Some(TableView {
            outbound_fks: self.outbound_fks(schema, table.id.name.as_str()),
            inbound_fks: self.inbound_fks(schema, table.id.name.as_str()),
            table,
        })
    }

    pub fn fk_column_targets(&self, schema: &str, table: &str) -> HashMap<String, Vec<TableRef>> {
        let mut targets: HashMap<String, Vec<TableRef>> = HashMap::new();
        for fk in self
            .foreign_keys
            .iter()
            .filter(|fk| fk.from_table.schema == schema && fk.from_table.name == table)
        {
            for col in &fk.from_columns {
                targets
                    .entry(col.clone())
                    .or_default()
                    .push(fk.to_table.clone());
            }
        }
        targets
    }
}
