//! R-13: `--ocr` lee las imágenes que tamiz ya detecta, con el lector propio.
//!
//! El modelo (~4 MB) no está en el repositorio: las pruebas que leen de verdad solo
//! corren con `TAMIZ_TEST_OCR=/ruta/pesos.bin` (`cargo test -- --ignored`).

use std::path::PathBuf;
use std::process::{Command, Output};

const PDF: &str = "tests/fixtures/pdf_ocr.pdf";

fn tamiz(modelos: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tamiz"))
        .env("TAMIZ_MODELOS", modelos)
        .args(args)
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn ocr_without_a_model_is_a_clear_error() {
    let o = tamiz("", &["extract", PDF, "--ocr"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(o.stdout.is_empty());
    let e: serde_json::Value = serde_json::from_slice(&o.stderr).unwrap();
    let m = e["error"]["message"].as_str().unwrap();
    assert!(m.contains("no model for role ocr"), "{e}");
    assert!(
        e["error"]["suggested_action"]
            .as_str()
            .unwrap()
            .contains("modelos.json"),
        "{e}"
    );
}

#[test]
fn without_ocr_nothing_changes() {
    let o = tamiz("", &["extract", PDF]);
    assert_eq!(o.status.code(), Some(0));
    assert!(!out(&o).contains("OCR"));
    assert!(err(&o).contains(r#""pages":[1,2,3]"#), "{}", err(&o));
}

#[test]
fn ocr_flags_are_validated() {
    let o = tamiz(
        "",
        &[
            "extract",
            PDF,
            "--ocr-threads",
            "4",
            "--ocr-max-images",
            "3",
        ],
    );
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let o = tamiz("", &["extract", PDF, "--ocr-threads", "0"]);
    assert_eq!(o.status.code(), Some(2));
    let o = tamiz("", &["extract", PDF, "--ocr-max-images", "x"]);
    assert_eq!(o.status.code(), Some(2));
}

fn config() -> Option<String> {
    let w = PathBuf::from(std::env::var("TAMIZ_TEST_OCR").ok()?);
    let b = std::fs::read(&w).unwrap();
    let sha: String = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &b)
        .as_ref()
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    // Un directorio por test: corren en paralelo y no deben leer el fichero de otro a medio escribir.
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("tamiz-ocr-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("modelos.json");
    std::fs::write(
        &f,
        serde_json::json!({"ocr": {"nombre": "lector-v1", "version": "2026-12-11", "ruta": w,
            "formato": "lector-v1", "sha256": sha}})
        .to_string(),
    )
    .unwrap();
    Some(f.to_str().unwrap().to_string())
}

#[test]
#[ignore = "necesita TAMIZ_TEST_OCR con los pesos del lector"]
fn images_are_read_in_place_and_screened() {
    let cfg = config().expect("TAMIZ_TEST_OCR");
    let o = tamiz(&cfg, &["extract", PDF, "--ocr"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let s = out(&o);
    // En su sitio del orden de lectura.
    let (a, img, b) = (
        s.find("Antes de la imagen").unwrap(),
        s.find("[imagen p.1, OCR]").unwrap(),
        s.find("Despues de la imagen").unwrap(),
    );
    assert!(a < img && img < b, "{s}");
    assert!(s.contains("120 euros"), "{s}");
    assert!(
        s.contains("[imagen p.3, OCR]") && s.contains("Acta de la reunion"),
        "{s}"
    );
    // La orden escondida en la imagen pasa por el control de riesgo.
    assert!(
        s.contains(r#"risk="medium""#) && s.contains("ai_addressed"),
        "{s}"
    );
    assert!(!err(&o).contains("UNREAD_IMAGES"), "{}", err(&o));
    // Mismos bytes con cualquier número de hilos.
    let one = tamiz(&cfg, &["extract", PDF, "--ocr", "--ocr-threads", "1"]);
    let four = tamiz(&cfg, &["extract", PDF, "--ocr", "--ocr-threads", "4"]);
    assert_eq!(one.stdout, o.stdout);
    assert_eq!(four.stdout, o.stdout);
}

#[test]
#[ignore = "necesita TAMIZ_TEST_OCR con los pesos del lector"]
fn limits_leave_the_rest_unread() {
    let cfg = config().expect("TAMIZ_TEST_OCR");
    // Tope de imágenes: la primera se lee; las demás siguen avisadas.
    let o = tamiz(&cfg, &["extract", PDF, "--ocr", "--ocr-max-images", "1"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(out(&o).contains("[imagen p.1, OCR]"), "{}", out(&o));
    assert!(!out(&o).contains("[imagen p.2, OCR]"));
    assert!(err(&o).contains(r#""pages":[2,3]"#), "{}", err(&o));
    // Solo las páginas pedidas: el coste lo decide quien pregunta.
    let o = tamiz(&cfg, &["extract", PDF, "--ocr", "--pages", "3"]);
    let s = out(&o);
    assert!(
        s.contains("[imagen p.3, OCR]") && !s.contains("p.1, OCR"),
        "{s}"
    );
    // Un escaneado sin texto propio ya no es un error 10 con --ocr.
    let probe = tamiz(&cfg, &["probe", PDF]);
    let v: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
    assert_eq!(
        v["unread_images"]["pages"],
        serde_json::json!([1, 2, 3]),
        "{v}"
    );
}

#[test]
#[ignore = "necesita TAMIZ_TEST_OCR con los pesos del lector"]
fn hostile_images_stay_unread_without_failing() {
    let cfg = config().expect("TAMIZ_TEST_OCR");
    let t = std::time::Instant::now();
    // Con poca memoria: una imagen inflada entera antes de medirla agotaría el tope (13).
    let o = tamiz(
        &cfg,
        &[
            "extract",
            "tests/fixtures/pdf_ocr_bomb.pdf",
            "--ocr",
            "--max-mem-mb",
            "96",
        ],
    );
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
    assert!(!out(&o).contains("OCR]"), "{}", out(&o));
    // Todas siguen avisadas, también la de la p. 3, que se lee sin dar texto.
    assert!(err(&o).contains(r#""pages":[1,2,3]"#), "{}", err(&o));
}

#[test]
#[ignore = "necesita TAMIZ_TEST_OCR con los pesos del lector"]
fn ocr_text_is_not_joined_to_the_next_page() {
    let cfg = config().expect("TAMIZ_TEST_OCR");
    let o = tamiz(
        &cfg,
        &["extract", "tests/fixtures/pdf_ocr_join.pdf", "--ocr"],
    );
    let s = out(&o);
    assert!(s.contains("120 euros\n\ny esto continua"), "{s}");
}

#[test]
#[ignore = "necesita TAMIZ_TEST_OCR con los pesos del lector"]
fn docx_and_pptx_images_are_read_in_place() {
    let cfg = config().expect("TAMIZ_TEST_OCR");
    let o = tamiz(&cfg, &["extract", "tests/fixtures/docx_ocr.docx", "--ocr"]);
    let s = out(&o);
    let (a, img, b) = (
        s.find("Antes de la imagen").unwrap(),
        s.find("[imagen, OCR] Total de la factura").unwrap(),
        s.find("Despues de la imagen").unwrap(),
    );
    assert!(a < img && img < b, "{s}");
    // La imagen repetida (otra relación al mismo fichero) sale una vez.
    assert_eq!(s.matches("Total de la factura").count(), 1, "{s}");
    // La imagen de una celda va en su celda.
    assert!(s.contains("Celda [imagen, OCR] Pedido numero 4521"), "{s}");
    assert!(!err(&o).contains("UNREAD_IMAGES"), "{}", err(&o));
    let o = tamiz(&cfg, &["extract", "tests/fixtures/pptx_ocr.pptx", "--ocr"]);
    assert!(
        out(&o).contains("[imagen p.1, OCR] Ventas: 340 unidades"),
        "{}",
        out(&o)
    );
    assert!(!err(&o).contains("UNREAD_IMAGES"), "{}", err(&o));
}
