# Arquitectura de tamiz

Mapa para orientarse antes de tocar código. Es la fuente de verdad del *porqué*
y del *dónde*; el *qué hace cada función* está en el propio código.
Regenerar el grafo de módulos si cambia:

```bash
for f in src/*.rs src/formats/*.rs; do echo "$f: $(grep -oE 'crate::[a-z_]+' "$f" | sort -u | tr '\n' ' ')"; done
```

## Pipeline de `extract` (orden invariante)

```mermaid
flowchart LR
  A[main::expand<br/>rutas y globs] --> B[main::load<br/>tope tamaño · StdoutMute]
  B --> C[formats::parse<br/>detección por bytes/extensión]
  C --> D[parser de formato<br/>límites zip/inflate · texto oculto fuera]
  D --> E[Doc::finalize<br/>Unicode invisible · ids de sección]
  E --> F[risk::assess<br/>firmas · detector]
  F -->|block + riesgo ≥ medio| X[[exit 16]]
  F --> G[select::apply<br/>--section --pages --table --sheet]
  G --> S[search::apply<br/>--query BM25]
  S --> H[risk::redact<br/>si --on-injection redact]
  H --> I[render::choose_auto<br/>coste por nodo]
  I --> J[select::fit<br/>--max-tokens · on-overflow]
  J --> K[main::envelope<br/>untrusted_document · id = hash]
```

`probe` y `outline` comparten B→F y terminan en `probe::probe` / `probe::outline`
(JSON). Un único punto de salida de errores: `main::emit_err` (JSON en stderr,
código de `error::Code`). `main` envuelve todo en `catch_unwind`: un pánico es
código 1, no un aborto.

Excepción controlada para `extract --schema-only`: `main::load_json_schema`
aplica el límite de bytes y abre archivo/stdin como flujo; `data::json_schema`
usa `BufReader` y un `serde::de::Visitor` que compacta arrays mientras los lee.
Un escáner de riesgo acotado procesa también claves y valores omitidos; el
resultado compacto vuelve a `Doc::finalize` y al resto del pipeline común.

## Privacidad en los límites de salida

El supervisor MCP abre el archivo confinado y pasa al hijo el descriptor y una etiqueta sintética
con la extensión necesaria para detectar el formato. Los avisos omiten consultas y rutas. La CLI
conserva el origen local en stdout. En `schema-only`, la muestra 0 sustituye los escalares por
tipos después del análisis de riesgo del flujo. MCP la usa por defecto. En XLSX el escaneo de
visibilidad usa coordenadas originales antes del recorte de filas y columnas y del análisis del documento.

## Módulos y dependencias

```mermaid
flowchart TD
  main --> formats & risk & select & render & probe & safety & error & doc
  formats --> doc & error & safety
  select --> doc & error & render & tokens
  render --> doc & error & tokens
  probe --> doc & render
  risk --> doc & detector
  main --> inspect & ocr
  inspect --> detector & doc & risk
  formats --> ocr
  detector --> models & safety & doc
  safety --> error
```

| Módulo | Responsabilidad | Notas para tocarlo |
|---|---|---|
| `main.rs` | CLI (clap), lotes, sobre, avisos | Todo stdout se emite al final; `normalize_args` convierte `tamiz FILE` en `extract`; `-` lee una única entrada stdin bajo los límites habituales. |
| `error.rs` | `Code` (exit) y `TzError` con `suggested_action` | Código nuevo → README, `schema.json` y skill. |
| `safety.rs` | `Limits`, zip seguro, contador del asignador global, `RLIMIT_AS`, watchdog, `StdoutMute` | El guard de heap emite error 13 con `write`/`_exit` sin asignar; Linux descuenta del presupuesto el espacio virtual ya ocupado para que se adelante a `RLIMIT_AS`. El watchdog hace `process::exit(14)`: no apto para un servidor en el mismo proceso (ver R-11). |
| `doc.rs` | AST común (`Block`, `Node`, `Doc`) y saneado de texto | Todo formato produce esto; lo nuevo (correo, código) también. |
| `lib.rs` (`fuzzing`) | Wrapper oculto para dirigir bytes a `formats::parse` en cargo-fuzz | La feature está apagada por defecto; no cambia el CLI ni expone la API de los parsers. |
| `formats/*` | Un parser por formato | `text::compact_log` limpia ANSI y agrupa duplicados consecutivos con `--input-format log`, y `text::log` conserva las líneas en bloques de código que `risk.rs` analiza como prosa. `pdf.rs` es el más grande (~1800 líneas): `parse` → `page_ops` (une los flujos de la página) → reescritura de páginas → `Collector` → `build`. `pdf_inflate.rs` mide con tope todo flujo que lopdf 0.42 pueda decodificar, imitándolo filtro a filtro (Flate con reintento raw, LZW, ASCII85); si se sube lopdf, revisar que siga imitándolo (`decoders_match_lopdf`). Lo que lopdf descomprime al cargar (`/ObjStm`, xref) se mide antes sobre los bytes crudos con un analizador léxico propio, nunca buscando texto. |
| `risk.rs` | Firmas, normalización (`fold`), redacción, id del sobre | Las regex se compilan bajo demanda y los literales obligatorios evitan evaluar firmas irrelevantes; las cargas ofuscadas sin literal seguro siempre se comprueban. `Harmless` son las excepciones (frases técnicas): estrechas, y sin efecto si lo que sigue habla al modelo; al ampliarlas, añadir también el intento de colarse a `technical_phrases_do_not_shield_an_attack`. El id es hash del contenido. |
| `inspect.rs`, `inspect/` | Inspección y localización privada | `fields` localiza intervalos UTF-8 en unidades visibles. `layers` compara motivos de los bloques marcados por los parsers con `Node.origin`. El texto del documento no determina su procedencia. |
| `detector.rs` | Detector de órdenes a una IA en dos escalones (R-18) | `risk::assess` le pasa la prosa (sin tablas ni código salvo logs); `StreamScanner` no lo usa. Escalón 1 (`linear`) embebido desde `assets/detector/p6n.bin`: debe dar las notas del prototipo (`linear_notes_match_the_research_prototype`). Escalón 2 (`context`, candle) solo por configuración, cargado una vez por proceso (`OnceLock`) si algún trozo pasa la primera puerta, y solo si cabe en el presupuesto de memoria (`safety::heap_left`). Cualquier fallo de un modelo: aviso `MODEL_UNAVAILABLE` y se sigue sin él. R-32 libera el mapeo antes de construir el tokenizador. Las ventanas idénticas reutilizan resultados solo dentro de la misma pasada. Mantener el límite de 32 ventanas por documento. |
| `ocr.rs`, `ocr/` | Lector de imágenes (R-13), solo con `--ocr` | `read_image` es la única entrada de los formatos: gasta el presupuesto (`Limits.ocr_left`, por archivo), respeta `--pages` y captura pánicos; `None` deja la imagen en `UNREAD_IMAGES`. `decode` comprueba las dimensiones antes de descodificar. `net`, `scale` y `lines` vienen del prototipo (`tamiz-modelos/lector`); el filtro (`MIN_CONFIDENCE`, `plausible`) se calibró con PDF reales. |
| `models.rs` | Modelos por rol: `modelos.json`, `sha256` | Lee la configuración una vez; un rol desconocido se ignora. Las pruebas unitarias no leen la del usuario; las de `tests/detector.rs` fijan `TAMIZ_MODELOS`. |
| `select.rs` | Selección y ajuste a presupuesto | `fit_nodes`: estimación por nodo + ajuste exacto; se renderiza varias veces. |
| `search.rs` | Tokenización y ranking BM25 de fragmentos | Índice invertido ordenado por término; empate estable por posición; selectores estructurales los conserva `main`. |
| `render.rs` | md/csv/json/yaml/xml y escape | `choose_auto` necesita el coste en tokens de cada nodo. |
| `tokens.rs` | Conteo o200k propio, idéntico a tiktoken | Vocabulario precompilado por `build.rs` (desde `assets/o200k_base.tiktoken`) en tablas embebidas; hash compartido en `bpe_hash.rs` (incluido con `include!` a ambos lados). tiktoken-rs solo queda como dev-dependency para el test dorado `counts_match_tiktoken`. |
| `web.rs`, `web/transport.rs` | Única puerta a la red: política de destinos y tipos; transporte con plazo y topes | El parser se elige por `Content-Type`, sin pasar por `formats::parse`. Todo cambio pasa `scripts/test_web_net.sh`. |
| `db.rs` | Lectura de SQLite sin SQL del usuario | La consulta la construye `select`; el authorizer solo permite la tabla pedida. El modo de apertura depende del WAL. SQLite reserva en C: lo limita `RLIMIT_AS`. |
| `diff.rs`, `diff/` | Cambios entre dos documentos | `main::diff_files` carga y puntúa los dos (`screen`, común con `process`) antes de comparar. `sections` empareja secciones, `seq` alinea textos y `table` filas. Todo lo cuadrático pasa por `Work`: agotado, compara por bloques. Ajusta su propio presupuesto, por cambios completos. |
| `probe.rs` | Perfil y outline en JSON | `next` guía al agente: `extract`/`outline`/`ocr`. |

## Dónde cae cada historia del roadmap

| Historia | Zona |
|---|---|
| R-01 banco | `scripts/bench.py`, `scripts/bench_corpus.py`, `docs/bench-base.json` |
| R-02 fuzzing | `fuzz/` (nightly), wrapper opt-in en `lib.rs`, `tests/fixtures/fuzz/` |
| R-03 tokenizador | `tokens.rs`, `bpe_hash.rs`, `build.rs`, `assets/` |
| R-04 descompresión PDF | `formats/pdf_inflate.rs`; bucle de flujos de `pdf::parse` |
| R-05 OOM | `safety.rs` (asignador global), `main.rs` |
| R-06 stdin | `main::expand`/`load`, `formats::parse` (olfateo), modo log en `formats/text.rs` |
| R-07 BM25 | `search.rs` entre `select::apply` y `select::fit`; evalúa el documento ya puntuado por riesgo |
| R-08 esquemas | `formats/data.rs` (`serde::de::Visitor`, arrays muestreados, ventana de riesgo acotada) |
| R-09 correo | nuevo `formats/mail.rs`; reutiliza `formats/html.rs` |
| R-10 tablas PDF | `formats/pdf.rs`: `Collector`/`Line` (conservar *spans*) y `build` |
| R-11 MCP | nuevo `mcp.rs`; se invoca a sí mismo como proceso hijo |
| R-15 web | nuevo `web.rs`: política de destinos y saltos, con resolver y conector inyectables; `web/transport.rs`: DNS, TCP, TLS y HTTP acotados; `main::web_cmd` → `main::process` |
| R-16 SQLite | nuevo `db.rs` → `main::db_cmd` → `main::process`; opciones de salida comunes con `web` en `main::OutArgs` |
| R-17 diff | nuevo `diff.rs` y `diff/` → `main::diff_cmd`; sobre común `main::envelope_from` |
| R-12 código | nuevo `formats/code.rs` (tree-sitter → AST común) |
| R-13 OCR | `ocr.rs`; las imágenes se leen en cada formato (`pdf.rs` `image_gray`, `docx.rs`, `pptx.rs`), siempre por `ocr::read_image` |
| R-18 detector | `detector.rs` (llamado desde `risk::assess`), `models.rs`, `assets/detector/` |

## Frontera para los dominios futuros

La dirección doc → web → SQLite, los controles de seguridad requeridos y los
criterios de delegación viven en [DIRECCION.md](DIRECCION.md). `web.rs` y `web/` contienen la política y el
transporte de R-15, con su subcomando. `db.rs` contiene R-16. `diff.rs` contiene R-17.

**Piezas comunes, revisado el 2026-12-10 con `web` y `db` terminados:** no se añade ninguna capa.
Comparten opciones (`main::OutArgs`), parser contenido (`parse_guarded`), riesgo, selección y
presupuesto (`process`), avisos y sobre. Cada dominio solo aporta su lectura y devuelve un `Doc`.
Lo que queda repetido en `web_cmd` y `db_cmd` son los límites de arranque (tres líneas) y la sugerencia de
error; lo demás difiere a propósito: plazo con margen de red, origen citado o no, y avisos propios.
Un trait de dominio ocuparía más que lo que ahorra. `diff` (R-17) no es un dominio de lectura: usa `load` y `screen` y produce
cambios, no un `Doc`.

| Dominio futuro | Punto de integración previsto | Condición arquitectónica |
|---|---|---|
| `tamiz doc` | `main::expand/load`, `formats::*`, `Doc`, `risk`, `select`, `render` | R-06…R-08 ya implementadas; reutilizar el pipeline y no repetir R-04/R-05. |
| `tamiz web` | Implementado (R-15): `web.rs` → `main::process` | Contrato y límites en [WEB.md](WEB.md). |
| `tamiz db` | Implementado (R-16): `db.rs` → `main::process` | Contrato y límites en [DB.md](DB.md). |
| `tamiz diff` | Implementado (R-17): `main::diff_files` → `diff::compare` → `diff::fit` | Contrato y límites en [DIFF.md](DIFF.md). |
| `tamiz repo` | sin punto asignado | Aplazado; no introducir tree-sitter ni dependencia de git hasta validar necesidad. |

## Pruebas

- Unitarias en cada módulo; contrato e integración en `tests/cli.rs` sobre todos
  los fixtures (`tests/fixtures/`, regenerables con `pdf_fixtures.py` y `pptx_fixtures.py`).
- CI (`.github/workflows/`): `cargo fmt --check`, `clippy -D warnings`, `cargo test --locked`.
