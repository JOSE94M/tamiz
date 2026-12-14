//! Biblioteca de tamiz. La CLI es `src/main.rs` (característica `nativo`).
//! - `nucleo`: interfaz de bytes versionada para incrustar (WASM). Ver `nucleo.rs`.
//! - `fuzzing`: entrada acotada para `cargo-fuzz`.
#![cfg(any(feature = "fuzzing", feature = "nucleo"))]
// Comparte módulos con la CLI; aquí solo se usa una parte de cada uno.
#![allow(dead_code, clippy::new_without_default)]

mod doc;
mod error;
mod limits;
mod render;
mod risk;
mod tokens;

#[cfg(feature = "nativo")]
mod detector;
#[cfg(not(feature = "nativo"))]
#[path = "detector_ausente.rs"]
mod detector;

#[cfg(feature = "nativo")]
mod ocr;
#[cfg(not(feature = "nativo"))]
#[path = "ocr_ausente.rs"]
mod ocr;

#[cfg(feature = "nativo")]
mod formats;
#[cfg(not(feature = "nativo"))]
mod formats {
    //! Solo el lector PDF y lo que necesita.
    pub mod pdf;
    pub mod pdf_inflate;
    pub mod text;
}

#[cfg(feature = "nativo")]
mod models;
#[cfg(feature = "nativo")]
mod safety;
#[cfg(not(feature = "nativo"))]
mod safety {
    pub use crate::limits::Limits;
}

#[cfg(feature = "nucleo")]
pub mod nucleo;

#[cfg(feature = "fuzzing")]
use std::path::Path;

/// Entrada acotada para los objetivos de `cargo-fuzz`.
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub fn fuzz_parse(format: &str, bytes: &[u8]) {
    let path = match format {
        "pdf" => Path::new("fuzz.pdf"),
        "docx" => Path::new("fuzz.docx"),
        "pptx" => Path::new("fuzz.pptx"),
        "xlsx" => Path::new("fuzz.xlsx"),
        "xls" => Path::new("fuzz.xls"),
        "ods" => Path::new("fuzz.ods"),
        "epub" => Path::new("fuzz.epub"),
        "html" => Path::new("fuzz.html"),
        "json" => Path::new("fuzz.json"),
        "csv" => Path::new("fuzz.csv"),
        "md" => Path::new("fuzz.md"),
        "txt" => Path::new("fuzz.txt"),
        _ => return,
    };
    let limits = safety::Limits::default();
    if bytes.len() as u64 <= limits.max_file_bytes {
        let _ = formats::parse(path, bytes, &limits);
    }
}

#[cfg(all(test, feature = "fuzzing"))]
mod fuzz_entry_tests {
    use super::fuzz_parse;

    #[test]
    fn hostile_seeds_reach_each_dispatch_family() {
        fuzz_parse(
            "pdf",
            include_bytes!("../tests/fixtures/fuzz/pdf_filter_chain.pdf"),
        );
        fuzz_parse(
            "docx",
            include_bytes!("../tests/fixtures/fuzz/docx_truncated.docx"),
        );
        fuzz_parse(
            "pptx",
            include_bytes!("../tests/fixtures/fuzz/pptx_truncated.pptx"),
        );
        for extension in ["xlsx", "xls", "ods"] {
            fuzz_parse(
                extension,
                include_bytes!("../tests/fixtures/fuzz/xlsx_path.xlsx"),
            );
        }
        fuzz_parse(
            "epub",
            include_bytes!("../tests/fixtures/fuzz/epub_truncated.epub"),
        );
        fuzz_parse(
            "html",
            include_bytes!("../tests/fixtures/fuzz/html_hidden.html"),
        );
        fuzz_parse(
            "json",
            include_bytes!("../tests/fixtures/fuzz/data_nested.json"),
        );
        fuzz_parse(
            "csv",
            include_bytes!("../tests/fixtures/fuzz/data_formula.csv"),
        );
        fuzz_parse(
            "txt",
            include_bytes!("../tests/fixtures/fuzz/text_controls.txt"),
        );
        fuzz_parse(
            "md",
            include_bytes!("../tests/fixtures/fuzz/text_controls.txt"),
        );
    }
}
