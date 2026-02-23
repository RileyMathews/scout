use crate::model::{ColumnInfo, ForeignKeyEdge, SchemaGraph, Table, TableRef};
use anyhow::{Context, Result};
use postgres::{Client, Config, NoTls};
use std::collections::HashMap;
use std::env;

pub fn connect(database_url: Option<&str>) -> Result<Client> {
    if let Some(url) = database_url {
        return Client::connect(url, NoTls).context("failed to connect using DATABASE_URL");
    }

    if let Ok(url) = env::var("DATABASE_URL") {
        return Client::connect(&url, NoTls).context("failed to connect using DATABASE_URL");
    }

    let host = env::var("PGHOST").unwrap_or_else(|_| "localhost".to_string());
    let port = env::var("PGPORT")
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(5432);
    let user = env::var("PGUSER").unwrap_or_else(|_| "postgres".to_string());
    let password = env::var("PGPASSWORD").unwrap_or_default();
    let dbname = env::var("PGDATABASE").unwrap_or_else(|_| "postgres".to_string());

    let mut cfg = Config::new();
    cfg.host(&host)
        .port(port)
        .user(&user)
        .dbname(&dbname)
        .password(password);

    cfg.connect(NoTls).with_context(|| {
        format!("failed to connect to postgres at {host}:{port}/{dbname} as {user}")
    })
}

pub fn load_schema_graph(client: &mut Client, schema: &str) -> Result<SchemaGraph> {
    let tables = load_tables(client, schema)?;
    let foreign_keys = load_foreign_keys(client, schema)?;
    Ok(SchemaGraph {
        tables,
        foreign_keys,
    })
}

fn load_tables(client: &mut Client, schema: &str) -> Result<Vec<Table>> {
    let table_rows = client.query(
        "
        SELECT table_schema, table_name
        FROM information_schema.tables
        WHERE table_schema = $1
          AND table_type = 'BASE TABLE'
        ORDER BY table_name
        ",
        &[&schema],
    )?;

    let column_rows = client.query(
        "
        SELECT
            n.nspname AS table_schema,
            c.relname AS table_name,
            a.attname AS column_name,
            format_type(a.atttypid, a.atttypmod) AS data_type,
            NOT a.attnotnull AS is_nullable,
            pg_get_expr(d.adbin, d.adrelid) AS column_default,
            EXISTS (
                SELECT 1
                FROM pg_index i
                WHERE i.indrelid = c.oid
                  AND i.indisprimary
                  AND a.attnum = ANY(i.indkey)
            ) AS is_primary_key,
            a.attnum AS ordinal_position
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        JOIN pg_attribute a ON a.attrelid = c.oid
        LEFT JOIN pg_attrdef d ON d.adrelid = c.oid AND d.adnum = a.attnum
        WHERE c.relkind = 'r'
          AND n.nspname = $1
          AND a.attnum > 0
          AND NOT a.attisdropped
        ORDER BY c.relname, a.attnum
        ",
        &[&schema],
    )?;

    let mut columns_by_table: HashMap<(String, String), Vec<ColumnInfo>> = HashMap::new();
    for row in column_rows {
        let key = (
            row.get::<_, String>("table_schema"),
            row.get::<_, String>("table_name"),
        );
        columns_by_table.entry(key).or_default().push(ColumnInfo {
            name: row.get("column_name"),
            data_type: row.get("data_type"),
            is_nullable: row.get("is_nullable"),
            default: row.get("column_default"),
            is_primary_key: row.get("is_primary_key"),
            ordinal_position: row.get("ordinal_position"),
        });
    }

    let mut tables = Vec::with_capacity(table_rows.len());
    for row in table_rows {
        let table_schema: String = row.get("table_schema");
        let table_name: String = row.get("table_name");
        let key = (table_schema.clone(), table_name.clone());
        tables.push(Table {
            id: TableRef::new(table_schema, table_name),
            columns: columns_by_table.remove(&key).unwrap_or_default(),
        });
    }

    Ok(tables)
}

fn load_foreign_keys(client: &mut Client, schema: &str) -> Result<Vec<ForeignKeyEdge>> {
    let rows = client.query(
        "
        SELECT
            src_ns.nspname AS from_schema,
            src.relname AS from_table,
            con.conname AS constraint_name,
            src_col.attname AS from_column,
            dst_ns.nspname AS to_schema,
            dst.relname AS to_table,
            dst_col.attname AS to_column,
            src_keys.pos AS column_position,
            CASE con.confdeltype
                WHEN 'a' THEN 'NO ACTION'
                WHEN 'r' THEN 'RESTRICT'
                WHEN 'c' THEN 'CASCADE'
                WHEN 'n' THEN 'SET NULL'
                WHEN 'd' THEN 'SET DEFAULT'
                ELSE 'UNKNOWN'
            END AS on_delete,
            CASE con.confupdtype
                WHEN 'a' THEN 'NO ACTION'
                WHEN 'r' THEN 'RESTRICT'
                WHEN 'c' THEN 'CASCADE'
                WHEN 'n' THEN 'SET NULL'
                WHEN 'd' THEN 'SET DEFAULT'
                ELSE 'UNKNOWN'
            END AS on_update
        FROM pg_constraint con
        JOIN pg_class src ON src.oid = con.conrelid
        JOIN pg_namespace src_ns ON src_ns.oid = src.relnamespace
        JOIN pg_class dst ON dst.oid = con.confrelid
        JOIN pg_namespace dst_ns ON dst_ns.oid = dst.relnamespace
        JOIN unnest(con.conkey) WITH ORDINALITY AS src_keys(attnum, pos) ON TRUE
        JOIN unnest(con.confkey) WITH ORDINALITY AS dst_keys(attnum, pos)
            ON dst_keys.pos = src_keys.pos
        JOIN pg_attribute src_col
            ON src_col.attrelid = src.oid
           AND src_col.attnum = src_keys.attnum
        JOIN pg_attribute dst_col
            ON dst_col.attrelid = dst.oid
           AND dst_col.attnum = dst_keys.attnum
        WHERE con.contype = 'f'
          AND src_ns.nspname = $1
        ORDER BY src.relname, con.conname, src_keys.pos
        ",
        &[&schema],
    )?;

    let mut edges: Vec<ForeignKeyEdge> = Vec::new();
    for row in rows {
        let from_schema: String = row.get("from_schema");
        let from_table: String = row.get("from_table");
        let to_schema: String = row.get("to_schema");
        let to_table: String = row.get("to_table");
        let constraint_name: String = row.get("constraint_name");
        let from_column: String = row.get("from_column");
        let to_column: String = row.get("to_column");
        let on_delete: String = row.get("on_delete");
        let on_update: String = row.get("on_update");

        let needs_new_edge = edges
            .last()
            .map(|last| {
                !(last.constraint_name == constraint_name
                    && last.from_table.schema == from_schema
                    && last.from_table.name == from_table)
            })
            .unwrap_or(true);

        if needs_new_edge {
            edges.push(ForeignKeyEdge {
                constraint_name,
                from_table: TableRef::new(from_schema, from_table),
                from_columns: vec![from_column],
                to_table: TableRef::new(to_schema, to_table),
                to_columns: vec![to_column],
                on_delete,
                on_update,
            });
        } else if let Some(edge) = edges.last_mut() {
            edge.from_columns.push(from_column);
            edge.to_columns.push(to_column);
        }
    }

    Ok(edges)
}
