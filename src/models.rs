//! Modelos declarados por rol (R-18). El código conoce roles (`detector_lineal`,
//! `detector_contexto`, `ocr`), no nombres ni rutas: los dice `modelos.json`
//! (ruta de `TAMIZ_MODELOS`; vacía, ninguno; sin definir,
//! `$XDG_CONFIG_HOME/tamiz/modelos.json` o `~/.config/tamiz/modelos.json`).
//!
//! ```json
//! {"detector_contexto": {"nombre": "m5", "version": "2026-12-12", "ruta": "m5",
//!   "formato": "bert-safetensors", "sha256": {"model.safetensors": "…", "…": "…"}}}
//! ```
//! `ruta` relativa cuenta desde el fichero. `sha256` es un hash para un fichero o
//! un objeto `fichero → hash` para una carpeta. Un rol desconocido se ignora.

use serde_json::{Map, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub struct Model {
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    pub format: String,
    sha: Value,
}

/// Lo que dice la configuración de un rol.
pub enum Entry {
    NotConfigured,
    Model(Model),
    Invalid(String),
}

fn config_path() -> Option<PathBuf> {
    // Las pruebas unitarias no leen la configuración de quien las ejecuta.
    if cfg!(test) {
        return None;
    }
    match std::env::var_os("TAMIZ_MODELOS") {
        Some(p) if p.is_empty() => None,
        Some(p) => Some(PathBuf::from(p)),
        None => {
            let base = std::env::var_os("XDG_CONFIG_HOME")
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))?;
            let p = base.join("tamiz").join("modelos.json");
            p.is_file().then_some(p)
        }
    }
}

/// La configuración, leída una vez por proceso. Si no se puede leer, avisa y queda vacía.
fn config() -> &'static (Option<PathBuf>, Map<String, Value>) {
    static C: OnceLock<(Option<PathBuf>, Map<String, Value>)> = OnceLock::new();
    C.get_or_init(|| {
        let Some(path) = config_path() else {
            return (None, Map::new());
        };
        // Un fichero de configuración no necesita más de 1 MiB.
        let read = std::fs::File::open(&path).and_then(|f| {
            let mut s = String::new();
            f.take(1 << 20).read_to_string(&mut s).map(|_| s)
        });
        match read
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str::<Map<String, Value>>(&s).map_err(|e| e.to_string()))
        {
            Ok(m) => (Some(path), m),
            Err(e) => {
                warn("config", &format!("{}: {e}", path.display()));
                (Some(path), Map::new())
            }
        }
    })
}

pub fn entry(role: &str) -> Entry {
    let (file, map) = config();
    let Some(v) = map.get(role) else {
        return Entry::NotConfigured;
    };
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let (Some(name), Some(ruta), Some(format)) = (s("nombre"), s("ruta"), s("formato")) else {
        return Entry::Invalid("needs nombre, ruta and formato".into());
    };
    let Some(sha) = v.get("sha256").filter(|h| h.is_string() || h.is_object()) else {
        return Entry::Invalid("needs sha256".into());
    };
    let dir = file
        .as_deref()
        .and_then(Path::parent)
        .unwrap_or(Path::new(""));
    Entry::Model(Model {
        name,
        version: s("version").unwrap_or_default(),
        path: dir.join(ruta),
        format,
        sha: sha.clone(),
    })
}

impl Model {
    /// Modelo de un fichero, de como mucho `max` bytes: se devuelve leído, para usar
    /// los mismos bytes que se han comprobado.
    pub fn verify_file(&self, max: u64) -> Result<Vec<u8>, String> {
        let Value::String(h) = &self.sha else {
            return Err("sha256 must be one hash for a one-file model".into());
        };
        let mut b = Vec::new();
        open_regular(&self.path)?
            .take(max + 1)
            .read_to_end(&mut b)
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        if b.len() as u64 > max {
            return Err(format!("{}: larger than {max} bytes", self.path.display()));
        }
        check(&self.path, &hex(digest(&b[..])?), h)?;
        Ok(b)
    }

    /// Modelo de una carpeta: comprueba el `sha256` de cada fichero, sin cargarlo
    /// entero en memoria, y que estén los ficheros `needed`.
    pub fn verify_dir(&self, needed: &[&str]) -> Result<(), String> {
        let Value::Object(files) = &self.sha else {
            return Err("sha256 must list the files of the folder".into());
        };
        if let Some(f) = needed.iter().find(|f| !files.contains_key(**f)) {
            return Err(format!("sha256 does not list {f}"));
        }
        for (f, h) in files {
            if Path::new(f).components().count() != 1 {
                return Err(format!("{f}: sha256 keys are file names"));
            }
            let p = self.path.join(f);
            check(
                &p,
                &hex(digest(open_regular(&p)?)?),
                h.as_str().unwrap_or(""),
            )?;
        }
        Ok(())
    }
}

/// Solo ficheros normales: un dispositivo o una tubería no acabarían de leerse.
fn open_regular(p: &Path) -> Result<std::fs::File, String> {
    let f = std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?;
    match f.metadata() {
        Ok(m) if m.is_file() => Ok(f),
        _ => Err(format!("{}: not a regular file", p.display())),
    }
}

fn check(p: &Path, got: &str, want: &str) -> Result<(), String> {
    if got.eq_ignore_ascii_case(want.trim()) {
        Ok(())
    } else {
        Err(format!("{}: sha256 does not match", p.display()))
    }
}

fn digest(mut r: impl Read) -> Result<aws_lc_rs::digest::Digest, String> {
    let mut ctx = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA256);
    let mut buf = vec![0u8; 1 << 16];
    loop {
        match r.read(&mut buf) {
            Ok(0) => return Ok(ctx.finish()),
            Ok(n) => ctx.update(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn hex(d: aws_lc_rs::digest::Digest) -> String {
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Aviso en stderr: el modelo no se usa y tamiz sigue sin él.
pub fn warn(role: &str, message: &str) {
    let w = serde_json::json!({"warning": {"code": "MODEL_UNAVAILABLE", "role": role, "message": message,
        "suggested_action": "tamiz goes on without this model; fix the path or sha256 in the models file (`tamiz schema` lists them)"}});
    let _ = writeln!(std::io::stderr().lock(), "{w}");
}
