# assets

- `o200k_base.tiktoken`: vocabulario BPE o200k_base de OpenAI tiktoken
  (licencia MIT, https://github.com/openai/tiktoken), copiado sin cambios de
  tiktoken-rs 0.12.1. `build.rs` lo convierte en tablas que se embeben en el
  binario (`src/tokens.rs`), así contar tokens no construye nada al arrancar.
