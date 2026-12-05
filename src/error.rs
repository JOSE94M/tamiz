//! Errores tipados con código de salida semántico y acción sugerida (HU-07).

use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    Internal = 1,
    Args = 2,
    Io = 3,
    Unsupported = 4,
    Empty = 10,
    Encrypted = 11,
    Budget = 12,
    Limit = 13,
    Timeout = 14,
    Parse = 15,
    Injection = 16,
}

impl Code {
    pub fn name(self) -> &'static str {
        match self {
            Code::Internal => "INTERNAL",
            Code::Args => "INVALID_ARGS",
            Code::Io => "IO",
            Code::Unsupported => "UNSUPPORTED_FORMAT",
            Code::Empty => "EMPTY_OR_SCANNED",
            Code::Encrypted => "ENCRYPTED",
            Code::Budget => "BUDGET_EXCEEDED",
            Code::Limit => "RESOURCE_LIMIT",
            Code::Timeout => "TIMEOUT",
            Code::Parse => "PARSE_ERROR",
            Code::Injection => "INJECTION_BLOCKED",
        }
    }
    pub fn exit(self) -> i32 {
        self as i32
    }
}

#[derive(Debug, Clone)]
pub struct TzError {
    pub code: Code,
    pub msg: String,
    pub action: String,
}

pub type Res<T> = Result<T, TzError>;

impl TzError {
    pub fn new(code: Code, msg: impl Into<String>, action: impl Into<String>) -> Self {
        TzError {
            code,
            msg: msg.into(),
            action: action.into(),
        }
    }
    pub fn parse(msg: impl Into<String>) -> Self {
        Self::new(
            Code::Parse,
            msg,
            "file is corrupt or malformed; try `tamiz probe` or skip this file",
        )
    }
    pub fn limit(msg: impl Into<String>) -> Self {
        Self::new(
            Code::Limit,
            msg,
            "treat the file as hostile (zip bomb) or oversized and skip it; only the size cap is adjustable (--max-file-mb)",
        )
    }
    pub fn encrypted() -> Self {
        Self::new(
            Code::Encrypted,
            "file is encrypted or password-protected",
            "ask the user for a decrypted copy; tamiz never handles passwords",
        )
    }

    pub fn to_json(&self, path: Option<&str>) -> serde_json::Value {
        let mut e = json!({
            "code": self.code.name(),
            "exit": self.code.exit(),
            "message": self.msg,
            "suggested_action": self.action,
        });
        if let Some(p) = path {
            e["path"] = json!(p);
        }
        e
    }
}
