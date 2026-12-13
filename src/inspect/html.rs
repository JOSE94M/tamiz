//! Informe sin recursos externos. No se inserta texto, ruta ni nombre de modelo del usuario.
use serde_json::Value;
use std::fmt::Write;

fn reasons(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|code| match code {
            "hidden_text" => "Texto oculto",
            "hidden_unicode" => "Caracteres invisibles",
            "low_contrast" => "Contraste bajo",
            "ai_command_model" => "Posible orden a una IA según el modelo",
            "role_override" => "Cambio de rol",
            "system_delimiter" => "Delimitador de sistema",
            "injection_command" => "Intento de cambiar instrucciones",
            "ai_addressed" => "Mensaje dirigido a una IA",
            "ai_command" => "Orden a una IA",
            "exfiltration" => "Posible divulgación de datos",
            "obfuscated_payload" => "Contenido ofuscado",
            "turn_markers" => "Marcas de conversación",
            "role_hint" => "Indicio de rol",
            "delimiter_hint" => "Indicio de delimitador",
            _ => "Otra señal",
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn render(reports: &[Value], summary: &Value) -> String {
    let mut s = String::from(include_str!("header.html"));
    let policy = match summary["policy"].as_str() {
        Some("strict") => "Estricta · bloquea también la cobertura parcial",
        Some("block") => "Bloqueo · riesgo medio o alto",
        _ => "Revisión · sin bloqueo automático",
    };
    write!(s, "<p>{policy}</p><dl>").unwrap();
    for (field, title, class) in [
        ("total", "Documentos", ""),
        ("review", "Por revisar", "warn"),
        ("blocked", "Bloqueados", "stop"),
        ("errors", "Con error", "stop"),
    ] {
        let n = summary[field].as_u64().unwrap_or_default();
        let style = if n == 0 { "" } else { class };
        write!(
            s,
            "<div><dt>{title}</dt><dd class=\"{style}\">{n}</dd></div>"
        )
        .unwrap();
    }
    s.push_str("</dl>");
    for (i, r) in reports.iter().enumerate() {
        let (class, label) = match r["decision"].as_str() {
            Some("review") => ("warn", "Revisar"),
            Some("block") => ("stop", "Bloqueado"),
            Some("no_signal") => ("ok", "Sin señales"),
            _ => ("stop", "Error de lectura"),
        };
        write!(
            s,
            "<article class=\"{class}\"><h2><span>Documento {:02}</span>{label}</h2>",
            i + 1
        )
        .unwrap();
        if let Some(error) = r["error"].as_str() {
            let code: String = error
                .chars()
                .filter(|c| c.is_ascii_uppercase() || *c == '_')
                .collect();
            write!(s, "<p>No se pudo inspeccionar · {code}</p></article>").unwrap();
            continue;
        }
        let c = &r["coverage"];
        let level = match r["risk"].as_str() {
            Some("high") => "alto",
            Some("medium") => "medio",
            Some("low") => "bajo",
            _ => "sin indicios",
        };
        let coverage = if c["partial"] == true {
            "Cobertura parcial"
        } else {
            "Sin omisiones declaradas"
        };
        write!(s, "<p>Riesgo {level} · {coverage}</p>").unwrap();
        write!(s,
            "<p class=metrics><span>Bloques · {}</span><span>Ventanas con contexto · {} de {}</span>\
             <span>Imágenes sin leer · {}</span><span>Adjuntos · {}</span></p>",
            c["blocks"],c["contextual"],c["candidates"],c["unread_images"],c["attachments"]
        ).unwrap();
        if c["candidates"] != c["contextual"] {
            s.push_str("<p>Quedaron candidatos sin comprobar con el modelo contextual.</p>");
        }
        if c["pairs_omitted"] != 0 {
            write!(
                s,
                "<p>Pares de párrafos omitidos · {}</p>",
                c["pairs_omitted"]
            )
            .unwrap();
        }
        if let Some(fields) = r["fields"].as_array() {
            write!(
                s,
                "<p>Campos localizados · {} · Omitidos · {}</p>",
                fields.len(),
                r["fields_omitted"]
            )
            .unwrap();
        }
        if c["ocr_enabled"] == true {
            write!(s, "<p>Intentos de lectura OCR · {}</p>", c["ocr_attempts"]).unwrap();
        }
        if let Some(layers) = r["layers"].as_array() {
            for layer in layers {
                let scope = if layer["page"] == 0 {
                    "Documento".to_owned()
                } else {
                    format!("Página {}", layer["page"])
                };
                write!(s, "<p>{scope} · Comparación de señales</p>").unwrap();
                if layer["has_text"] == false {
                    s.push_str("<p>Sin texto independiente para contrastar.</p>");
                }
                for (key, label) in [
                    ("image_only", "Solo imagen"),
                    ("text_only", "Solo texto"),
                    ("shared", "Ambas capas"),
                ] {
                    let signals = reasons(&layer[key]);
                    if !signals.is_empty() {
                        write!(s, "<p>{label} · {signals}</p>").unwrap();
                    }
                }
            }
            if r["layers_omitted"] != 0 {
                write!(s, "<p>Comparaciones omitidas · {}</p>", r["layers_omitted"]).unwrap();
            }
        }
        if c["hidden"] != 0 || c["truncated"] != 0 {
            write!(
                s,
                "<p>Fragmentos ocultos excluidos · {} &nbsp; Ventanas truncadas · {}</p>",
                c["hidden"], c["truncated"]
            )
            .unwrap();
        }
        let signals = reasons(&r["reasons"]);
        if !signals.is_empty() {
            write!(s, "<p>{signals}</p>").unwrap();
        }
        if let Some(items) = r["findings"].as_array().filter(|v| !v.is_empty()) {
            write!(
                s,
                "<details open><summary>Ubicaciones · {}</summary><ol>",
                items.len()
            )
            .unwrap();
            for f in items {
                write!(s, "<li>Bloque {}", f["block"]).unwrap();
                match f["source"].as_str() {
                    Some("image") => s.push_str(" · Imagen"),
                    Some("mixed") => s.push_str(" · Origen mixto"),
                    _ => {}
                }
                if let Some(end) = f["block_end"].as_u64() {
                    write!(s, "–{end}").unwrap();
                }
                if f["page"] != 0 {
                    write!(s, " · Página {}", f["page"]).unwrap();
                }
                if let Some(cell) = f["cell"].as_array() {
                    write!(s, " · Fila {} · Columna {}", cell[0], cell[1]).unwrap();
                }
                write!(s, " — {}</li>", reasons(&f["reasons"])).unwrap();
            }
            s.push_str("</ol></details>");
        }
        if r["findings_omitted"] != 0 {
            write!(
                s,
                "<p>Ubicaciones adicionales omitidas · {}</p>",
                r["findings_omitted"]
            )
            .unwrap();
        }
        s.push_str("</article>");
    }
    s.push_str("</main><footer>Los documentos siguen el orden de entrada. La ausencia de señales no garantiza que el contenido sea seguro. Verifica los originales antes de tomar decisiones.</footer></body></html>\n");
    s
}
