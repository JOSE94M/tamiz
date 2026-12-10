# R-09: decisión previa sobre MIME

Versión inspeccionada localmente: `mail-parser 1.0.4` de Stalwart, Apache-2.0 o MIT, Rust mínimo 1.98. El entorno de prueba usa Rust 1.100.1. No se ha añadido todavía al manifiesto. Para reproducir la inspección: `cargo info mail-parser@1.0.4` y consultar los siguientes archivos en la fuente descargada por Cargo.

- `Cargo.toml`: sin características por defecto. Dependencias directas normales: encodify, hashify, memchr y simdutf8. No activar `serde` ni `full_encoding` sin un caso de aceptación. No es una dependencia libre de `unsafe`: hay intrínsecos SIMD en `src/scan/x86.rs`. Falta medir el tamaño del binario tras integrarla.
- `src/parser/mod.rs`: configurar `max_parts(1000)`, `max_depth(16)` y `max_encoded_nesting(0)` antes del parseo. Examinar los indicadores `LIMIT_REACHED` antes de usar el cuerpo. No confundir un documento parcialmente analizado con un éxito.
- `src/view/part.rs`: los cuerpos se decodifican bajo demanda. No llamar a `decoded`, `decode_into` ni `decoded_len` en adjuntos: este último puede decodificar Base64 malformado. Propuesta de contrato inequívoca: informar la longitud de `raw_body()` como **bytes MIME codificados**, sin atribuirles tamaño binario decodificado.
- `src/view/message.rs`: no usar la conversión automática `body_text` para HTML. Seleccionar una parte de texto real por tipo, y conservar el saneado y la señal de texto oculto de `formats/html.rs` para la alternativa HTML. Evaluar cabeceras y citas antes de omitir contenido en el renderizado.

Siguiente comprobación: pruebas CLI de selección de cuerpo, charset, metadatos de adjuntos y límites antes de implementar. La evaluación del crate no acredita todavía soporte `.eml` en tamiz.
