use crate::model::{ForeignKeyEdge, SchemaGraph, TableView};
use anyhow::{Result, bail};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub enum OutputFormat {
    Pretty,
    Json,
}

pub fn run(cli: &crate::Cli, graph: &SchemaGraph) -> Result<()> {
    let format: OutputFormat = cli.format.into();

    if cli.dev_list_tables {
        output_table_list(graph, format)?;
    }

    if cli.dev_fk_graph {
        output_fk_graph(graph, format)?;
    }

    if let Some(table) = &cli.dev_table {
        let table_view = graph
            .table_view(&cli.schema, table)
            .ok_or_else(|| anyhow::anyhow!("table {}.{} not found", cli.schema, table))?;
        output_table_view(graph, &table_view, format)?;
    }

    if !cli.dev_list_tables && !cli.dev_fk_graph && cli.dev_table.is_none() {
        bail!("no dev action selected");
    }

    Ok(())
}

fn output_table_list(graph: &SchemaGraph, format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Pretty => {
            println!("Tables:");
            for table in &graph.tables {
                println!("- {}", table.id.display_name());
            }
        }
        OutputFormat::Json => {
            let names: Vec<String> = graph.tables.iter().map(|t| t.id.display_name()).collect();
            println!("{}", serde_json::to_string_pretty(&names)?);
        }
    }
    Ok(())
}

fn output_fk_graph(graph: &SchemaGraph, format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Pretty => {
            println!("Foreign key graph:");
            for fk in &graph.foreign_keys {
                println!(
                    "- {} ({}) -> {} ({}) [{}; on_delete={}, on_update={}]",
                    fk.from_table.display_name(),
                    fk.from_columns.join(", "),
                    fk.to_table.display_name(),
                    fk.to_columns.join(", "),
                    fk.constraint_name,
                    fk.on_delete,
                    fk.on_update
                );
            }
        }
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&graph.foreign_keys)?);
        }
    }
    Ok(())
}

fn output_table_view(
    graph: &SchemaGraph,
    table_view: &TableView,
    format: OutputFormat,
) -> Result<()> {
    match format {
        OutputFormat::Pretty => {
            let fk_targets =
                graph.fk_column_targets(&table_view.table.id.schema, &table_view.table.id.name);

            println!("Table: {}", table_view.table.id.display_name());
            println!("Columns:");
            for col in &table_view.table.columns {
                let mut tags = Vec::new();
                if col.is_primary_key {
                    tags.push("pk".to_string());
                }
                if let Some(targets) = fk_targets.get(&col.name) {
                    let mut by_table: BTreeMap<String, usize> = BTreeMap::new();
                    for t in targets {
                        *by_table.entry(t.display_name()).or_insert(0) += 1;
                    }
                    let list: Vec<String> = by_table.keys().cloned().collect();
                    tags.push(format!("fk -> {}", list.join(", ")));
                }

                let nullability = if col.is_nullable {
                    "nullable"
                } else {
                    "not null"
                };
                if tags.is_empty() {
                    println!("- {}: {} ({})", col.name, col.data_type, nullability);
                } else {
                    println!(
                        "- {}: {} ({}) [{}]",
                        col.name,
                        col.data_type,
                        nullability,
                        tags.join("; ")
                    );
                }
            }

            println!("References:");
            print_edges(&table_view.outbound_fks);
            println!("Referenced by:");
            print_edges(&table_view.inbound_fks);
        }
        OutputFormat::Json => {
            println!("{}", serde_json::to_string_pretty(table_view)?);
        }
    }

    Ok(())
}

fn print_edges(edges: &[ForeignKeyEdge]) {
    if edges.is_empty() {
        println!("- (none)");
        return;
    }

    for fk in edges {
        println!(
            "- {} ({}) -> {} ({}) [{}; on_delete={}, on_update={}]",
            fk.from_table.display_name(),
            fk.from_columns.join(", "),
            fk.to_table.display_name(),
            fk.to_columns.join(", "),
            fk.constraint_name,
            fk.on_delete,
            fk.on_update
        );
    }
}
