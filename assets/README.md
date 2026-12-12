# assets

- `o200k_base.tiktoken`: vocabulario BPE o200k_base de OpenAI tiktoken
  (licencia MIT, https://github.com/openai/tiktoken), copiado sin cambios de
  tiktoken-rs 0.12.1. `build.rs` lo convierte en tablas que se embeben en el
  binario (`src/tokens.rs`), así contar tokens no construye nada al arrancar.
- `detector/p6n.bin`: pesos del escalón 1 del detector de órdenes a una IA (R-18), 262 152 bytes,
  sha256 `3fa62aac8121c79cdb6f001cdc63622c46c5f8e795b52ddd15e3ec557874a551`. Clasificador lineal
  propio (escala y sesgo en f32 y 2^18 pesos de un byte), entrenado con ejemplos escritos para
  ello, webs y el conjunto Mirror (Apache-2.0); sin documentos personales. Cómo se entrenó:
  `docs/research/inyecciones.md`.
