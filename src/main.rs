mod commands;
mod db;
mod model;
mod tui;

use anyhow::Result;
use clap::{Parser, ValueEnum};
use commands::dev;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Pretty,
    Json,
}

#[derive(Debug, Parser)]
#[command(name = "scout", version, about = "Postgres schema explorer")]
struct Cli {
    #[arg(long, env = "DATABASE_URL")]
    database_url: Option<String>,

    #[arg(long, env = "PGSCHEMA", default_value = "public")]
    schema: String,

    #[arg(long, value_enum, default_value = "pretty")]
    format: OutputFormat,

    #[arg(long)]
    dev_list_tables: bool,

    #[arg(long)]
    dev_fk_graph: bool,

    #[arg(long, value_name = "TABLE")]
    dev_table: Option<String>,

    #[arg(long, value_name = "TABLE")]
    dev_join_path_from: Option<String>,

    #[arg(long, value_name = "TABLE")]
    dev_join_path_to: Option<String>,

    #[arg(long)]
    tui: bool,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let has_dev_action = cli.dev_list_tables
        || cli.dev_fk_graph
        || cli.dev_table.is_some()
        || cli.dev_join_path_from.is_some()
        || cli.dev_join_path_to.is_some();

    let mut client = db::connect(cli.database_url.as_deref())?;
    let graph = db::load_schema_graph(&mut client, &cli.schema)?;

    if cli.tui || !has_dev_action {
        tui::run(&graph)
    } else {
        dev::run(&cli, &graph)
    }
}

impl From<OutputFormat> for dev::OutputFormat {
    fn from(value: OutputFormat) -> Self {
        match value {
            OutputFormat::Pretty => dev::OutputFormat::Pretty,
            OutputFormat::Json => dev::OutputFormat::Json,
        }
    }
}
