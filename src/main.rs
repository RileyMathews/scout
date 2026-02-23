mod commands;
mod db;
mod model;
mod tui;

use anyhow::Result;
use clap::{ArgAction, Parser, ValueEnum};
use commands::dev;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Pretty,
    Json,
}

#[derive(Debug, Parser)]
#[command(
    name = "scout",
    version,
    about = "Postgres schema explorer",
    disable_help_flag = true
)]
struct Cli {
    #[arg(short = 'h', long = "host")]
    host: Option<String>,

    #[arg(short = 'p', long = "port")]
    port: Option<u16>,

    #[arg(short = 'U', long = "username")]
    username: Option<String>,

    #[arg(short = 'd', long = "dbname")]
    dbname: Option<String>,

    #[arg(short = 'w', long = "no-password")]
    no_password: bool,

    #[arg(short = 'W', long = "password", conflicts_with = "no_password")]
    password: bool,

    #[arg(value_name = "DBNAME")]
    positional_dbname: Option<String>,

    #[arg(value_name = "USERNAME")]
    positional_username: Option<String>,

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

    #[arg(short = '?', long = "help", action = ArgAction::Help)]
    help: Option<bool>,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let dbname = cli.dbname.as_deref().or(cli.positional_dbname.as_deref());
    let username = cli
        .username
        .as_deref()
        .or(cli.positional_username.as_deref());

    let has_dev_action = cli.dev_list_tables
        || cli.dev_fk_graph
        || cli.dev_table.is_some()
        || cli.dev_join_path_from.is_some()
        || cli.dev_join_path_to.is_some();

    let mut client = db::connect(db::ConnectOptions {
        host: cli.host.as_deref(),
        port: cli.port,
        username,
        dbname,
        no_password: cli.no_password,
        prompt_password: cli.password,
    })?;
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
