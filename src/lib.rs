#![cfg(feature = "fuzzing")]
// The harness compiles the parser stack, including helpers unused by dispatch alone.
#![allow(dead_code, clippy::new_without_default)]

mod detector;
mod doc;
mod error;
mod formats;
mod models;
mod ocr;
mod risk;
mod safety;

use std::path::Path;

/// Entrada acotada para los objetivos de `cargo-fuzz`.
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

#[cfg(test)]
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
