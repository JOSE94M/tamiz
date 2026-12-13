//! Resiliencia: límites de zip (bombas), memoria, tiempo y silencio de stdout.

use crate::error::{Code, Res, TzError};
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{Cursor, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct LimitedAllocator;

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static LIVE_LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);

#[global_allocator]
static ALLOCATOR: LimitedAllocator = LimitedAllocator;

unsafe impl GlobalAlloc for LimitedAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        reserve(layout.size());
        let ptr = unsafe { System.alloc(layout) };
        if ptr.is_null() {
            memory_error();
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        reserve(layout.size());
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if ptr.is_null() {
            memory_error();
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let old_size = layout.size();
        if new_size > old_size {
            reserve(new_size - old_size);
        }
        let next = unsafe { System.realloc(ptr, layout, new_size) };
        if next.is_null() {
            memory_error();
        }
        if new_size < old_size {
            LIVE_BYTES.fetch_sub(old_size - new_size, Ordering::Relaxed);
        }
        next
    }
}

fn reserve(bytes: usize) {
    let limit = LIVE_LIMIT.load(Ordering::Acquire);
    let live = LIVE_BYTES.fetch_add(bytes, Ordering::Relaxed);
    let Some(next) = live.checked_add(bytes) else {
        memory_error();
    };
    if limit != usize::MAX && next > limit {
        memory_error();
    }
}

#[cfg(unix)]
fn memory_error() -> ! {
    const ERROR: &[u8] = b"{\"error\":{\"code\":\"RESOURCE_LIMIT\",\"exit\":13,\"message\":\"memory limit exceeded\",\"suggested_action\":\"treat the file as hostile or oversized; raise --max-mem-mb only if you trust it\"}}\n";
    unsafe {
        libc::write(2, ERROR.as_ptr().cast(), ERROR.len());
        libc::_exit(Code::Limit.exit());
    }
}

#[cfg(not(unix))]
fn memory_error() -> ! {
    std::process::abort()
}

/// Bytes que aún se pueden reservar antes del error 13.
pub fn heap_left() -> usize {
    LIVE_LIMIT
        .load(Ordering::Acquire)
        .saturating_sub(LIVE_BYTES.load(Ordering::Relaxed))
}

/// Arms the heap guard before installing RLIMIT_AS. On Linux the heap budget
/// subtracts the process' current virtual mappings, so the guard fires first.
pub fn limit_allocations(mb: u64) {
    let target = mb.saturating_mul(1 << 20).saturating_mul(9) / 10;
    let occupied = virtual_bytes().unwrap_or(0);
    let live = LIVE_BYTES.load(Ordering::Relaxed);
    let target = usize::try_from(target).unwrap_or(usize::MAX);
    let budget = target.saturating_sub(occupied);
    let limit = live.saturating_add(budget);
    LIVE_LIMIT.store(limit, Ordering::Release);
    if live > limit {
        memory_error();
    }
}

#[cfg(target_os = "linux")]
fn virtual_bytes() -> Option<usize> {
    let fd = unsafe {
        libc::open(
            c"/proc/self/statm".as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return None;
    }
    let mut buf = [0u8; 64];
    let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
    unsafe { libc::close(fd) };
    if n <= 0 {
        return None;
    }
    let pages = std::str::from_utf8(&buf[..n as usize])
        .ok()?
        .split_ascii_whitespace()
        .next()?
        .parse::<usize>()
        .ok()?;
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    (page_size > 0).then(|| pages.saturating_mul(page_size as usize))
}

#[cfg(not(target_os = "linux"))]
fn virtual_bytes() -> Option<usize> {
    None
}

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
    pub compare_images: bool,
    pub ocr_auto: bool,
    pub ocr_photo: bool,
    pub ocr_document: Option<crate::ocr::Document>,
    /// Páginas cuyas imágenes se leen (`--pages`).
    pub ocr_pages: (u32, u32),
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
            compare_images: false,
            ocr_auto: false,
            ocr_photo: false,
            ocr_document: None,
            ocr_pages: (1, u32::MAX),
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
/// Poner a `true` lo devuelto lo desactiva.
pub fn watchdog(ms: u64) -> Arc<AtomicBool> {
    let done = Arc::new(AtomicBool::new(false));
    let off = done.clone();
    if std::thread::Builder::new()
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            if off.load(Ordering::Acquire) {
                return;
            }
            timeout(ms);
        })
        .is_err()
    {
        timer_error(TzError::limit(
            "cannot start watchdog within resource limits",
        ));
    }
    done
}

/// Un solo temporizador reiniciable para todo el lote. Al cerrar el canal, termina.
pub fn file_timer(ms: u64) -> Res<std::sync::mpsc::Sender<std::time::Instant>> {
    use std::sync::mpsc::{RecvTimeoutError, channel};
    use std::time::{Duration, Instant};
    let (tx, rx) = channel::<Instant>();
    std::thread::Builder::new()
        .spawn(move || {
            let Ok(mut start) = rx.recv() else { return };
            loop {
                let remaining = Duration::from_millis(ms).saturating_sub(start.elapsed());
                match rx.recv_timeout(remaining) {
                    Ok(next) => start = next,
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => timeout(ms),
                }
            }
        })
        .map_err(|_| TzError::limit("cannot start inspection timer"))?;
    Ok(tx)
}

fn timeout(ms: u64) -> ! {
    let e = TzError::new(
        Code::Timeout,
        format!("processing exceeded {ms} ms"),
        "narrow the request (--pages/--section/fewer files) or raise --timeout-ms (several files: --batch-timeout-ms)",
    );
    timer_error(e)
}

fn timer_error(e: TzError) -> ! {
    let _ = writeln!(
        std::io::stderr(),
        "{}",
        serde_json::json!({ "error": e.to_json(None) })
    );
    std::process::exit(e.code.exit());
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
