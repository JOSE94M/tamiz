use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn call(id: usize, tool: &str, args: Value) -> String {
    json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":tool,"arguments":args}})
        .to_string()
}

fn session(root: &Path, requests: &[String]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tamiz"))
        .arg("mcp")
        .arg("--root-dir")
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let init = json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"tamiz-test","version":"1"}
    }});
    writeln!(stdin, "{init}").unwrap();
    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    for request in requests {
        writeln!(stdin, "{request}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let replies: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).expect("stdout solo contiene mensajes JSON"))
        .collect();
    assert_eq!(replies.len(), 1 + requests.len());
    for r in &replies {
        assert_eq!(r["jsonrpc"], "2.0");
    }
    assert_eq!(replies[0]["id"], 0);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-11-25");
    assert!(replies[0]["result"]["capabilities"]["tools"].is_object());
    replies
}

#[test]
fn handshake_discovery_and_extract_match_cli() {
    let root = Path::new("tests/fixtures").canonicalize().unwrap();
    let input = root.join("text_plain.txt");
    let direct = Command::new(env!("CARGO_BIN_EXE_tamiz"))
        .arg("extract")
        .arg(&input)
        .output()
        .unwrap();
    assert!(direct.status.success());
    let replies = session(
        &root,
        &[
            json!({"jsonrpc":"2.0","id":"list","method":"tools/list"}).to_string(),
            call(2, "tamiz_extract", json!({"path":"text_plain.txt"})),
            call(3, "tamiz_probe", json!({"path":"text_plain.txt"})),
            call(4, "tamiz_outline", json!({"path":"text_plain.txt"})),
        ],
    );
    assert_eq!(replies[1]["id"], "list");
    let tools = replies[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 3);
    for name in ["tamiz_probe", "tamiz_outline", "tamiz_extract"] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(tool["inputSchema"]["properties"]["path"]["type"], "string");
    }
    assert_eq!(
        replies[2]["result"]["content"][0]["text"].as_str(),
        Some(
            String::from_utf8(direct.stdout)
                .unwrap()
                .replace(input.to_str().unwrap(), "document")
                .as_str()
        )
    );
    for (r, field) in [(&replies[3], "mime"), (&replies[4], "sections")] {
        let body: Value =
            serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(body.get(field).is_some());
    }
}

#[test]
fn malformed_messages_and_child_timeout_leave_session_alive() {
    let dir = std::env::temp_dir().join(format!("tamiz-mcp-timeout-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(
        dir.join("book.txt"),
        "Una frase normal con varias palabras.\n".repeat(100_000),
    )
    .unwrap();
    let replies = session(
        &dir,
        &[
            "{".into(),
            "17".into(),
            call(1, "tamiz_probe", json!({"path":"book.txt","timeout-ms":1})),
            json!({"jsonrpc":"2.0","id":2,"method":"ping"}).to_string(),
        ],
    );
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(replies[1]["error"]["code"], -32700);
    assert_eq!(replies[2]["error"]["code"], -32600);
    assert_eq!(replies[3]["result"]["isError"], true);
    let content = replies[3]["result"]["content"].as_array().unwrap();
    assert!(
        content
            .iter()
            .any(|c| c["text"].as_str().is_some_and(|s| s.contains("TIMEOUT")))
    );
    assert_eq!(replies[4]["result"], json!({}));
}

#[cfg(unix)]
#[test]
fn paths_cannot_escape_the_configured_root() {
    use std::os::unix::fs::symlink;
    let dir = std::env::temp_dir().join(format!("tamiz-mcp-paths-{}", std::process::id()));
    let root = dir.join("root");
    std::fs::create_dir_all(&root).unwrap();
    let outside = dir.join("outside.txt");
    std::fs::write(&outside, "SENTINEL-MCP-OUTSIDE").unwrap();
    symlink(&outside, root.join("link.txt")).unwrap();
    let replies = session(
        &root,
        &[
            call(1, "tamiz_extract", json!({"path":"../outside.txt"})),
            call(2, "tamiz_extract", json!({"path":"link.txt"})),
        ],
    );
    std::fs::remove_dir_all(dir).unwrap();
    for r in &replies[1..] {
        assert!(r["error"]["code"] == -32602 || r["result"]["isError"] == true);
        assert!(!r.to_string().contains("SENTINEL-MCP-OUTSIDE"));
    }
}

#[test]
fn pdf_table_selection_over_stdio_matches_expected_csv() {
    let root = Path::new("tests/fixtures").canonicalize().unwrap();
    let replies = session(
        &root,
        &[
            call(1, "tamiz_outline", json!({"path":"r10_invoice.pdf"})),
            call(
                2,
                "tamiz_extract",
                json!({"path":"r10_invoice.pdf", "table":0, "format":"csv"}),
            ),
        ],
    );
    for reply in &replies[1..] {
        assert_eq!(reply["result"]["isError"], false);
    }
    let outline: Value =
        serde_json::from_str(replies[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(outline["tables"][0][0], 0);
    let text = replies[2]["result"]["content"][0]["text"].as_str().unwrap();
    let (tag, rest) = text.split_once('\n').unwrap();
    assert!(tag.starts_with("<untrusted_document "), "{tag}");
    assert_eq!(
        rest.trim_end(),
        "Item,Units,Price,Total\nPen,2,3,6\nBook,1,12,12\nPaper,4,2,8\nClip,6,1,6\n</untrusted_document>"
    );
    // El cliente MCP es un modelo: no puede pedir la salida sin sobre.
    let bare = json!({"path":"r10_invoice.pdf", "bare":true});
    let replies = session(&root, &[call(1, "tamiz_extract", bare)]);
    assert!(replies[1]["error"]["code"] == -32602 || replies[1]["result"]["isError"] == true);
}

#[test]
fn private_metadata_stays_out_of_mcp() {
    let root = Path::new("tests/fixtures").canonicalize().unwrap();
    let replies = session(
        &root,
        &[
            call(
                1,
                "tamiz_extract",
                json!({"path":"text_plain.txt","query":"privadoconsulta987"}),
            ),
            call(2, "tamiz_probe", json!({"path":"text_plain.txt"})),
            call(3, "tamiz_outline", json!({"path":"text_plain.txt"})),
            call(
                4,
                "tamiz_extract",
                json!({"path":"text_plain.txt","ocr-threads":3}),
            ),
            call(
                5,
                "tamiz_extract",
                json!({"path":"text_plain.txt","ocr-max-images":21}),
            ),
        ],
    );
    assert!(replies[1].to_string().contains("NO_MATCH"));
    for r in &replies[1..4] {
        assert_eq!(r["result"]["isError"], false);
        let s = r.to_string();
        assert!(
            !s.contains("text_plain")
                && !s.contains("privadoconsulta987")
                && !s.contains(root.to_str().unwrap())
        );
    }
    for r in &replies[4..] {
        assert!(r["error"]["code"] == -32602 || r["result"]["isError"] == true);
    }
}

#[test]
fn mcp_schema_omits_example_values_by_default() {
    let replies = session(
        Path::new("tests/fixtures"),
        &[call(
            1,
            "tamiz_extract",
            json!({"path":"r08_homogeneous.json","schema-only":true}),
        )],
    );
    assert_eq!(replies[1]["result"]["isError"], false);
    let s = replies[1].to_string();
    assert!(s.contains("string") && !s.contains("item-0"), "{s}");
}
