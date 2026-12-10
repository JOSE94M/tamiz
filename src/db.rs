//! `tamiz db`: lectura de SQLite sin SQL del usuario. Contrato y decisiones en
//! `docs/DB.md`. El archivo es hostil: puede traer vistas, esquemas falsos y datos dañados.

use crate::doc::{Block, Doc, Node};
use crate::error::{Code, Res, TzError};
use crate::formats::SQLITE_MAGIC;
use rusqlite::config::DbConfig;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, ErrorCode, OpenFlags, params_from_iter};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Texto máximo leído de la base, contando nombres.
const MAX_TEXT: usize = 8 << 20;
const MAX_WHERE: usize = 16;
const LIST: &str = "run `tamiz db FILE` to list tables and columns";
const WHERE_HELP: &str = "use one `COLUMN OP VALUE` per --where (= != < <= > >= or ~ for contains) or `COLUMN is [not] null`; quote values containing and/or with single quotes; repeat --where to require several";

#[derive(clap::Args)]
pub struct Query {
    /// Table to read. Without it, list tables and columns.
    #[arg(long)]
    table: Option<String>,
    /// Comma-separated columns (default: all).
    #[arg(long, requires = "table", value_delimiter = ',')]
    columns: Vec<String>,
    /// `COLUMN OP VALUE` with = != < <= > >= ~ (contains), or `COLUMN is [not] null`. Repeatable (and).
    #[arg(long = "where", requires = "table", value_name = "COND")]
    conds: Vec<String>,
    /// Sort by a column; prefix it with `-` for descending.
    #[arg(long, requires = "table", allow_hyphen_values = true)]
    order: Option<String>,
    #[arg(long, requires = "table", default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=10_000))]
    limit: u32,
    #[arg(long, requires = "table", default_value_t = 0)]
    offset: u32,
}

struct Column {
    name: String,
    decl: String,
    key: bool,
}

/// Documento con una tabla y, si quedan filas, el `--offset` siguiente.
pub fn read(path: &str, q: &Query) -> Res<(Doc, Option<u64>)> {
    let mut conn = open(path)?;
    let mut budget = MAX_TEXT;
    let (name, rows, next) = match &q.table {
        None => (None, list(&conn, &mut budget)?, None),
        Some(wanted) => {
            let (table, rows, next) = select(&mut conn, wanted, q, &mut budget)?;
            (Some(table), rows, next)
        }
    };
    let mut doc = Doc::new("sqlite", "application/vnd.sqlite3");
    doc.nodes.push(Node::new(Block::Table { name, rows }));
    Ok((doc, next))
}

fn io_err(e: std::io::Error) -> TzError {
    TzError::new(
        Code::Io,
        format!("cannot read the database: {}", e.kind()),
        "check that the path exists and is readable",
    )
}

/// Traduce sin copiar el mensaje de SQLite, que puede citar la base.
fn sql_err(e: rusqlite::Error) -> TzError {
    match e.sqlite_error_code() {
        Some(ErrorCode::OutOfMemory | ErrorCode::TooBig) => TzError::new(
            Code::Limit,
            "memory limit exceeded while reading the database",
            "select fewer --columns, lower --limit or raise --max-mem-mb",
        ),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => TzError::new(
            Code::Io,
            "the database is locked by another process",
            "retry later",
        ),
        Some(
            ErrorCode::CannotOpen
            | ErrorCode::ReadOnly
            | ErrorCode::SystemIoFailure
            | ErrorCode::PermissionDenied,
        ) => TzError::new(
            Code::Io,
            "cannot open the database read-only",
            "it may need recovery or be in use: ask its owner for a closed copy",
        ),
        Some(ErrorCode::AuthorizationForStatementDenied) => TzError::new(
            Code::Unsupported,
            "reading this table requires running code stored in the database",
            "read another table",
        ),
        _ => TzError::parse("the database is corrupt or its schema is malformed"),
    }
}

fn open(path: &str) -> Res<Connection> {
    // Absoluta y sin enlaces: los archivos -wal y -shm están junto al real.
    let real = Path::new(path).canonicalize().map_err(io_err)?;
    if !real.is_file() {
        return Err(TzError::new(
            Code::Io,
            "not a regular file",
            "pass a SQLite file",
        ));
    }
    let mut head = Vec::new();
    std::fs::File::open(&real)
        .and_then(|f| f.take(20).read_to_end(&mut head))
        .map_err(io_err)?;
    if head.is_empty() {
        return Err(empty());
    }
    if !head.starts_with(SQLITE_MAGIC) || head.len() < 20 {
        return Err(TzError::new(
            Code::Unsupported,
            "not a SQLite 3 database (or it is encrypted)",
            "use `tamiz FILE` for documents; tamiz never handles passwords",
        ));
    }
    let wal_mode = head[18] == 2 || head[19] == 2;
    let mode = if !wal_mode {
        "mode=ro"
    } else if size(&real, "-wal") == 0 {
        "mode=ro&immutable=1"
    } else if beside(&real, "-shm").exists() {
        "mode=ro&readonly_shm=1"
    } else {
        return Err(TzError::new(
            Code::Io,
            "the database has changes pending in its -wal file",
            "ask its owner to close it cleanly or export a copy; the pending data would be missing",
        ));
    };
    let conn = Connection::open_with_flags(
        format!("file:{}?{mode}", uri_path(&real)?),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(sql_err)?;
    let setup = || -> rusqlite::Result<()> {
        conn.busy_timeout(std::time::Duration::from_secs(1))?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
        conn.execute_batch(
            "PRAGMA temp_store=MEMORY; PRAGMA cell_size_check=ON; PRAGMA query_only=ON; BEGIN",
        )
    };
    setup().map_err(sql_err)?;
    Ok(conn)
}

fn beside(db: &Path, suffix: &str) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn size(db: &Path, suffix: &str) -> u64 {
    std::fs::metadata(beside(db, suffix)).map_or(0, |m| m.len())
}

/// La ruta no puede añadir parámetros a la URI.
fn uri_path(path: &Path) -> Res<String> {
    let path = path.to_str().ok_or_else(|| {
        TzError::new(
            Code::Args,
            "the path is not valid UTF-8",
            "rename the file or its folder",
        )
    })?;
    Ok(path
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'_' | b'-' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect())
}

fn empty() -> TzError {
    TzError::new(Code::Empty, "the database has no tables", "skip it")
}

fn spend(budget: &mut usize, bytes: usize) -> Res<()> {
    *budget = budget.checked_sub(bytes).ok_or_else(|| {
        TzError::new(
            Code::Limit,
            "the selection holds more than 8 MiB of text",
            "select fewer --columns or lower --limit",
        )
    })?;
    Ok(())
}

/// Nombre y clase, por orden alfabético. La columna `type` puede mentir: manda el
/// texto SQL, que es lo que SQLite ejecuta al cargar el esquema.
fn tables(conn: &Connection, budget: &mut usize) -> Res<Vec<(String, &'static str)>> {
    let mut st = conn
        .prepare(
            "SELECT name, CASE WHEN sql LIKE 'CREATE TABLE %' THEN 0 WHEN sql LIKE 'CREATE VIEW %' THEN 1 ELSE 2 END \
             FROM sqlite_schema WHERE type IN ('table','view') AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name",
        )
        .map_err(sql_err)?;
    let mut rows = st.query([]).map_err(sql_err)?;
    let mut out = Vec::new();
    while let Some(r) = rows.next().map_err(sql_err)? {
        let name: String = r.get(0).map_err(sql_err)?;
        spend(budget, name.len())?;
        let kind = ["table", "view", "virtual"][r.get::<_, u8>(1).map_err(sql_err)? as usize];
        out.push((name, kind));
    }
    Ok(out)
}

fn columns(conn: &Connection, table: &str, budget: &mut usize) -> Res<Vec<Column>> {
    let mut st = conn
        .prepare("SELECT name, type, pk FROM pragma_table_xinfo(?1) WHERE hidden <> 1")
        .map_err(sql_err)?;
    let mut rows = st.query([table]).map_err(sql_err)?;
    let mut out = Vec::new();
    while let Some(r) = rows.next().map_err(sql_err)? {
        let c = Column {
            name: r.get(0).map_err(sql_err)?,
            decl: r.get(1).map_err(sql_err)?,
            key: r.get::<_, i64>(2).map_err(sql_err)? > 0,
        };
        spend(budget, c.name.len())?;
        spend(budget, c.decl.len())?;
        out.push(c);
    }
    Ok(out)
}

fn list(conn: &Connection, budget: &mut usize) -> Res<Vec<Vec<String>>> {
    let found = tables(conn, budget)?;
    if found.is_empty() {
        return Err(empty());
    }
    let mut rows = vec![vec!["name".into(), "kind".into(), "columns".into()]];
    for (name, kind) in found {
        let cols = if kind == "table" {
            columns(conn, &name, budget)?
                .iter()
                .map(|c| {
                    let mut s = c.name.clone();
                    if !c.decl.is_empty() {
                        s.push(' ');
                        s.push_str(&c.decl);
                    }
                    if c.key {
                        s.push_str(" PK");
                    }
                    s
                })
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            String::new()
        };
        rows.push(vec![name, kind.into(), cols]);
    }
    Ok(rows)
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Igual que SQLite: sin distinguir mayúsculas ASCII.
fn find<'a>(cols: &'a [Column], name: &str) -> Res<&'a Column> {
    cols.iter()
        .find(|c| c.name.eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| TzError::new(Code::Args, "no such column in the table", LIST))
}

type Selected = (String, Vec<Vec<String>>, Option<u64>);

fn select(conn: &mut Connection, wanted: &str, q: &Query, budget: &mut usize) -> Res<Selected> {
    let (table, kind) = tables(conn, budget)?
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(wanted))
        .ok_or_else(|| TzError::new(Code::Args, "no such table in the database", LIST))?;
    if kind != "table" {
        return Err(TzError::new(
            Code::Unsupported,
            format!("cannot read a {kind}: only ordinary tables are supported"),
            "read the tables it is built from",
        ));
    }
    let all = columns(conn, &table, budget)?;
    let cols: Vec<&Column> = if q.columns.is_empty() {
        all.iter().collect()
    } else {
        q.columns
            .iter()
            .map(|c| find(&all, c))
            .collect::<Res<_>>()?
    };
    if cols.is_empty() {
        return Err(sql_err(rusqlite::Error::InvalidQuery));
    }
    let picked = cols
        .iter()
        .map(|c| format!("t.{}", quote(&c.name)))
        .collect::<Vec<_>>();
    let mut sql = format!(
        "SELECT {} FROM main.{} AS t",
        picked.join(","),
        quote(&table)
    );
    let mut args = Vec::new();
    if q.conds.len() > MAX_WHERE {
        return Err(TzError::new(
            Code::Args,
            format!("more than {MAX_WHERE} --where conditions"),
            "use fewer conditions",
        ));
    }
    for (i, cond) in q.conds.iter().enumerate() {
        sql.push_str(if i == 0 { " WHERE " } else { " AND " });
        sql.push_str(&condition(&all, cond, &mut args)?);
    }
    if let Some(order) = &q.order {
        // Una columna puede llamarse «-x»: antes el nombre exacto.
        let (col, dir) = match (find(&all, order), order.strip_prefix('-')) {
            (Err(_), Some(rest)) => (find(&all, rest)?, " DESC"),
            (found, _) => (found?, ""),
        };
        sql.push_str(&format!(" ORDER BY t.{}{dir}", quote(&col.name)));
    }
    // Una fila de más dice si quedan otras.
    sql.push_str(&format!(" LIMIT {} OFFSET {}", q.limit + 1, q.offset));

    let only = table.clone();
    conn.authorizer(Some(move |c: AuthContext<'_>| match c.action {
        AuthAction::Select => Authorization::Allow,
        AuthAction::Read { table_name, .. } if table_name.eq_ignore_ascii_case(&only) => {
            Authorization::Allow
        }
        AuthAction::Function {
            function_name: "like",
        } => Authorization::Allow,
        _ => Authorization::Deny,
    }))
    .map_err(sql_err)?;

    let mut st = conn.prepare(&sql).map_err(sql_err)?;
    let mut found = st.query(params_from_iter(args)).map_err(sql_err)?;
    let mut rows = vec![cols.iter().map(|c| c.name.clone()).collect::<Vec<_>>()];
    while let Some(r) = found.next().map_err(sql_err)? {
        if rows.len() > q.limit as usize {
            return Ok((table, rows, Some(u64::from(q.offset) + u64::from(q.limit))));
        }
        let mut row = Vec::with_capacity(cols.len());
        for i in 0..cols.len() {
            let cell = match r.get_ref(i).map_err(sql_err)? {
                ValueRef::Null => "NULL".into(),
                ValueRef::Integer(n) => n.to_string(),
                ValueRef::Real(f) => format!("{f:?}"),
                ValueRef::Text(t) => {
                    spend(budget, t.len())?;
                    String::from_utf8_lossy(t).into_owned()
                }
                ValueRef::Blob(b) => format!("[blob {} bytes]", b.len()),
            };
            // También las celdas sin texto ocupan memoria.
            spend(budget, 16)?;
            row.push(cell);
        }
        rows.push(row);
    }
    Ok((table, rows, None))
}

/// Una condición `--where` como SQL con parámetros.
fn condition(cols: &[Column], cond: &str, args: &mut Vec<Value>) -> Res<String> {
    let bad = |msg: &str| TzError::new(Code::Args, msg, WHERE_HELP);
    let cond = cond.trim();
    // Nombre más largo seguido de un operador: un nombre puede contener espacios u operadores.
    let mut best: Option<(&Column, &str, &str)> = None;
    for c in cols {
        let Some(rest) = cond
            .get(..c.name.len())
            .filter(|n| n.eq_ignore_ascii_case(&c.name))
            .map(|_| cond[c.name.len()..].trim_start())
        else {
            continue;
        };
        let null = rest.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        let op = ["is null", "is not null"]
            .into_iter()
            .find(|o| null.eq_ignore_ascii_case(o))
            .or_else(|| {
                ["!=", "<>", "<=", ">=", "==", "=", "<", ">", "~"]
                    .into_iter()
                    .find(|o| rest.starts_with(o))
            });
        if let Some(op) = op
            && best.is_none_or(|(b, ..)| c.name.len() > b.name.len())
        {
            best = Some((c, op, rest));
        }
    }
    let Some((col, op, rest)) = best else {
        return Err(bad("unknown column or operator in --where"));
    };
    let name = format!("t.{}", quote(&col.name));
    if op.starts_with("is") {
        return Ok(format!("{name} {op}"));
    }
    let raw = rest[op.len()..].trim();
    let text = if let Some(inner) = raw.strip_prefix('\'') {
        let inner = inner
            .strip_suffix('\'')
            .ok_or_else(|| bad("unbalanced quotes in --where"))?;
        if inner.replace("''", "").contains('\'') {
            return Err(bad("unexpected text after the quoted value in --where"));
        }
        inner.replace("''", "'")
    } else {
        let lower = raw.to_ascii_lowercase();
        if raw.is_empty() || lower.contains(" and ") || lower.contains(" or ") {
            return Err(bad("--where takes a single condition"));
        }
        raw.to_string()
    };
    if op == "~" {
        let escaped = text
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        args.push(Value::Text(format!("%{escaped}%")));
        return Ok(format!("{name} LIKE ? ESCAPE '\\'"));
    }
    // Sin tipo declarado, SQLite no convierte el texto: 5 no sería igual a '5'.
    let decl = col.decl.to_ascii_uppercase();
    let typed = !(decl.is_empty() || decl == "ANY" || decl.contains("BLOB"));
    let number = text.parse::<i64>().map(Value::Integer).ok().or_else(|| {
        text.parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(Value::Real)
    });
    match number {
        Some(n) if !typed && !raw.starts_with('\'') => {
            args.push(n);
            Ok(match op {
                "=" | "==" | "!=" | "<>" => {
                    args.push(Value::Text(text));
                    let not = if op.contains(['!', '<']) { "NOT " } else { "" };
                    format!("{name} {not}IN (?,?)")
                }
                // Todo texto es mayor que cualquier número: quedaría siempre dentro.
                _ => {
                    args.push(Value::Text(String::new()));
                    format!("({name} {op} ? AND {name} < ?)")
                }
            })
        }
        _ => {
            args.push(Value::Text(text));
            Ok(format!("{name} {op} ?"))
        }
    }
}
