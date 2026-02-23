use crate::model::{ColumnInfo, ForeignKeyEdge, SchemaGraph, Table, TableRef};
use anyhow::{Context, Result};
use postgres::{Client, Config, NoTls};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct ConnectOptions<'a> {
    pub host: Option<&'a str>,
    pub port: Option<u16>,
    pub username: Option<&'a str>,
    pub dbname: Option<&'a str>,
    pub no_password: bool,
    pub prompt_password: bool,
}

pub fn connect(options: ConnectOptions<'_>) -> Result<Client> {
    if let Some(dbname) = options.dbname
        && looks_like_conninfo(dbname)
    {
        return connect_with_conninfo(dbname, &options);
    }

    let mut params = resolve_connection_params(&options)?;

    if options.prompt_password {
        params.password = Some(prompt_password(params.username.as_deref())?);
    }

    let mut cfg = config_from_params(&params);

    match cfg.connect(NoTls) {
        Ok(client) => Ok(client),
        Err(err)
            if should_retry_with_password(&err)
                && !options.no_password
                && !options.prompt_password =>
        {
            let password = prompt_password(params.username.as_deref())?;
            cfg.password(password);
            cfg.connect(NoTls)
                .with_context(|| connection_error_context(&params))
        }
        Err(err) => Err(err).with_context(|| connection_error_context(&params)),
    }
}

fn connect_with_conninfo(conninfo: &str, options: &ConnectOptions<'_>) -> Result<Client> {
    let mut cfg: Config = conninfo
        .parse()
        .with_context(|| format!("failed to parse connection string: {conninfo}"))?;

    if options.prompt_password {
        let username = options
            .username
            .map(str::to_owned)
            .or_else(|| env_var("PGUSER"))
            .or_else(|| env_var("USER"));
        let password = prompt_password(username.as_deref())?;
        cfg.password(password);
    }

    match cfg.connect(NoTls) {
        Ok(client) => Ok(client),
        Err(err)
            if should_retry_with_password(&err)
                && !options.no_password
                && !options.prompt_password =>
        {
            let username = options
                .username
                .map(str::to_owned)
                .or_else(|| env_var("PGUSER"))
                .or_else(|| env_var("USER"));
            let password = prompt_password(username.as_deref())?;
            cfg.password(password);
            cfg.connect(NoTls)
                .with_context(|| "failed to connect using provided conninfo".to_string())
        }
        Err(err) => Err(err).with_context(|| "failed to connect using provided conninfo".to_string()),
    }
}

fn looks_like_conninfo(value: &str) -> bool {
    value.starts_with("postgres://")
        || value.starts_with("postgresql://")
        || value.contains('=')
}

#[derive(Debug, Clone)]
struct ConnectionParams {
    host: Option<String>,
    hostaddr: Option<String>,
    port: u16,
    username: Option<String>,
    dbname: String,
    password: Option<String>,
    options: Option<String>,
    connect_timeout: Option<Duration>,
    application_name: Option<String>,
}

fn resolve_connection_params(options: &ConnectOptions<'_>) -> Result<ConnectionParams> {
    let env_service = env_var("PGSERVICE");
    let service = parse_service(env_service.as_deref())?;

    let default_user = env::var("USER")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "postgres".to_string());

    let username = options
        .username
        .map(str::to_owned)
        .or_else(|| service.get("user").cloned())
        .or_else(|| env_var("PGUSER"))
        .unwrap_or(default_user);

    let dbname = options
        .dbname
        .map(str::to_owned)
        .or_else(|| service.get("dbname").cloned())
        .or_else(|| env_var("PGDATABASE"))
        .unwrap_or_else(|| username.clone());

    let host = options
        .host
        .map(str::to_owned)
        .or_else(|| service.get("host").cloned())
        .or_else(|| env_var("PGHOST"));

    let hostaddr = service
        .get("hostaddr")
        .cloned()
        .or_else(|| env_var("PGHOSTADDR"));

    let port = options
        .port
        .or_else(|| service.get("port").and_then(|v| v.parse::<u16>().ok()))
        .or_else(|| env_var("PGPORT").and_then(|v| v.parse::<u16>().ok()))
        .unwrap_or(5432);

    let mut password = service
        .get("password")
        .cloned()
        .or_else(|| env_var("PGPASSWORD"));
    if password.is_none() {
        password = password_from_pgpass(
            host.as_deref(),
            port,
            &dbname,
            &username,
            hostaddr.as_deref(),
        )?;
    }

    let options_string = service
        .get("options")
        .cloned()
        .or_else(|| env_var("PGOPTIONS"));
    let application_name = service
        .get("application_name")
        .cloned()
        .or_else(|| env_var("PGAPPNAME"));
    let connect_timeout = service
        .get("connect_timeout")
        .cloned()
        .or_else(|| env_var("PGCONNECT_TIMEOUT"))
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_secs);

    Ok(ConnectionParams {
        host,
        hostaddr,
        port,
        username: Some(username),
        dbname,
        password,
        options: options_string,
        connect_timeout,
        application_name,
    })
}

fn config_from_params(params: &ConnectionParams) -> Config {
    let mut cfg = Config::new();

    if let Some(host) = &params.host {
        cfg.host(host);
    }
    if let Some(hostaddr) = &params.hostaddr
        && let Ok(parsed) = hostaddr.parse::<IpAddr>()
    {
        cfg.hostaddr(parsed);
    }
    cfg.port(params.port);
    if let Some(username) = &params.username {
        cfg.user(username);
    }
    cfg.dbname(&params.dbname);
    if let Some(password) = &params.password {
        cfg.password(password);
    }
    if let Some(options) = &params.options {
        cfg.options(options);
    }
    if let Some(connect_timeout) = params.connect_timeout {
        cfg.connect_timeout(connect_timeout);
    }
    if let Some(application_name) = &params.application_name {
        cfg.application_name(application_name);
    }

    cfg
}

fn connection_error_context(params: &ConnectionParams) -> String {
    let user = params.username.as_deref().unwrap_or("(default)");
    let host = params.host.as_deref().unwrap_or("(default)");
    format!(
        "failed to connect to postgres at {host}:{}/{} as {user}",
        params.port, params.dbname
    )
}

fn should_retry_with_password(err: &postgres::Error) -> bool {
    let message = err.to_string().to_ascii_lowercase();
    message.contains("no password supplied")
        || message.contains("password authentication failed")
        || message.contains("fe_sendauth")
}

fn prompt_password(username: Option<&str>) -> Result<String> {
    let label = username.unwrap_or("postgres");
    print!("Password for user {label}: ");
    io::stdout().flush().context("failed to flush stdout")?;
    let password = rpassword::read_password().context("failed to read password")?;
    Ok(password)
}

fn env_var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.trim().is_empty())
}

fn parse_service(service_name: Option<&str>) -> Result<HashMap<String, String>> {
    let Some(service_name) = service_name else {
        return Ok(HashMap::new());
    };

    let Some(path) = service_file_path() else {
        return Ok(HashMap::new());
    };

    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(_) => return Ok(HashMap::new()),
    };

    Ok(parse_service_from_contents(&contents, service_name))
}

fn service_file_path() -> Option<PathBuf> {
    if let Some(path) = env_var("PGSERVICEFILE") {
        return Some(PathBuf::from(path));
    }

    let home = env::var("HOME").ok()?;
    Some(Path::new(&home).join(".pg_service.conf"))
}

fn parse_service_from_contents(contents: &str, service_name: &str) -> HashMap<String, String> {
    let mut current_section = String::new();
    let mut values = HashMap::new();

    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            current_section = line[1..line.len() - 1].trim().to_string();
            continue;
        }

        if current_section != service_name {
            continue;
        }

        if let Some((key, value)) = line.split_once('=') {
            values.insert(key.trim().to_string(), value.trim().to_string());
        }
    }

    values
}

fn password_from_pgpass(
    host: Option<&str>,
    port: u16,
    dbname: &str,
    username: &str,
    hostaddr: Option<&str>,
) -> Result<Option<String>> {
    let Some(path) = pgpass_path() else {
        return Ok(None);
    };

    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(_) => return Ok(None),
    };

    let normalized_host = host
        .or(hostaddr)
        .map(str::to_owned)
        .unwrap_or_else(|| "localhost".to_string());
    let normalized_port = port.to_string();

    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let fields = parse_pgpass_line(line);
        if fields.len() != 5 {
            continue;
        }

        if pgpass_matches(&fields[0], &normalized_host)
            && pgpass_matches(&fields[1], &normalized_port)
            && pgpass_matches(&fields[2], dbname)
            && pgpass_matches(&fields[3], username)
        {
            return Ok(Some(fields[4].clone()));
        }
    }

    Ok(None)
}

fn pgpass_path() -> Option<PathBuf> {
    if let Some(path) = env_var("PGPASSFILE") {
        return Some(PathBuf::from(path));
    }

    let home = env::var("HOME").ok()?;
    Some(Path::new(&home).join(".pgpass"))
}

fn parse_pgpass_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut escaped = false;

    for ch in line.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }

        if ch == '\\' {
            escaped = true;
            continue;
        }

        if ch == ':' {
            fields.push(current);
            current = String::new();
            continue;
        }

        current.push(ch);
    }

    fields.push(current);
    fields
}

fn pgpass_matches(pattern: &str, value: &str) -> bool {
    pattern == "*" || pattern == value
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

#[cfg(test)]
mod tests {
    use super::{parse_pgpass_line, parse_service_from_contents, pgpass_matches};

    #[test]
    fn parse_pgpass_line_handles_escaped_colons_and_backslashes() {
        let fields = parse_pgpass_line(r"db\:host:5432:app:alice:pa\\ss\:word");
        assert_eq!(
            fields,
            vec!["db:host", "5432", "app", "alice", r"pa\ss:word"]
        );
    }

    #[test]
    fn parse_service_from_contents_reads_selected_section() {
        let service = parse_service_from_contents(
            "[dev]\nhost=127.0.0.1\nport=5433\n[prod]\nhost=db.internal\n",
            "prod",
        );
        assert_eq!(service.get("host").map(String::as_str), Some("db.internal"));
        assert!(!service.contains_key("port"));
    }

    #[test]
    fn pgpass_matches_supports_wildcards() {
        assert!(pgpass_matches("*", "anything"));
        assert!(pgpass_matches("5432", "5432"));
        assert!(!pgpass_matches("5432", "5433"));
    }
}
