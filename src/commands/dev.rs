use crate::model::{ForeignKeyEdge, SchemaGraph, TableRef, TableView};
use anyhow::{Result, anyhow, bail};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy)]
pub enum OutputFormat {
    Pretty,
    Json,
}

pub fn run(cli: &crate::Cli, graph: &SchemaGraph) -> Result<()> {
    let format: OutputFormat = cli.format.into();
    let has_join_path_from = cli.dev_join_path_from.is_some();
    let has_join_path_to = cli.dev_join_path_to.is_some();

    if has_join_path_from ^ has_join_path_to {
        bail!("--dev-join-path-from and --dev-join-path-to must be used together");
    }

    if cli.dev_list_tables {
        output_table_list(graph, format)?;
    }

    if cli.dev_fk_graph {
        output_fk_graph(graph, format)?;
    }

    if let Some(table) = &cli.dev_table {
        let table_view = graph
            .table_view(&cli.schema, table)
            .ok_or_else(|| anyhow!("table {}.{} not found", cli.schema, table))?;
        output_table_view(graph, &table_view, format)?;
    }

    if let (Some(from), Some(to)) = (&cli.dev_join_path_from, &cli.dev_join_path_to) {
        output_join_path(graph, &cli.schema, from, to, format)?;
    }

    if !cli.dev_list_tables
        && !cli.dev_fk_graph
        && cli.dev_table.is_none()
        && !has_join_path_from
        && !has_join_path_to
    {
        bail!("no dev action selected");
    }

    Ok(())
}

fn output_join_path(
    graph: &SchemaGraph,
    schema: &str,
    from: &str,
    to: &str,
    format: OutputFormat,
) -> Result<()> {
    let from_ref = TableRef::new(schema, from);
    let to_ref = TableRef::new(schema, to);

    graph
        .find_table(schema, from)
        .ok_or_else(|| anyhow!("table {}.{} not found", schema, from))?;
    graph
        .find_table(schema, to)
        .ok_or_else(|| anyhow!("table {}.{} not found", schema, to))?;

    let paths = graph.join_paths(&from_ref, &to_ref);

    match format {
        OutputFormat::Pretty => {
            println!(
                "Join paths from {} to {}:",
                from_ref.display_name(),
                to_ref.display_name()
            );
            if let Some(paths) = paths {
                for (idx, path) in paths.iter().enumerate() {
                    let rendered = path
                        .iter()
                        .map(|table| table.display_name())
                        .collect::<Vec<_>>()
                        .join(" -> ");
                    println!("- option {}: {}", idx + 1, rendered);
                }
            } else {
                println!("- (no path found)");
            }
        }
        OutputFormat::Json => {
            let path_names: Vec<Vec<String>> = paths
                .unwrap_or_default()
                .into_iter()
                .map(|path| path.into_iter().map(|t| t.display_name()).collect())
                .collect();
            let payload = serde_json::json!({
                "from": from_ref.display_name(),
                "to": to_ref.display_name(),
                "found": !path_names.is_empty(),
                "paths": path_names,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
        }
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
