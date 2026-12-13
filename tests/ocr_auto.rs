use std::process::Command;

fn tamiz() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tamiz"));
    cmd.env("TAMIZ_MODELOS", "");
    cmd
}

#[test]
fn ocr_auto_requires_explicit_ocr() {
    let help = tamiz().args(["extract", "--help"]).output().unwrap();
    assert!(String::from_utf8_lossy(&help.stdout).contains("--ocr-auto"));
    let out = tamiz()
        .args(["extract", "-", "--ocr-auto"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("INVALID_ARGS"));
}
