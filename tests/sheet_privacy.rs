use std::process::Command;

#[test]
fn xlsx_omits_filtered_rows_and_hidden_columns_without_shifting_values() {
    let output = Command::new(env!("CARGO_BIN_EXE_tamiz"))
        .env("TAMIZ_MODELOS", "")
        .args([
            "extract",
            "tests/fixtures/sheet_privacy.xlsx",
            "--table",
            "0",
            "--format",
            "csv",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let out = String::from_utf8(output.stdout).unwrap();
    assert!(out.contains("hidden_text"), "{out}");
    assert!(out.contains("Nombre,Precio\nVisible,789\n"), "{out}");
    for secret in ["FilaPrivada", "123456", "Privado", "Secreto"] {
        assert!(!out.contains(secret), "{out}");
    }
}
