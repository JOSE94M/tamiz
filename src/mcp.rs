//! Supervisor MCP clásico por stdio. Cada línea contiene un mensaje JSON-RPC.
use crate::error::{Code, TzError};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufWriter, Read, Write};
use std::path::Path;

const PROTOCOL_VERSION: &str = "2025-11-25";
const MAX_FRAME: usize = 1024 * 1024;

#[derive(PartialEq)]
enum Phase {
    New,
    Initializing,
    Ready,
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn dispatch(root: &Path, phase: &mut Phase, message: &Value) -> Option<Value> {
    let invalid = || Some(error(&Value::Null, -32600, "Invalid Request"));
    if message["jsonrpc"] != "2.0" {
        return invalid();
    }
    let Some(method) = message["method"].as_str() else {
        return invalid();
    };
    if message.get("result").is_some() || message.get("error").is_some() {
        return invalid();
    }
    let params = &message["params"];
    let valid_params = message.get("params").is_none() || params.is_object();
    let Some(id) = message.get("id") else {
        if valid_params && method == "notifications/initialized" && *phase == Phase::Initializing {
            *phase = Phase::Ready;
        }
        return None;
    };
    if !(id.is_string() || id.is_i64() || id.is_u64()) {
        return invalid();
    }
    if !valid_params {
        return Some(error(id, -32602, "Expected named parameters"));
    }
    let result = match method {
        "ping" => json!({}),
        "initialize" if *phase == Phase::New => {
            if !params["protocolVersion"].is_string()
                || !params["capabilities"].is_object()
                || !params["clientInfo"]["name"].is_string()
                || !params["clientInfo"]["version"].is_string()
            {
                return Some(error(id, -32602, "Invalid initialize parameters"));
            }
            *phase = Phase::Initializing;
            json!({"protocolVersion": PROTOCOL_VERSION, "capabilities":{"tools":{}},
                   "serverInfo":{"name":"tamiz","version":env!("CARGO_PKG_VERSION")}})
        }
        "initialize" => return Some(error(id, -32600, "Already initialized")),
        _ if *phase != Phase::Ready => return Some(error(id, -32002, "Server not initialized")),
        "tools/list" if params.get("cursor").is_some() => {
            return Some(error(id, -32602, "Unknown cursor"));
        }
        "tools/list" => json!({"tools":crate::mcp_tools::tools()}),
        "tools/call" => match crate::mcp_tools::call(root, params) {
            Ok(result) => result,
            Err(msg) => return Some(error(id, -32602, &msg)),
        },
        _ => return Some(error(id, -32601, "Method not found")),
    };
    let mut response = json!({"jsonrpc":"2.0","id":id});
    response["result"] = result;
    Some(response)
}

fn session(root: &Path, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut phase = Phase::New;
    let mut line = Vec::new();
    loop {
        line.clear();
        let size = (&mut input)
            .take(MAX_FRAME as u64 + 1)
            .read_until(b'\n', &mut line)?;
        if size == 0 {
            return Ok(());
        }
        let reply = if size > MAX_FRAME {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            Some(error(&Value::Null, -32600, "Message exceeds 1 MiB"))
        } else {
            match serde_json::from_slice(&line) {
                Ok(message) => dispatch(root, &mut phase, &message),
                Err(_) => Some(error(&Value::Null, -32700, "Parse error")),
            }
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut output, &reply)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}

pub fn serve(root: &Path) -> i32 {
    match session(
        root,
        io::stdin().lock(),
        BufWriter::new(io::stdout().lock()),
    ) {
        Ok(()) => 0,
        Err(e) => crate::emit_err(
            &TzError::new(Code::Io, e.to_string(), "check the MCP transport"),
            None,
        ),
    }
}
