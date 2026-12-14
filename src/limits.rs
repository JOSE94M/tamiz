//! Límites de recursos por archivo. Sin dependencias nativas: los usa también la
//! interfaz de bytes (`nucleo`). Las comprobaciones que necesitan el sistema están en `safety`.

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_file_bytes: u64,
    pub max_zip_entries: usize,
    /// Suma de tamaños descomprimidos permitida en un contenedor zip.
    pub max_unzipped_bytes: u64,
    /// Ratio máximo descomprimido/comprimido para entradas > 1 MiB.
    pub max_ratio: u64,
    /// Tope real por entrada leída.
    pub max_entry_bytes: u64,
    /// Bytes descomprimidos leídos ya en este archivo (presupuesto común a
    /// todas las lecturas; `main::load` lo pone a 0 por archivo).
    pub read_total: std::cell::Cell<u64>,
    /// `--ocr`: imágenes que aún se pueden leer en este archivo (0: no se lee ninguna;
    /// `main::load` lo repone por archivo a `ocr_max`).
    pub ocr_left: std::cell::Cell<usize>,
    pub ocr_max: usize,
    pub ocr_threads: usize,
    /// Páginas cuyas imágenes se leen (`--pages`).
    pub ocr_pages: (u32, u32),
    /// Páginas máximas de un PDF, comprobado antes de recorrerlas (None: sin tope; la CLI
    /// no lo usa). Lo fija `nucleo`.
    pub max_pages: Option<u32>,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_file_bytes: 256 << 20,
            max_zip_entries: 20_000,
            max_unzipped_bytes: 512 << 20,
            max_ratio: 200,
            max_entry_bytes: 256 << 20,
            read_total: std::cell::Cell::new(0),
            ocr_left: std::cell::Cell::new(0),
            ocr_max: 0,
            ocr_threads: 2,
            ocr_pages: (1, u32::MAX),
            max_pages: None,
        }
    }
}
