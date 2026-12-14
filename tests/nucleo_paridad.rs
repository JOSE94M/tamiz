//! Paridad de la interfaz de bytes con la CLI: `cargo test --features nucleo --test nucleo_paridad`.
//!
//! Para cada PDF de `tests/fixtures`, `nucleo::extraer_pdf` con límites amplios debe dar
//! exactamente el sobre de `tamiz extract - --format md --on-injection block` (stdout) o el
//! mismo código de salida. Con `nativo` ambos usan el mismo detector; la compilación WASM
//! no lo tiene y `capacidades()` lo declara.
#![cfg(feature = "nucleo")]

use std::io::Write;
use std::process::{Command, Stdio};
use tamiz::nucleo::{Opciones, extraer_pdf};

fn cli(bytes: &[u8]) -> (i32, Vec<u8>) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tamiz"))
        .args(["extract", "-", "--format", "md", "--on-injection", "block"])
        .env("TAMIZ_MODELOS", "") // sin modelos opcionales de quien ejecuta
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(bytes).unwrap();
    let o = c.wait_with_output().unwrap();
    (o.status.code().unwrap_or(-1), o.stdout)
}

#[test]
fn mismo_sobre_o_mismo_codigo_que_la_cli() {
    // SAFETY: única prueba de este binario; se fija antes de leer la configuración.
    unsafe { std::env::set_var("TAMIZ_MODELOS", "") };
    let amplias = Opciones {
        max_bytes: 256 << 20,
        max_paginas: 10_000,
        max_salida: 64 << 20,
    };
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut casos = 0;
    let mut ok = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let ruta = e.unwrap().path();
        if ruta.extension().and_then(|x| x.to_str()) != Some("pdf") {
            continue;
        }
        // Agota memoria y tiempo a propósito (tiene su propia prueba en cli.rs). En
        // `nucleo` el reloj y el tope de memoria son del anfitrión: el Worker que lo cancela.
        if ruta.ends_with("pdf_memory_pressure.pdf") {
            continue;
        }
        let bytes = std::fs::read(&ruta).unwrap();
        let nombre = ruta.file_name().unwrap().to_string_lossy().to_string();
        let (codigo, salida) = cli(&bytes);
        match extraer_pdf(&bytes, &amplias) {
            Ok(s) => {
                assert_eq!(codigo, 0, "{nombre}: la CLI falló con {codigo} y nucleo no");
                assert_eq!(
                    String::from_utf8(salida).unwrap(),
                    s.sobre,
                    "{nombre}: sobre distinto"
                );
                ok += 1;
            }
            Err(f) => assert_eq!(f.codigo, codigo, "{nombre}: códigos distintos"),
        }
        casos += 1;
    }
    assert!(casos >= 19, "faltan fixtures PDF: {casos}");
    assert!(ok >= 5, "pocos casos con salida: {ok}");
}
