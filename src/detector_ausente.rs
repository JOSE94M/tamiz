//! Detector de órdenes por modelo no incluido en esta compilación (`nucleo` sin
//! `nativo`). Las firmas de `risk` siguen activas; solo falta el aviso
//! `ai_command_model`. `nucleo::capacidades` lo declara.

pub struct Hit {
    pub weight: u32,
    pub models: String,
}

pub fn scan(_text: &str) -> Option<Hit> {
    None
}
