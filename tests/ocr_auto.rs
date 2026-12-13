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

#[test]
fn photo_is_an_explicit_alternative_to_auto() {
    for command in ["inspect", "extract"] {
        let help = tamiz().args([command, "--help"]).output().unwrap();
        assert!(String::from_utf8_lossy(&help.stdout).contains("--ocr-photo"));
        for extra in [vec![], vec!["--ocr", "--ocr-auto"]] {
            let out = tamiz()
                .args([command, "-", "--ocr-photo"])
                .args(extra)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(2));
            assert!(out.stdout.is_empty());
            assert!(String::from_utf8_lossy(&out.stderr).contains("INVALID_ARGS"));
        }
    }
}
