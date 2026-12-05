//! Resiliencia: límites de zip (bombas), memoria, tiempo y silencio de stdout.

use crate::error::{Code, Res, TzError};
use std::io::{Cursor, Read, Write};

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
        }
    }
}

pub type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

/// Abre un zip y valida TODAS las entradas antes de leer nada: número,
/// tamaño total declarado y ratio de compresión.
pub fn open_zip<'a>(bytes: &'a [u8], lim: &Limits) -> Res<Zip<'a>> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| TzError::parse(format!("zip: {e}")))?;
    if z.len() > lim.max_zip_entries {
        return Err(TzError::limit(format!(
            "zip has {} entries (max {})",
            z.len(),
            lim.max_zip_entries
        )));
    }
    let mut total: u64 = 0;
    for i in 0..z.len() {
        let f = z
            .by_index_raw(i)
            .map_err(|e| TzError::parse(format!("zip entry: {e}")))?;
        if f.encrypted() {
            return Err(TzError::encrypted());
        }
        let (u, c) = (f.size(), f.compressed_size().max(1));
        total = total.saturating_add(u);
        if total > lim.max_unzipped_bytes {
            return Err(TzError::limit(format!(
                "zip expands beyond {} bytes",
                lim.max_unzipped_bytes
            )));
        }
        if u > (1 << 20) && u / c > lim.max_ratio {
            return Err(TzError::limit(format!(
                "zip entry '{}' compression ratio {} > {}",
                f.name().unwrap_or_default(),
                u / c,
                lim.max_ratio
            )));
        }
    }
    Ok(z)
}

/// Lee una entrada con tope real de bytes (los tamaños declarados pueden
/// mentir). `None` si no existe.
pub fn read_entry(z: &mut Zip, name: &str, lim: &Limits) -> Res<Option<Vec<u8>>> {
    let f = match z.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(TzError::parse(format!("zip entry '{name}': {e}"))),
    };
    let left = lim.max_unzipped_bytes.saturating_sub(lim.read_total.get());
    let cap = lim.max_entry_bytes.min(left);
    let mut buf = Vec::new();
    f.take(cap + 1)
        .read_to_end(&mut buf)
        .map_err(|e| TzError::parse(format!("zip entry '{name}': {e}")))?;
    if buf.len() as u64 > cap {
        return Err(TzError::limit(format!(
            "zip entry '{name}' exceeds the decompression budget"
        )));
    }
    lim.read_total.set(lim.read_total.get() + buf.len() as u64);
    Ok(Some(buf))
}

/// Como `read_entry` pero exige UTF-8 (con pérdida si hace falta).
pub fn read_entry_str(z: &mut Zip, name: &str, lim: &Limits) -> Res<Option<String>> {
    Ok(read_entry(z, name, lim)?.map(|b| String::from_utf8_lossy(&b).into_owned()))
}

/// Tope de memoria virtual del proceso (solo Unix).
pub fn limit_memory(mb: u64) {
    #[cfg(unix)]
    unsafe {
        let bytes = mb.saturating_mul(1 << 20) as libc::rlim_t;
        let mut cur = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        if libc::getrlimit(libc::RLIMIT_AS, &mut cur) == 0 {
            let lim = libc::rlimit {
                rlim_cur: bytes.min(cur.rlim_max),
                rlim_max: cur.rlim_max,
            };
            libc::setrlimit(libc::RLIMIT_AS, &lim);
        }
    }
}

/// Hilo vigilante: si el trabajo no acaba a tiempo, emite error JSON y sale
/// con código 14. stdout no se ha escrito aún (todo se emite al final).
pub fn watchdog(ms: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        let e = TzError::new(
            Code::Timeout,
            format!("processing exceeded {ms} ms"),
            "narrow the request (--pages/--section/fewer files) or raise --timeout-ms",
        );
        let _ = writeln!(
            std::io::stderr(),
            "{}",
            serde_json::json!({ "error": e.to_json(None) })
        );
        std::process::exit(Code::Timeout.exit());
    });
}

/// Redirige el fd 1 a /dev/null mientras vive: ninguna librería de parseo
/// puede ensuciar stdout (contrato zero-noise).
pub struct StdoutMute {
    #[cfg(unix)]
    saved: i32,
}

impl StdoutMute {
    pub fn new() -> Self {
        let _ = std::io::stdout().flush();
        #[cfg(unix)]
        unsafe {
            let saved = libc::dup(1);
            let dn = libc::open(c"/dev/null".as_ptr(), libc::O_WRONLY);
            if saved >= 0 && dn >= 0 {
                libc::dup2(dn, 1);
            }
            if dn >= 0 {
                libc::close(dn);
            }
            StdoutMute { saved }
        }
        #[cfg(not(unix))]
        StdoutMute {}
    }
}

impl Drop for StdoutMute {
    fn drop(&mut self) {
        // Lo que una librería dejó en el búfer de Rust va a /dev/null.
        let _ = std::io::stdout().flush();
        #[cfg(unix)]
        unsafe {
            if self.saved >= 0 {
                libc::dup2(self.saved, 1);
                libc::close(self.saved);
            }
        }
    }
}
