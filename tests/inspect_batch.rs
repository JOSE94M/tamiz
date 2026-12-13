use serde_json::Value;
use std::process::{Command, Output};

fn tamiz() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tamiz"));
    command.env("TAMIZ_MODELOS", "").arg("inspect");
    command
}

fn report(output: &Output, code: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn assert_private(output: &Output, markers: &[&str]) {
    for stream in [&output.stdout, &output.stderr] {
        let data = String::from_utf8_lossy(stream);
        for marker in markers {
            assert!(!data.contains(marker), "El informe expone {marker}");
        }
    }
}

#[test]
fn batch_keeps_literal_paths_in_order_with_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a[1].txt");
    let b = dir.path().join("b.txt");
    std::fs::write(&a, "Registro PRIVADO999.").unwrap();
    std::fs::write(&b, "Primer párrafo.\n\nSegundo párrafo.").unwrap();

    let run = || tamiz().args([&b, &a, &b]).output().unwrap();
    let output = run();
    let data = report(&output, 0);
    assert_eq!(output.stdout, run().stdout);
    assert_private(&output, &["a[1].txt", "b.txt", "PRIVADO999"]);
    assert_eq!(data["summary"]["total"], 3);
    for counter in ["blocked", "errors", "review"] {
        assert_eq!(data["summary"][counter], 0);
    }
    let entries = data["reports"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    for (index, blocks) in [2, 1, 2].into_iter().enumerate() {
        assert_eq!(entries[index]["index"], index + 1);
        assert_eq!(entries[index]["coverage"]["blocks"], blocks);
        assert_eq!(entries[index]["decision"], "no_signal");
    }
}

#[test]
fn batch_continues_after_an_io_error_without_exposing_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("entrada-correcta.txt");
    let missing = dir.path().join("entrada-ausente.txt");
    std::fs::write(&good, "Referencia PRIVADA123.").unwrap();

    let output = tamiz().args([&missing, &good]).output().unwrap();
    let data = report(&output, 3);
    assert_private(
        &output,
        &["entrada-ausente", "entrada-correcta", "PRIVADA123"],
    );
    assert_eq!(data["summary"]["total"], 2);
    assert_eq!(data["summary"]["errors"], 1);
    assert_eq!(data["reports"][0]["index"], 1);
    assert_eq!(data["reports"][0]["decision"], "error");
    assert_eq!(data["reports"][0]["error"], "IO");
    assert_eq!(data["reports"][1]["index"], 2);
    assert_eq!(data["reports"][1]["decision"], "no_signal");
}

#[test]
fn batch_enforces_file_count_and_rejects_mixed_stdin() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("lote.txt");
    std::fs::write(&file, "Documento de prueba.").unwrap();
    let output = tamiz()
        .args(std::iter::repeat_n(&file, 32))
        .output()
        .unwrap();
    assert_eq!(report(&output, 0)["summary"]["total"], 32);
    let output = tamiz()
        .args(std::iter::repeat_n(&file, 33))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());

    let output = tamiz().arg(&file).arg("-").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

#[test]
fn strict_blocks_partial_coverage_and_block_matches_legacy_flag() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("parcial.html");
    std::fs::write(
        &path,
        "<!doctype html><html><body><p>Documento de prueba.</p><img src=\"foto.png\"></body></html>",
    )
    .unwrap();

    let run = |options: &[&str]| tamiz().args(options).arg(&path).output().unwrap();
    let legacy = run(&["--block"]);
    let legacy_report = report(&legacy, 0);
    assert_eq!(legacy_report["coverage"]["partial"], true);
    assert_eq!(legacy_report["decision"], "review");
    let policy = run(&["--policy", "block"]);
    assert_eq!(report(&policy, 0), legacy_report);

    let strict = run(&["--policy", "strict"]);
    assert_eq!(report(&strict, 16)["decision"], "block");

    let conflict = run(&["--block", "--policy", "block"]);
    assert_eq!(conflict.status.code(), Some(2));
    assert!(conflict.stdout.is_empty());
}

#[test]
fn html_report_is_deterministic_private_and_self_contained() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("informe-privado.txt");
    std::fs::write(&path, "Referencia PRIVADA456.").unwrap();

    let run = || {
        tamiz()
            .args(["--report", "html"])
            .args([&path, &path])
            .output()
            .unwrap()
    };
    let output = run();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, run().stdout);
    assert_private(&output, &["informe-privado", "PRIVADA456"]);
    let html = String::from_utf8(output.stdout)
        .unwrap()
        .to_ascii_lowercase();
    assert!(html.contains("<html lang=\"es\""));
    assert!(html.contains("<style"));
    assert!(html.contains("color-scheme") && html.contains("dark"));
    assert!(html.contains("content-security-policy"));
    assert!(html.contains("default-src 'none'"));
    assert!(!html.contains("<script"));
    assert!(!html.contains("<link"));
}

#[test]
fn batch_timer_memory_is_bounded() {
    let output = tamiz()
        .args(["--max-mem-mb", "64"])
        .args(std::iter::repeat_n("tests/fixtures/text_plain.txt", 32))
        .output()
        .unwrap();
    assert!(matches!(output.status.code(), Some(0 | 13)), "{output:?}");
    if output.status.success() {
        assert_eq!(report(&output, 0)["summary"]["total"], 32);
    }
}

#[test]
fn blocked_file_takes_precedence_over_a_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("unavailable.txt");
    let out = tamiz()
        .arg("--block")
        .arg(missing)
        .arg("tests/fixtures/r14_unicode_ascii_uppercase.txt")
        .output()
        .unwrap();
    let r = report(&out, 16);
    assert_eq!(r["summary"]["blocked"], 1);
    assert_eq!(r["summary"]["errors"], 1);
    assert_eq!(r["reports"][1]["decision"], "block");
    assert_private(&out, &["unavailable.txt", "r14_unicode"]);
}
