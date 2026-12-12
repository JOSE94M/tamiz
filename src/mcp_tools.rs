//! Adaptador de herramientas: valida los argumentos antes de lanzar el mismo binario.
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};

fn properties(command: &str) -> Value {
    let contract: Value =
        serde_json::from_str(include_str!("../schema.json")).expect("embedded schema");
    let mut props = json!({"path":{"type":"string"}});
    for (flag, spec) in contract["commands"]["extract"]["flags"]
        .as_object()
        .unwrap()
    {
        let key = &flag[2..];
        // Cada llamada lee un solo archivo, y quien lee es un modelo: siempre con sobre.
        if matches!(key, "batch-timeout-ms" | "bare") {
            continue;
        }
        if command != "extract" && !matches!(key, "timeout-ms" | "max-mem-mb" | "max-file-mb") {
            continue;
        }
        let mut prop = json!({"type":match spec["type"].as_str(){Some("int")=>"integer",Some("bool")=>"boolean",_=>"string"}});
        if let Some(values) = spec.get("enum") {
            prop["enum"] = values.clone()
        }
        if matches!(
            key,
            "max-file-mb" | "timeout-ms" | "max-mem-mb" | "ocr-threads" | "ocr-max-images"
        ) {
            prop["minimum"] = json!(1);
            prop["maximum"] = spec["default"].clone();
        }
        if key == "schema-sample" {
            prop["default"] = json!(0);
            prop["minimum"] = json!(0);
            prop["maximum"] = json!(32);
        }
        props[key] = prop;
    }
    props
}
pub fn tools() -> Value {
    [ ("probe","Profile a document"),("outline","List document structure"),("extract","Extract selected content") ].into_iter().map(|(cmd,desc)|json!({"name":format!("tamiz_{cmd}"),"description":desc,"inputSchema":{"type":"object","properties":properties(cmd),"required":["path"],"additionalProperties":false}})).collect()
}

// Recorre la ruta canónica desde / con descriptores de directorio. Un cambio
// concurrente a enlace simbólico nunca redirige una apertura posterior.
#[cfg(unix)]
fn confined(root: &Path, path: &Path) -> Result<File, String> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::ffi::OsStrExt,
        },
        path::Component,
    };
    if !path.starts_with(root) {
        return Err("path outside root-dir".into());
    }
    let mut fd = File::open("/").map_err(|e| e.to_string())?;
    let mut parts = path.components().peekable();
    if parts.next() != Some(Component::RootDir) {
        return Err("expected absolute path".into());
    }
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return Err("expected canonical path".into());
        };
        let name = CString::new(name.as_bytes()).map_err(|e| e.to_string())?;
        let flags = libc::O_RDONLY
            | libc::O_CLOEXEC
            | libc::O_NOFOLLOW
            | libc::O_NONBLOCK
            | if parts.peek().is_some() {
                libc::O_DIRECTORY
            } else {
                0
            };
        // SAFETY: fd y name viven durante la llamada. openat devuelve un fd nuevo.
        let next = unsafe { libc::openat(fd.as_raw_fd(), name.as_ptr(), flags) };
        if next < 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        fd = unsafe { File::from_raw_fd(next) };
    }
    if !fd.metadata().is_ok_and(|m| m.is_file()) {
        return Err("expected regular file".into());
    }
    Ok(fd)
}
#[cfg(not(unix))]
fn confined(_: &Path, _: &Path) -> Result<File, String> {
    Err("secure MCP file access requires Unix".into())
}

const MAX_REPLY: u64 = 16 << 20;
fn capture(pipe: impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    pipe.take(MAX_REPLY + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REPLY {
        return Err(io::Error::other("child output exceeds 16 MiB"));
    }
    String::from_utf8(bytes).map_err(io::Error::other)
}
fn execute(mut cmd: Command) -> io::Result<Value> {
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let stderr = child.stderr.take().unwrap();
    let (stdout, stderr) = std::thread::scope(|s| {
        let err = s.spawn(|| capture(stderr));
        (capture(child.stdout.take().unwrap()), err.join().unwrap())
    });
    let status = child.wait()?;
    let (out, err) = (stdout?, stderr?);
    let mut content = vec![];
    if status.success() {
        content.push(json!({"type":"text","text":out}))
    }
    if !err.is_empty() {
        content.push(json!({"type":"text","text":err}))
    }
    Ok(json!({"content":content,"isError":!status.success()}))
}
pub fn call(root: &Path, params: &Value) -> Result<Value, String> {
    let cmd = match params["name"].as_str() {
        Some("tamiz_probe") => "probe",
        Some("tamiz_outline") => "outline",
        Some("tamiz_extract") => "extract",
        _ => return Err("unknown tool".into()),
    };
    let args = params["arguments"]
        .as_object()
        .ok_or("expected arguments")?;
    let raw = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or("expected path")?;
    let path = root.join(raw).canonicalize().map_err(|e| e.to_string())?;
    if !path.starts_with(root) {
        return Err("path outside root-dir".into());
    }
    let props = properties(cmd);
    let mut flags = Vec::new();
    for (key, value) in args {
        if key == "path" {
            continue;
        }
        let spec = &props[key];
        if let (Some(min), Some(max)) = (spec["minimum"].as_u64(), spec["maximum"].as_u64())
            && !value.as_u64().is_some_and(|n| (min..=max).contains(&n))
        {
            return Err(format!("{key} must be between {min} and {max}"));
        }
        let arg = match spec["type"].as_str() {
            Some("boolean") if value == true => format!("--{key}"),
            Some("boolean") if value == false => continue,
            Some("integer") if value.is_u64() => format!("--{key}={value}"),
            Some("string")
                if value.is_string()
                    && spec["enum"].as_array().is_none_or(|a| a.contains(value)) =>
            {
                format!("--{key}={}", value.as_str().unwrap())
            }
            _ => return Err(format!("invalid argument: {key}")),
        };
        flags.push(arg);
    }
    if args.get("schema-only") == Some(&Value::Bool(true)) && !args.contains_key("schema-sample") {
        flags.push("--schema-sample=0".into());
    }
    let file = confined(root, &path)?;
    // El hijo ya recibe el descriptor. Conserva solo extensiones que guían al parser.
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let label = match ext.as_str() {
        "pdf" | "epub" | "xls" | "msg" | "eml" | "html" | "htm" | "xhtml" | "email" | "csv"
        | "tsv" | "tab" | "json" | "md" | "markdown" | "mdx" => format!("document.{ext}"),
        _ => "document".into(),
    };
    let result = std::env::current_exe().and_then(|exe| {
        let mut command = Command::new(exe);
        command
            .arg(cmd)
            .arg("--mcp-child")
            .args(flags)
            .arg("--")
            .arg(label)
            .stdin(file);
        execute(command)
    });
    Ok(result.unwrap_or_else(
        |e| json!({"content":[{"type":"text","text":e.to_string()}],"isError":true}),
    ))
}
