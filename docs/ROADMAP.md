# Roadmap de tamiz (R-01…R-17)

Plan de evolución acordado el 2026-12-06 a partir de la propuesta "Tamiz como
preprocesador universal", contrastada con el código. Los ids son `R-NN` para no
chocar con los `HU-0N` que ya citan los comentarios de `src/` (v0.1).

Cada historia se ejecuta con el [protocolo](#protocolo-por-historia) y queda
**terminada** solo cuando cumple todos sus criterios de aceptación y el
verificador da verde. Mapa del código: [ARQUITECTURA.md](ARQUITECTURA.md).

## Principios que ninguna historia rompe

- **Contrato:** stdout = solo datos; stderr = una línea JSON por aviso o error;
  código de salida semántico (tabla en el README). Todo flag nuevo entra en
  `tamiz schema` (`schema.json`) y en los tests de contrato de `tests/cli.rs`.
- **Determinismo:** misma entrada y flags → bytes idénticos. Nada de
  `HashMap` en el orden de salida; los empates se rompen por posición en el
  documento; los `f64` se comparan con `total_cmp` y se suman en orden fijo.
- **Pipeline de seguridad invariante:** límites → texto oculto fuera →
  puntuación de inyección → selección/presupuesto → sobre `<untrusted_document>`.
  Ninguna entrada nueva (stdin, correo, código) se lo salta.
- **Recursos acotados:** toda lectura o descompresión pasa por un contador con
  tope (`safety::Limits`); todo bucle sobre datos hostiles es lineal o
  `O(n log n)`; todo lo que puede crecer tiene un error 13 asociado.
- **Local por defecto y sin procesos externos:** no telemetría ni ejecución de
  binarios de terceros. La futura excepción de red será únicamente el comando
  explícito `tamiz web`, sujeto a la política de [DIRECCION.md](DIRECCION.md).
- **Alcance del proyecto:** el rumbo y los límites para web, SQLite, diff,
  recursos y delegación están en [DIRECCION.md](DIRECCION.md). Esa guía no
  convierte por sí sola propuestas en historias implementables: cada capacidad
  nueva necesita historia, contrato y aceptación propios.
- **Peso del binario y tiempo de compilación no son criterio** (decisión de
  Chema, 2026-12-06). Sí lo son el tiempo y la memoria *en ejecución*.

## Línea base medida (2026-12-06)

Equipo de desarrollo, 16 hilos, `target/release`, binario de 13,8 MB. Primera
medida con `/usr/bin/time`; la línea base viva es `docs/bench-base.json` (R-01).

| Caso | Tiempo | RSS máx. |
|---|---|---|
| `tamiz --help` / `tamiz schema` | 0,00 s | 5,5 MB |
| `.txt` de dos líneas, `.docx`/`.xlsx` de fixtures | 0,08–0,11 s | 61–63 MB |
| PDF de 301 págs. (21 MB, 130 k tokens), `probe` o `extract` | 1,0 s | 92 MB |
| Mismo PDF con `--max-tokens 60000` | 1,5 s | 92 MB |

Corpus sintético de R-01 (tiempo mínimo de 5 ejecuciones):

| Caso | Tiempo | RSS máx. |
|---|---|---|
| PDF 300 págs. comprimido, `extract` | 0,43 s | 65 MB |
| XLSX 100 k filas, `--max-tokens 4000 --on-overflow sample` | 2,4 s | 173 MB |
| JSON 50 k objetos (8,5 MB) | 1,5 s | 226 MB |
| HTML 5 MB | 1,1 s | 88 MB |

Conclusión: **~80 ms y ~56 MB de cada invocación son la carga del tokenizador
o200k** (`src/tokens.rs`), da igual el tamaño del documento. Es la mejora más
grande y transversal disponible (R-03). Los casos grandes de XLSX, JSON y
HTML son los siguientes candidatos: perfilar antes de abrir una historia.

## Fases y orden

| Fase | Historias | Por qué en este orden |
|---|---|---|
| 0. Medir | R-01 banco de rendimiento · R-02 fuzzing | Sin medida no hay "mejora real"; el fuzzing destapa fallos antes de añadir superficie. |
| 1. Blindar y abaratar | R-03 tokenizador · R-04 descompresión PDF · R-05 OOM determinista · R-14 firmas | Agujeros conocidos y coste fijo de cada llamada. |
| 2. Capacidades documentales | R-06 stdin · R-07 `--query` BM25 · R-08 `--schema-only` | Cerrar primero la base reutilizable para la dirección de producto. |
| 3. Integración y formatos | R-11 MCP · R-09 correo · R-10 tablas PDF | Reordenables según uso real; conservar el pipeline y medir. |
| 4. Investigación / aplazadas | R-12 AST de código (R-13 OCR, implementada) | No bloquean doc/web/db; revisar demanda y coste antes de iniciar. |
| Siguiente rumbo | R-15 lectura web → R-16 SQLite de solo lectura → `tamiz diff` | Contratos en [WEB.md](WEB.md) y [DB.md](DB.md); diff en [DIFF.md](DIFF.md). |

Descartado (y por qué): OCR mediante `ocrmypdf`/`tesseract` externos (rompe
"sin procesos externos" y el determinismo); poda de *stack traces* por lenguaje
(reglas frágiles, fuera del dominio documental: el agente ya tiene `tail`/`grep`);
`--infer-types` con rangos (`jq` lo cubre); deduplicación de hilos `.mbox`
(se reconsidera tras R-09 si hay demanda).

---

## Fase 0: medir

### R-01 · Banco de rendimiento y memoria reproducible

**Para** poder afirmar cualquier mejora con números, **quiero** un script que
mida tiempo, RSS y tokens de salida sobre un corpus fijo y lo compare con una
línea base guardada.

- `scripts/bench.py` (Python, solo biblioteca estándar): para cada caso
  (fixtures + corpus sintético), ejecuta el binario release N=5 veces y mide con
  `os.wait4` el tiempo de pared y la RSS máx. de cada hijo; emite JSON (tiempo
  mínimo y mediana, RSS, bytes y hash de stdout, código de salida).
- `scripts/bench_corpus.py` genera el corpus en `target/bench/` de forma
  determinista (semilla fija): PDF de 300 págs., XLSX de 100 k filas, JSON de 50 k
  objetos, HTML de 5 MB. `TAMIZ_BENCH_EXTRA=dir` suma documentos reales locales
  que no se versionan.
- `docs/bench-base.json`: línea base versionada (depende del equipo).
  `--compare` marca regresión si el tiempo mínimo empeora > 10 % y > 10 ms, si la
  RSS empeora > 10 % y > 2 MB, si cambia el código de salida o si la salida no es
  determinista; un cambio de salida es una nota que hay que confirmar.

**Errores:** si falta el binario release, el corpus o la línea base, sale con
mensaje claro y código 2; un caso que falla se reporta con su código, no aborta el resto.
**Memoria/CPU:** el script no carga resultados en memoria más allá del JSON; los
casos se ejecutan en serie para no falsear tiempos.
**Aceptación:** dos ejecuciones seguidas dan medianas con variación < 5 %;
`--compare` detecta una regresión inyectada a mano (línea base manipulada) y da
0 regresiones en limpio.
**Agentes:** sesión principal (skill `batch-script-progress`) · `tamiz-verificador` lo ejecuta.

### R-02 · Fuzzing de parsers con límites activos

**Para** detectar pánicos, cuelgues y consumos desbocados antes que un
atacante, **quiero** objetivos de `cargo fuzz` por formato.

- `fuzz/` con un objetivo por parser (`pdf`, `docx`, `pptx`, `sheet`, `epub`,
  `html`, `data`, `text`) que llama a `formats::parse` con `Limits::default()`.
- Corpus inicial = `tests/fixtures/`. Diccionarios mínimos por formato
  (`/FlateDecode`, `w:vanish`, `<script>`…).
- Cada fallo encontrado se convierte en fixture de regresión en `tests/fixtures/fuzz/`
  y en un test.

**Errores:** un pánico dentro de un parser debe acabar como código 1 o 15 con
JSON en stderr (hoy `main` lo captura); el fuzzing verifica que ningún caso
cuelga más de 10 s ni supera 2 GB (`-timeout=10 -rss_limit_mb=2048`).
**Memoria/CPU:** requiere nightly solo en `fuzz/`; el crate principal sigue en stable.
**Aceptación:** 30 min por objetivo sin fallos nuevos sin triar; los hallazgos
quedan como tests en verde.
**Agentes:** `tamiz-adversario` (prepara corpus y diccionarios, tría fallos) ·
sesión principal (arregla) · skill `security-audit` en modo revisión puntual.

---

## Fase 1: blindar y abaratar

### R-03 · Tokenizador sin coste de arranque

**Para** que cada llamada no pague ~80 ms y ~56 MB fijos, **quiero** que el
conteo o200k arranque en milisegundos con conteos idénticos a los actuales.

Hipótesis que hay que confirmar perfilando primero (`perf` o `cargo flamegraph`):
el coste es decodificar el base64 de ~200 k rangos, insertarlos en un `HashMap`
y compilar la regex de pretokenización.

Opciones, de menor a mayor esfuerzo; elegir con datos:
1. **Contar solo cuando haga falta**: hoy `auto` usa costes por nodo
   (`render::choose_auto`); evaluar si un estimador barato (bytes/caracteres)
   basta para decidir el formato y reservar el BPE para `--max-tokens`,
   `probe` y `outline`. Cambia `tokens_est` si se aplica a `probe`: no aplicarlo ahí.
2. **Tabla precompilada**: `build.rs` genera en tiempo de compilación una tabla
   de rangos ordenada (búsqueda binaria) o un `phf`, embebida en `.rodata`:
   cero inserciones en tiempo de ejecución. Pretokenización con la regex ya
   compilada de forma perezosa o sustituida por un escáner escrito a mano.
3. **Crate alternativo** con inicialización rápida (evaluar `bpe-openai` de
   github/rust-gems u otro), siempre que dé conteos idénticos.

**Errores:** el conteo no puede fallar en ejecución (la tabla se valida en
`build.rs`); si se cambia de implementación, un test dorado compara el conteo
con `tiktoken-rs` sobre un corpus multilingüe (ES/EN/CJK/emoji/código) y
exige igualdad exacta.
**Memoria/CPU:** la tabla vive en `.rodata` (páginas compartidas, no RSS
privada); objetivo `.txt` pequeño ≤ 10 ms y ≤ 15 MB de RSS.
**Aceptación:** test dorado en verde; `bench --compare` muestra la mejora en todos
los casos pequeños y ninguna regresión en los grandes.
**Agentes:** skill `research` (opciones y crates) → sesión principal (skills
`investigate-first` + `tdd`) → `tamiz-verificador`.

**Resultado (2026-12-06):** opción 2. Perfil: de los ~63 ms de `o200k_base()`,
23 ms eran decodificar el base64 y llenar el `HashMap`, y el resto copias que contar
no usa (mapa inverso, vector ordenado); la regex solo 2,3 ms. Ahora `build.rs`
genera una tabla hash embebida (`assets/o200k_base.tiktoken` → `OUT_DIR`) y
`tokens.rs` reimplementa la fusión BPE de tiktoken (lineal y con montículo para
trozos ≥ 100 bytes). Test dorado contra tiktoken-rs (corpus multilingüe, trozos
largos y 1500 cadenas pseudoaleatorias), con mutaciones comprobadas. Salida
idéntica en los 13 casos del banco. Documentos pequeños: 75 → 15 ms y 60 → 17 MB;
todo el corpus grande baja ~40 MB. El objetivo de ≤ 10 ms no se alcanza porque
quedan ~12 ms de compilar las firmas de `risk.rs` (R-14).

### R-04 · Tope de descompresión PDF completo

**Para** cerrar las bombas de descompresión en PDF, **quiero** que todo flujo
que lopdf pueda decodificar se mida con tope, sea cual sea su cadena de filtros.

Huecos detectados al leer el código (confirmar cada uno con un fixture que hoy
**no** dé 13):
- `pdf.rs` solo mide si el **primer** filtro es `FlateDecode`: una cadena
  `[/ASCII85Decode /FlateDecode]` no se mide, y lopdf 0.42 sí decodifica
  cadenas (Flate, LZW y ASCII85).
- `[/FlateDecode /FlateDecode]`: solo se mide la primera capa.
- `LZWDecode` (lopdf usa `weezl` sin tope) no se mide nunca.
- `Inflate::measure` usa `ZlibDecoder`; si la cabecera zlib es inválida cuenta 0,
  pero lopdf reintenta con *raw deflate* saltando 2 bytes: bomba sin medir.
- `prescan_load_streams` (flujos `/ObjStm` y `/XRef`) comparte los mismos huecos.
- `RunLengthDecode` no lo implementa lopdf 0.42 (devuelve error): sin riesgo
  hoy, pero el test debe fijarlo por si sube la versión.

Solución: un medidor que recorra la cadena de filtros entera con decodificadores
propios en *streaming* y tope por capa y total (Flate con reintento raw, LZW con
`weezl` en modo stream, ASCII85/Hex, RunLength), aplicado a todo flujo no imagen
y al pre-escaneo.

**Errores:** superar el tope → 13 con `suggested_action` actual; un flujo
corrupto no cuenta (lopdf fallará igual y la página se pierde, no el documento).
**Memoria/CPU:** medir sin guardar (búfer fijo de 64 KiB); coste lineal en
bytes descomprimidos, acotado por los propios topes.
**Aceptación:** un fixture por hueco (generado en `pdf_fixtures.py`) da 13;
los fixtures existentes siguen dando lo mismo; README sin la línea de "LZW/RunLength
sin tope".
**Resultado (2026-12-06):** los seis huecos confirmados en rojo y cerrados en
`formats/pdf_inflate.rs`. Aparecieron tres más al implementar: flujos de
`/Contents` declarados `/Subtype /Image` (no se medían y la reescritura los lee),
capas intermedias que se inflan aunque la última no emita nada (lopdf las tiene
enteras en memoria) y cadenas de miles de filtros (desbordamiento de pila; ahora
máx. 8 → 13). Bombas en release: exit 13 con ~7 MB de RSS en < 0,05 s.
**Agentes:** `tamiz-adversario` (fixtures, primero en rojo) → sesión principal
(skill `surgical-patch`) → skill `security-audit` (revisión puntual de `pdf.rs`)
→ `tamiz-verificador`.

### R-05 · Falta de memoria determinista (código 13 en vez de aborto)

**Para** que el agente reciba siempre un error interpretable, **quiero** que
quedarse sin memoria acabe en código 13 con JSON, no en `SIGABRT` sin salida.

Hoy `--max-mem-mb` fija `RLIMIT_AS`: al superarlo, la asignación falla y Rust
aborta sin escribir nada. Propuesta: un `GlobalAlloc` envoltorio de `System`
que contabilice bytes vivos con un atómico; si una asignación superaría el
90 % de `--max-mem-mb`, escribe el JSON de error con `libc::write` sobre un búfer
estático (sin asignar) y sale con `libc::_exit(13)`. `RLIMIT_AS` queda como red
de seguridad.

**Errores:** el mensaje JSON es fijo y precompuesto; nunca se asigna memoria en
la ruta de error.
**Memoria/CPU:** contador atómico de bytes vivos (`fetch_add`/`fetch_sub`) por
asignación/liberación; vigilar el coste con el banco R-01. El objetivo inicial
(< 2 %) se revisa tras medir el caso PDF grande.
**Aceptación:** test de integración con `--max-mem-mb 64` sobre el PDF sintético
grande → código 13 y una línea JSON válida en stderr; sin cambios en el resto de tests.
**Agentes:** sesión principal (skill `tdd`) → `tamiz-verificador`.

**Resultado (2026-12-07):** el commit anterior (`da68f08`) aborta con código 134
ante el fixture final y solo escribe `memory allocation ... failed`; se añadió
`pdf_memory_pressure.pdf` (3000 páginas, 1,7 MB comprimido, generado por
`pdf_fixtures.py memory_pressure`). El asignador global lleva bytes vivos con
`fetch_add`/`fetch_sub`; al superar el presupuesto Linux escribe un JSON estático
con `libc::write` y sale con `_exit(13)`. `RLIMIT_AS` queda como respaldo y la
salida normal no cambia. El test de integración comprueba exit 13, JSON válido y
stdout vacío; en release la prueba tarda 1,21 s y alcanza ~51,1 MiB RSS.

Verificación: fmt, clippy, 87 unitarios, 13 de integración y el banco de 13 casos
verdes, con 0 regresiones. Frente a la línea base, el PDF de 300 páginas queda
+3,1 % (15 ejecuciones; dentro del umbral del banco); XLSX +0,9 %, JSON +1,0 % y
HTML +1,0 %. Los casos pequeños bajan respecto a la base R-03 por la optimización
R-14. Se ajusta el objetivo de coste: el contador cuesta algo más del 2 % en ese
PDF, pero se mantiene por debajo del umbral de regresión de 10 % + 10 ms.

### R-14 · Arranque de las firmas de inyección

**Para** bajar el coste fijo restante de cada llamada (~12 ms tras R-03),
**quiero** que las firmas de `risk.rs` no se compilen enteras en cada ejecución.

Perfil (2026-12-06, compilación + primer uso de cada regex): exfiltración 5,5 ms
(repeticiones `{0,300}`/`{0,100}`/`{0,80}` de clases Unicode negadas); las tres de
`role_override` e `injection_command` ~1–1,4 ms cada una (el `tail`
`[^.!?\n]{0,200}` explica ~3,7 ms en total); `fold` (`\b(?:\w[ .\-_]){3,}\w\b`) 1,1 ms.

Opciones, a decidir con fixtures adversarios delante (es código de seguridad):
1. **`tail` en código:** quitarlo de la regex y extender el final de la
   coincidencia hasta 200 caracteres que no sean `.!?\n`. Equivalente exacto porque
   es el último elemento y puede casar vacío.
2. **Prefiltro literal por firma:** compilar y ejecutar una firma solo si el texto
   ya plegado (`fold`, que aplica NFKC) contiene alguno de sus literales
   obligatorios (p. ej. `send` o `!` para exfiltración). Riesgo: el `(?i)` de
   `regex` usa plegado de mayúsculas Unicode simple; demostrar con un test sobre
   todos los caracteres cuyo plegado da ASCII que el prefiltro no deja pasar
   variantes (ſ, K de Kelvin…).
3. Reescribir las cotas `{0,N}` como comprobaciones en código cuando el resultado
   sea demostrablemente idéntico.

**Errores:** ninguno nuevo; la detección no puede cambiar: los fixtures `*_attack*`
y un corpus de evasión dan el mismo `risk` antes y después.
**Memoria/CPU:** objetivo ≤ 5 ms de inicialización de firmas.
**Aceptación:** banco con `.txt` ≤ 8 ms; mismos `risk`/`reasons` en todos los
fixtures y en el corpus de evasión; test de plegado si se usa la opción 2.
**Agentes:** `tamiz-adversario` (corpus de evasión primero) → sesión principal →
skill `security-audit` (revisión puntual) → `tamiz-verificador`.

**Resultado parcial (2026-12-06, opción 1):** las cuatro firmas con cola
(`role_override` ×3, `injection_command`) ya no llevan `[^.!?\n]{0,200}`;
`Sig::spans` extiende la coincidencia en código y la redacción la usa. El test
`tail_in_code_matches_old_regex` compara posición a posición con la regex
antigua (fixtures + casos hostiles; detecta cola 199 y olvidar `?`). Banco: `txt`
17,0 → 14,0 ms, `docx` 17,1 → 12,4, `html-attack` 16,9 → 12,7, `xlsx-small`
17,0 → 12,9; 0 regresiones y salidas idénticas.

**Resultado parcial (2026-12-07, opción 2):** cada firma guarda los literales
necesarios para poder coincidir y su regex se compila al primer uso. Firmas sin
prefijo seguro (cargas base64/hex) siguen ejecutándose siempre. Un test recorre
todos los valores escalares Unicode y prueba que cualquier carácter que `(?i)`
acepta como letra ASCII conserva esa letra tras `fold` y minúsculas; fixtures
adversarios cubren ſ, Kelvin y mayúsculas, además de texto benigno. Clippy y las
94 pruebas unitarias + 41 de CLI pasan. En el banco de 14 casos: 0 regresiones,
salidas idénticas; `.txt` 17 → 5,3 ms y suelo RSS 20,3 → 17,6 MB. Bajan también
PDF de 300 páginas 0,350 → 0,299 s y HTML de 5 MB 1,040 → 0,683 s.

**Cierre (2026-12-08):** en cinco ejecuciones del binario release, el caso
`txt` dio 5,2 ms de mínimo y 5,7 ms de mediana (objetivo ≤ 8 ms). El banco
completo dio cero regresiones en 14 casos. Se comparó `probe` con un binario
del mismo parser que usaba las firmas de `c669b09`, anteriores al prefiltro.
En los 33 documentos comparados coincidieron el nivel y los motivos de riesgo
cuando había clasificación, incluidos los cuatro casos Unicode de R-14. Los
dos documentos cifrados conservaron el resultado sin clasificación y la hoja
que excede el límite conservó el código 13. La equivalencia de la primera
optimización la comprueba `tail_in_code_matches_old_regex`. Se conservan las
cotas internas de las regex (opción 3) porque las dos optimizaciones medidas
ya cumplen el objetivo de arranque del CLI.

---

## Fase 2: capacidades

### R-06 · Entrada estándar (`-`) y modo `log` mínimo

**Para** encadenar tamiz en tuberías (`curl … | tamiz - `, `cargo test 2>&1 | tamiz - --input-format log`),
**quiero** leer de stdin con los mismos límites y el mismo sobre.

- `-` como única ruta; no añadir un alias `--stdin`. Formato por `--input-format` o, si falta, por
  olfateo de bytes (`infer`, `%PDF`, `PK`, `<html`, `{`/`[`); texto por defecto.
- Lectura con `Read::take(max_file_bytes + 1)`: si llega al tope → 13.
- stdin siempre genera sobre con `source="stdin"`; el `id` hash del contenido
  renderizado coincide con el del mismo contenido pasado desde archivo.
- `--input-format log`: quita secuencias ANSI y agrupa líneas idénticas
  consecutivas como `[x47] mensaje`. Nada más (ver "Descartado").
- No combinable con lotes (`-` junto a otras rutas → 2).

**Errores:** stdin vacío → 10; stdin que es un TTY sin datos → 2 con acción
"pasa datos por tubería"; el watchdog de `--timeout-ms` cubre el productor que
nunca cierra (→ 14).
**Memoria/CPU:** entrada y salida compactada acotadas por `--max-file-mb` y el
  guard global; ANSI y agrupación se recorren en una pasada sin asignar por línea.
**Aceptación:** tests de integración con tubería para PDF, HTML, texto y log;
tope de tamaño → 13; timeout con productor infinito → 14; mismo `id` que el
archivo equivalente.
**Agentes:** sesión principal (skill `lean-build`) → `tamiz-adversario` (flujo
infinito, binario por stdin, ANSI malicioso) → `tamiz-verificador`.

### R-07 · Búsqueda léxica BM25 (`--query`)

**Para** localizar información en documentos largos con títulos genéricos sin
leerlos enteros, **quiero** `--query "términos"` que devuelva los fragmentos más
relevantes bajo `--max-tokens`, en orden de documento.

- **Unidades:** cada `Node` del AST común (párrafo, elemento de lista, fila de
  tabla con su cabecera, bloque de código). Cada fragmento conserva su ruta de
  sección (`§ 2.1 Título`) y su página (`[p.N]` si hay `--page-marks`).
- **Orden en el pipeline:** después de parsear (texto oculto ya fuera) y de
  puntuar el riesgo; antes de la selección por presupuesto. `--section` y
  `--pages` filtran *antes* de indexar.
- **Tokenización:** NFKD, minúsculas, sin diacríticos, separación por no
  alfanuméricos, mínimo 2 caracteres, lista corta y estática de palabras vacías
  ES/EN. Sin *stemming* en la primera versión.
- **BM25** con k1 = 1,2 y b = 0,75; puntuaciones `f64` sumadas en orden de
  términos de la consulta; ordenación por `(score desc, posición asc)` con `total_cmp`.
- **Selección:** se toman fragmentos por puntuación hasta llenar el presupuesto
  (por defecto 2000 si no hay `--max-tokens`) y se reordenan por posición;
  entre fragmentos no contiguos se emite una línea `…`.
- **Sin coincidencias:** stdout vacío, aviso `NO_MATCH` en stderr, código 0.
  Coincidencia = al menos un término de la consulta presente (no hay umbral de
  puntuación: BM25 no tiene escala absoluta).

**Errores:** consulta vacía o solo con palabras vacías → 2 con acción; las
combinaciones inválidas (`--query` con `--table`/`--sheet`) → 2.
**Memoria/CPU:** índice invertido `Vec` ordenado por término (no `HashMap`
iterado) ≈ O(tokens del documento); puntuación O(fragmentos × términos). Para
el PDF de 130 k tokens, objetivo < 50 ms sobre el parseo.
**Aceptación:** tests deterministas (misma salida en 100 ejecuciones);
fixture "Cláusula 1…N" donde la respuesta está en la cláusula 7; fixture con
palabras clave en texto oculto que **no** sube al top-1; `schema.json`, README y
skill actualizados (la skill cambia su flujo: `probe` → `--query` cuando la tarea
es una pregunta concreta).
**Agentes:** sesión principal (skills `codebase-design` para el módulo `search.rs`
+ `tdd`) → `tamiz-adversario` (relleno de palabras clave, texto oculto) →
`tamiz-verificador` → skill `ponytail-review`.

### R-08 · Compactador de esquemas (`--schema-only`) para JSON

**Para** entender la forma de un JSON gigante sin leer miles de registros,
**quiero** que los arrays homogéneos se reduzcan a ejemplos y un marcador.

- Arrays con más de N elementos (N = 2, `--schema-sample N`) → los N primeros +
  `"… (+1420 items omitted)"`. Arrays polimórficos: agrupar por firma de claves
  ordenada y conservar un ejemplo por firma (en orden de primera aparición)
  mientras quepa en el presupuesto.
- Salida en el formato pedido (`json`, `yaml`, `md`).
- YAML y XML como **entrada** quedan fuera de esta historia (son formatos
  nuevos; abrir historia propia si hace falta).
- Los ejemplos conservados pasan por el detector de inyección como cualquier texto.

**Errores:** profundidad > 128 → código 13; JSON corrupto → 15; límite de
archivo/memoria/plazo conserva los códigos 13/14 existentes.
**Memoria/CPU:** `serde::de::Visitor` consume el archivo en streaming, conserva
solo ejemplos por array (máx. 32 formas adicionales), y evalúa riesgo en ventanas
de hasta 64 KiB con 512 caracteres de solape. El pico también depende del elemento JSON
actual y del tamaño de una cadena antes de su recorte; ambos quedan acotados por
los límites globales de Tamiz. Una muestra de texto se recorta a 16 KiB. Tiempo
lineal respecto a los bytes de entrada, ya que el riesgo se evalúa incluso en
los valores omitidos.
**Aceptación:** JSON sintético de 50 k objetos → salida < 1 % del tamaño
original con claves presentes; riesgo en valores omitidos; fixture de
anidamiento profundo → 13; presupuesto pequeño conserva error 12 si ni la
primera unidad cabe. El objetivo <100 MB para un JSON de 256 MB requiere
medición antes de afirmarlo y no se da por probado con el fixture de 50 k.
**Agentes:** sesión principal (skill `lean-build`) → `tamiz-verificador`.

### R-09 · Correo electrónico `.eml`

**Para** leer correos guardados como archivo con la misma defensa que el resto
de documentos (son un canal habitual de inyección indirecta), **quiero** soporte `.eml`.

- Parser con el crate `mail-parser` (Rust puro; MIME, Quoted-Printable, Base64,
  charsets heredados → UTF-8).
- Cabeceras conservadas: `From`, `To`, `Cc`, `Date`, `Subject`; resto fuera.
- Cuerpo: `text/plain` si existe; si no, `text/html` por el sanitizador de
  `formats/html.rs` (fuera píxeles de rastreo, estilos y texto oculto, que
  cuentan como señal de riesgo).
- Bloques citados (`> …`, "-----Original Message-----", "El … escribió:")
  colapsados a `[cita: N líneas]` salvo `--keep-quotes`.
- `probe` lista adjuntos `[nombre, mime, bytes]` sin extraerlos.
- El detector de inyección analiza también `Subject` y el nombre visible del remitente.

**Errores:** MIME malformado → 15; correo sin cuerpo legible → 10; adjuntos
no se decodifican nunca (no hay tope que vigilar ahí).
**Memoria/CPU:** límite de partes MIME (p. ej. 1000) y de profundidad de
anidamiento multipart (p. ej. 16) → 13; decodificación con el tope común de `Limits`.
**Aceptación:** fixtures: correo HTML con texto oculto e instrucciones →
`risk` medio/alto y sobre; correo en Windows-1252 → UTF-8 correcto; correo con
1 adjunto → aparece en `probe`; bomba de partes MIME → 13.
**Agentes:** skill `research` (confirmar `mail-parser`: mantenimiento, `unsafe`,
dependencias) → sesión principal → `tamiz-adversario` → skill `security-audit`
(revisión puntual) → `tamiz-verificador`.

### R-10 · Tablas en PDF por geometría

**Para** que las tablas de PDF salgan como CSV y no como texto mezclado,
**quiero** reconstruirlas a partir de la posición de los glifos.

- Hoy `Collector` une los glifos en `Line { text, x0, x1, y, … }`: perder los
  huecos internos impide ver columnas. Paso 1: conservar *spans* (tramos de
  texto separados por un hueco > 1,5 × ancho medio de carácter) con su `x0/x1`.
- Paso 2, por página: una tabla candidata son ≥ 3 líneas consecutivas con ≥ 2
  *spans* cuyos `x0` caen en las mismas columnas (tolerancia 2 pt) y celdas
  cortas (media < 40 caracteres). Dos columnas de prosa (celdas largas, una
  línea por *span* que continúa abajo) **no** es tabla.
- Si es tabla → `Block::Table`; si hay duda → se queda como texto (preferir
  falsos negativos).
- Tablas que cruzan página: solo si la cabecera se repite (fase posterior).

**Errores:** la heurística no puede fallar: en el peor caso deja el texto como hoy.
**Memoria/CPU:** O(spans × columnas) por página, con columnas acotadas (≤ 30);
se procesa página a página sin retener *spans* de páginas anteriores.
**Aceptación:** fixtures generados: factura con tabla de 5×4 → CSV exacto;
artículo a dos columnas → sin tabla; tabla sin bordes con números alineados a la
derecha → detectada; ningún cambio en la salida de los fixtures actuales sin tablas;
README y skill sin "PDF: sin tablas".
**Agentes:** skill `prototype` (probar la heurística con PDFs reales locales
antes de integrarla) → sesión principal (skill `tdd`) → `tamiz-verificador`.

---

## Fase 3: integración

### R-11 · Servidor MCP (`tamiz mcp`)

**Para** usar tamiz desde clientes sin shell (Claude Desktop, Cursor),
**quiero** un servidor MCP por stdio con las mismas herramientas y el mismo contrato.

Diseño: **supervisor fino que se invoca a sí mismo**. `tamiz mcp` habla
JSON-RPC 2.0 (escrito a mano sobre `serde_json`, sin tokio) y por cada llamada
lanza `tamiz extract|probe|outline …` como proceso hijo con los mismos flags.
Ventajas: el `--timeout-ms`, el `RLIMIT_AS` y un pánico afectan solo al hijo
(hoy el watchdog hace `process::exit`, que mataría un servidor en el mismo
proceso); el contrato es idéntico por construcción. Coste: arranque por
llamada, que R-03 deja en milisegundos (hacer R-03 antes).

- Herramientas `tamiz_probe`, `tamiz_outline`, `tamiz_extract`, con
  `inputSchema` generado desde la misma fuente que `tamiz schema`.
  Descripciones cortas: se cargan en el contexto del cliente en cada sesión.
- Código de salida ≠ 0 del hijo → resultado con `isError: true` y el JSON de stderr.
- `--root-dir <ruta>`: toda ruta se canonicaliza (resolviendo enlaces simbólicos)
  y debe quedar dentro; si no → error de argumentos sin tocar el archivo.
- Ningún byte en stdout fuera del protocolo (los avisos del hijo van en el resultado).

**Errores:** JSON-RPC malformado → error `-32700`/`-32600` sin cerrar el servidor;
hijo que no arranca → `isError` con causa; EOF en stdin → salida limpia 0.
**Memoria/CPU:** el servidor no carga documentos (solo pasa rutas); un hijo por
llamada, en serie (sin concurrencia en la primera versión).
**Aceptación:** test de integración que habla JSON-RPC con el binario
(`initialize`, `tools/list`, `tools/call` bien y con error); `--root-dir` rechaza
`../../etc/passwd` y un enlace simbólico que sale fuera; prueba manual en Claude Desktop.
**Agentes:** skill `research` (versión vigente de la especificación MCP) →
sesión principal → skill `security-audit` (path traversal, enlaces simbólicos) → `tamiz-verificador`.

### R-12 · Código fuente con tree-sitter (`outline`, `--symbol`, `--skeleton`)

**Para** revisar archivos de código enormes o de origen no fiable con poco
contexto, **quiero** el mapa de símbolos, extraer uno solo o ver solo firmas.

- Gramáticas estáticas: Rust, Python, TypeScript/JavaScript, Go, Java, C/C++.
- `outline`: símbolos en recorrido en profundidad del AST con
  `[ruta, tipo, línea_ini, línea_fin, tokens]`.
- `--symbol Tipo::metodo` (con su documentación; `--with-imports` añade los `use`/`import`).
- `--skeleton`: cuerpos sustituidos por `{ … }` / `...`.
- Comentarios y literales de cadena pasan por el detector de inyección.
- La skill deja de decir "Not for source code" solo para estos casos.

**Errores:** nodos `ERROR` → se extrae lo recuperable y aviso `PARTIAL_PARSE`
(código 0); archivo binario → 15; símbolo inexistente → 2 con los más parecidos.
**Memoria/CPU:** tree-sitter es lineal; usar su tope de tiempo de parseo
(callback de progreso) enlazado a `--timeout-ms`; límite de profundidad de
recorrido (p. ej. 512) → 13 ante anidamiento hostil.
**Aceptación:** fixture por lenguaje con `outline` dorado; `--skeleton` de un
archivo de 1000 líneas con < 15 % de sus tokens; comentario con inyección →
riesgo y sobre; archivo con error de sintaxis → símbolos válidos + aviso.
**Agentes:** sesión principal (skill `codebase-design`: un `formats/code.rs`
que produce el AST común) → `tamiz-adversario` → `tamiz-verificador`.

---

## Fase 4: investigación

### R-13 · OCR embebido: leer solo las imágenes que tamiz ya detecta

**Para** que el texto de una imagen (tabla pegada, captura, escaneo) llegue al agente y pase el control de riesgo,
**quiero** que `--ocr` lea con el lector propio solo las imágenes que tamiz ya marca como no leídas
(`UNREAD_IMAGES`) y las páginas escaneadas (`needs_ocr`), sin herramientas externas.

Prueba hecha (2026-12-11/12, [research/ocr.md](research/ocr.md)): lector propio en Rust, pesos de 4 MB, 59 MB de memoria,
96–97 % de palabras, topes de píxeles y tinta con códigos 3 y 13. `ocrs` descartado.

Decisiones (2026-12-12):
- **Solo con `--ocr`, nunca por defecto.** Leer una página cuesta ~0,57 s, unas 10 veces la extracción entera de un PDF
  normal. Sin la opción se mantiene el aviso `UNREAD_IMAGES`, con páginas, que ya le dice al agente dónde repetir con
  `--ocr --pages N`. Así el coste lo decide quien pregunta y nunca crece sin avisar.
- **Solo las imágenes, no la página entera.** tamiz ya sabe qué imágenes grandes hay y en qué página: se descodifica
  la imagen incrustada (JPEG o Flate, ya con topes) y se lee esa región. No hace falta pintar la página.
- **Topes:** como mucho N imágenes por archivo (`--ocr-max-images`, por defecto 20) y el `--timeout-ms` de siempre; lo
  que quede sin leer sigue en `UNREAD_IMAGES`. Hilos acotados (`--ocr-threads`, por defecto 2).
- **Bloque por imagen.** Hoy tamiz solo cuenta las imágenes por página (con la parte de página que ocupan, para no
  avisar de logotipos); no deja un bloque en el texto. Hay que guardar cada imagen como bloque en su sitio del orden de
  lectura (su posición sale de la matriz con que la pinta el PDF; en DOCX y PPTX, del propio XML) para leer ese bloque.
- **Salida:** el texto va donde estaba la imagen, marcado como leído por OCR (`[imagen p.N, OCR]`), y pasa por el mismo
  pipeline: límites → oculto → riesgo (firmas y detector, R-18) → presupuesto → sobre.
- **Modelo por configuración** (ver «Modelos» en R-18): rol `ocr`; sin modelo disponible, `--ocr` sale con un error
  claro y nada más cambia.

Coste medido (2026-12-12): ~0,03 s fijos por imagen más ~0,04–0,05 s por línea de texto; un logotipo o una foto
cuestan centésimas, una página llena de texto 0,7–0,8 s. En un diagrama sin texto el lector **inventó 3 líneas de
basura**: antes de integrarlo, descartar las líneas de poca confianza.

**Implementada el 2026-12-12** (rama `r-13-ocr`, por orden expresa): `src/ocr.rs` y `src/ocr/` (red, escala y
líneas portadas del prototipo), modelo solo por configuración (rol `ocr`, `lector-v1`; los pesos no van en el binario
porque su origen está sin publicar). PDF: imágenes JPEG y Flate/LZW (gris, RGB, CMYK, ICC; 1 y 8 bits), medidas antes de
descomprimir; el texto entra en el orden de lectura por la altura de la imagen. DOCX: tras su párrafo, o en su celda.
PPTX: tras el texto de la diapositiva. Un fallo o pánico del lector, o una lectura sin texto, deja la imagen en
`UNREAD_IMAGES`. Revisión de seguridad con siete hallazgos, todos corregidos con test: filtros PDF no medibles
(Flate + RunLength inflaba 1 GB), tope de columnas por línea (8192) y por imagen (400 000), lectura vacía que quitaba
el aviso, OCR unido al texto de la página siguiente, relaciones DOCX rotas, imagen repetida leída dos veces.
Filtro calibrado con 30 PDF reales del máster (442 líneas): confianza > 0,9 y al menos una palabra de 3 letras o un
número de 2 cifras; quita los trazos de dibujos (`+b a+b / %`) y conserva rúbricas, diagramas y portadas. Coste real:
de 0,06 a 1,4 s y de 0,10 a 2,7 s en dos temas con portada fotográfica (80 y 134 MB). Tests: `tests/ocr.rs`
(los que leen necesitan `TAMIZ_TEST_OCR`). Falta: otra CPU, escaneos de verdad (fotos de móvil), y JBIG2/CCITT/JPEG 2000.

---

### R-18 · Detector de órdenes a una IA en dos escalones

**Para** avisar de órdenes escondidas para una IA aunque estén reformuladas o en otro idioma,
**quiero** añadir al control de riesgo un detector en dos escalones, sin procesos externos.

Prueba hecha (2026-12-11/12, [research/inyecciones.md](research/inyecciones.md)): escalón 1, clasificador lineal
(262 KB, unos ms por documento); escalón 2, multilingual-e5-small adaptado (modelo 5) con candle, solo para los trozos
que el lineal deja pasar (como mucho 32 por documento). En Rust: mismas notas que en Python, salida idéntica con
cualquier número de hilos, 0,9 s de mediana por documento suelto en una carpeta real, casi todo carga del modelo.

Decisiones (2026-12-12):
- El resultado entra en `risk` y `risk_reasons` (`ai_command_model`) como una señal más; las firmas se mantienen.
- Si el escalón 2 no está disponible, va solo el 1 y el sobre lo dice; nunca falla la extracción por eso.
- Para varios archivos o MCP, el modelo se carga una vez por proceso.

**Modelos: parte del sistema, declarados en configuración.** El código conoce los *roles* (`ocr`, `detector_lineal`,
`detector_contexto`), no nombres ni rutas fijas:
- Un fichero de configuración (p. ej. `~/.config/tamiz/modelos.toml`, o la ruta de `TAMIZ_MODELOS`) dice, por rol:
  nombre, versión, ruta, formato y `sha256`. Cambiar o renombrar un modelo es editar ese fichero, no el código.
- Los pequeños (lector 4 MB, lineal 262 KB) pueden ir dentro del binario como valor por defecto, sustituible por
  configuración. Los grandes (modelo 5, ~470 MB) van siempre fuera y son opcionales.
- tamiz comprueba el `sha256` antes de usar un modelo; si falta o no coincide, aviso `MODEL_UNAVAILABLE` y se sigue sin él.
- `tamiz schema` y `probe` dicen qué modelos hay activos, y el sobre anota el modelo usado: misma entrada, mismas
  opciones y mismos modelos ⇒ mismos bytes.
- Añadir un rol nuevo más adelante (otro detector, otro idioma) es añadir una entrada, no cambiar el formato.

Implementada el 2026-12-12 en la rama `r-18-detector`, por orden expresa del usuario, con los dos escalones; los
modelos se declaran en `modelos.json` (JSON, no TOML: tamiz ya lee JSON). Queda pendiente: otra CPU, recortar el
vocabulario del modelo 5 a los idiomas usados (~470 MB), bajar su carga (~0,9 s por proceso, con el `sha256`) y su
memoria (~1,3 GB), y cómo se entrega el modelo grande. En MCP cada llamada es un proceso, así que lo carga cada vez.

---

## Mejoras reales esperadas

Objetivos que hay que medir con R-01, no promesas:

| Mejora | Hoy | Objetivo | Historia |
|---|---|---|---|
| Coste fijo por llamada | ~80 ms, ~61 MB → 15 ms, 17 MB (R-03) → 12–14 ms (R-14 opción 1) | ≤ 8 ms | R-03, R-14 |
| Pregunta concreta sobre un PDF de 130 k tokens | `outline` + varias `--section` (3–5 llamadas, 5–20 k tokens) | 1 llamada `--query`, ≤ 2 k tokens | R-07 |
| JSON de 50 k objetos | tabla o código enteros (≈ todo el archivo) | forma + ejemplos (< 1 %) | R-08 |
| JSON grande (`--schema-only`) | ~185 MB RSS / 8 MB de salida (50 k registros) | 17,7 MB RSS / 389 B medidos | R-08 |
| Bombas PDF por cadenas de filtros, LZW o raw deflate | sin tope | código 13 | R-04 |
| Falta de memoria | aborto sin mensaje | código 13 + JSON | R-05 |
| Tablas de PDF | texto mezclado | CSV | R-10 |
| Clientes sin shell | no disponible | servidor MCP | R-11 |

## Protocolo por historia

1. Leer la historia aquí y su zona en [ARQUITECTURA.md](ARQUITECTURA.md).
   Una rama por historia: `r-NN-nombre`.
2. **Rojo primero:** `tamiz-adversario` (y/o la sesión principal) añade los
   fixtures y tests de aceptación; deben fallar.
3. Implementar con el cambio mínimo completo (skills `ponytail` y la que indique la historia).
4. `tamiz-verificador`: fmt, clippy `-D warnings`, tests y
   `python3 -I scripts/bench.py --compare`. Verde o vuelta al paso 3.
5. Revisión: skill `ponytail-review`; además `security-audit` (revisión puntual,
   no auditoría completa) si la historia toca límites, parsers o rutas.
6. Actualizar contrato y documentación del usuario: `schema.json`, README
   (flags, códigos, límites conocidos) y `skill/SKILL.md`.
7. Marcar la historia en la tabla de estado y hacer commit (uno por historia).

## Estado

R-28 a R-32 corresponden al 13 de diciembre de 2026 y permanecen en local sobre la PR #26.

Corte histórico: **2026-12-10**, sobre `revision-pr1` (hija de `r-15-contrato-web` en `15969b1`). «Cerrada» describe la historia en esta línea de trabajo, no una publicación ni una fusión en `master`. Los commits y resultados son evidencia histórica, no pruebas reejecutadas en esta revisión.

**Prioridad del usuario (2026-12-08): R-10 primero y R-02 última en la cola.** El seguimiento de fuzzing queda aplazado, con sus fallos abiertos; no bloquea el trabajo en tablas PDF.

| Historia | Estado y evidencia | Próxima acción o condición de cierre |
|---|---|---|
| R-01 · Banco | Cerrada, 2026-12-06. Banco reproducible y línea base en `e5d8c7a`. | Mantener la comparación por historia. No actualizar la base para ocultar regresiones. |
| R-02 · Fuzzing | **Aplazada, última en la cola.** Ocho objetivos preparados (`2e42f8e`), correcciones PDF hasta `9a15939`. El CLI devuelve 13 en el caso de RSS, pero eso no valida el harness instrumentado. | Clasificar el pico de RSS según `fuzz/README.md`, registrar el resultado, completar el smoke y 30 min por cada uno de los ocho objetivos. Guardar revisión, duración y resultado por objetivo. |
| R-03 · Tokenizador | Cerrada, 2026-12-06. o200k precompilado en `4e00db0`. | Vigilar coste de arranque y estabilidad del conteo en el banco. |
| R-04 · Descompresión PDF | Cerrada, 2026-12-06. Tope para cadenas de filtros en `5106890`. | Hueco hallado en la revisión de la PR #1 y corregido en `321b82f` (véase abajo). Mantener regresiones de límites. El seguimiento del RSS instrumentado pertenece a R-02. |
| R-05 · Memoria | Cerrada, 2026-12-07. Código 13 en vez de aborto (`00ee143`), coste medido en PDF grande: +3,1 %. | Conservar la prueba de agotamiento bajo el guard del CLI. |
| R-06 · Stdin y log | Cerrada, 2026-12-07 (`c5c3156`). Verificación y límites detallados abajo. | Deuda de cobertura cerrada el 2026-12-09: `terminal_stdin_rejected_before_read` valida con PTY Linux las rutas normal y `--schema-only`: código 2, stdout vacío y stderr `INVALID_ARGS`. Pánico del modo `log` con ESC ante un carácter multibyte, corregido en `f34a8eb`. |
| R-07 · Búsqueda BM25 | Cerrada, 2026-12-07 (`9512d64`). Diez pruebas específicas y 100 invocaciones para determinismo. | Mantener ranking y orden documental al modificar selectores. |
| R-08 · Esquema JSON | Cerrada, 2026-12-07 (`c669b09`). Caso de 50 000 objetos: 17,7 MB RSS y 389 bytes de salida. | Corregido en `ba578b0`: stdin por encima del tope daba 15 en vez de 13 y se rechazaba el BOM UTF-8. Mantener el caso en el banco. Esta medida no garantiza el mismo pico para un único objeto gigante. |
| R-09 · Correo EML | Cerrada, 2026-12-08 (`99fff29`). Siete pruebas EML, suite completa, fmt, Clippy y banco de 14 casos pasaron. | Conservar extracción sin decodificar adjuntos y evaluación de riesgo antes de colapsar las citas. |
| R-10 · Tablas PDF | Implementada y verificada el 2026-12-08 en `r-10-tablas-pdf`. `r10_pdf_geometry`: factura 5×4 con CSV exacto, tabla sin bordes alineada a la derecha y prosa en dos columnas sin falso positivo. | Compatibilidad: 18 comparaciones de stdout, stderr y código de salida idénticas en seis PDFs anteriores. Pasaron fmt, Clippy, suite completa y banco release (14 casos, 0 regresiones). Alcance: una página, 2 a 30 columnas; no une tablas entre páginas. |
| R-11 · MCP | Cerrada, 2026-12-10. Implementada en `e01faa2`, con cuatro pruebas stdio y banco de 14 casos sin regresiones. Aceptación manual en Claude Desktop Linux 18.57950.2 sobre `0a3f44e` (véase abajo). | Mantener las pruebas stdio. Repetir la aceptación manual solo si cambia el protocolo o `mcp.rs`. |
| R-12 · AST de código | Aplazada. Hay propuesta para `outline`, `--symbol` y `--skeleton`, no un compromiso de implementación. | Retomar solo con demanda demostrada y una evaluación del coste de incorporar gramáticas. |
| R-13 · OCR embebido | Implementada, 2026-12-12, rama `r-13-ocr`: `--ocr`, `--ocr-max-images`, `--ocr-threads`; PDF, DOCX y PPTX; modelo solo por configuración (rol `ocr`); filtro calibrado en 30 PDF reales. [Medidas](research/ocr.md). | Otra CPU, fotos de móvil y formatos JBIG2/CCITT/JPEG 2000. Si los pesos se pueden publicar, embeberlos. |
| R-14 · Firmas | Cerrada, 2026-12-08 (`52fcbb7`). Texto plano: 5,2 ms frente al objetivo de ≤ 8 ms. | Conservar pruebas de equivalencia de firmas y vigilar el banco de arranque. |
| R-15 · Lectura web | Cerrada, 2026-12-10. `tamiz web URL`: política, transporte y subcomando, probados con el binario real en una red aislada y en CI. [Contrato, decisiones y medidas](WEB.md). | Mantener `scripts/test_web_net.sh` en verde. Actualizar `webpki-roots` y `rustls` con `cargo update` periódico y `cargo audit`. |
| R-16 · SQLite | Cerrada, 2026-12-10. Fusionada en `master` (`1d57785`, PR #7) tras revisión independiente. `tamiz db ARCHIVO`: tablas, columnas y filas con filtros sencillos, sin SQL. [Contrato, decisiones y medidas](DB.md). | Actualizar `rusqlite` (trae SQLite) con `cargo update` y `cargo audit`. SQL, recuentos, vistas y MCP: solo con demanda e historia propia. |
| R-17 · Diff | Cerrada, 2026-12-11. Fusionada en `master` (`eb9f847`, PR #12). `tamiz diff ANTES DESPUÉS [--key]`: cambios por sección y tabla, con presupuesto y riesgo de ambos. Revisión independiente con cinco hallazgos corregidos o documentados. [Contrato, límites y medidas](DIFF.md). | Probar con parejas reales de DOCX, XLSX y PDF. MCP: solo con demanda. |
| R-18 · Detector de órdenes a una IA | Implementada, 2026-12-12, rama `r-18-detector`: escalón 1 embebido (`p6n`, notas iguales al prototipo en 700 textos) y escalón 2 opcional por configuración (`m5`, candle), aviso `MODEL_UNAVAILABLE`, `detector` en el sobre y en `probe`, `models` en `schema`. Coste del escalón 1 frente a master: nada en documentos pequeños, +57 ms en un PDF de 300 páginas y +0,34 s en un HTML de 5 MB, con +4 y +16 MB de memoria. Con el escalón 2: +0,9 s y ~1,3 GB por proceso. [Medidas](research/inyecciones.md). | Otra CPU, recortar el vocabulario del modelo 5, bajar su carga y su memoria, y cómo se entrega. |
| R-19 · OCR automático opcional | Implementado, 2026-12-13. [Resultados](research/cuarta-vuelta.md). | Escaneos reales y otra CPU. |
| R-20 · Detector por bloques | Implementado, 2026-12-13. Ventanas por unidad y límite contextual por documento. | Medir en documentos reales. |
| R-21 · Inspección local | Implementada, 2026-12-13. Informe JSON y bloqueo opcional. | Validar falsos positivos en tablas y código. |
| R-22 · Inspección profunda | Implementada. Selección opcional −5 y tope global 32. | [Medición](research/quinta-vuelta.md). |
| R-23 · OCR con lectura original | Implementada y probada con nueve imágenes reales. | [Medición](research/quinta-vuelta.md). Pendientes contratos y facturas. |
| R-24 · Memoria del análisis | Implementada. [Comparación intercalada](research/quinta-vuelta.md). | Perfilar el coste residual en PDF y HTML. |
| R-25 · Informes de inspección | Implementada. Lotes de hasta 32 entradas, tres políticas v1 y salida HTML autónoma. | [Medición](research/quinta-vuelta.md). Validar con usuarios. |
| R-26 · Orden y fotos | Implementada en `codex/r26-precision-ocr`. [Resultados](research/sexta-vuelta.md). | Validar columnas en otros impresos y verificar importes en facturas españolas. |
| R-27 · Contexto entre párrafos | Implementada en `codex/r27-precision-detector`. [Calibración](research/sexta-vuelta.md). | Validar en documentos reales de autores independientes. |
| R-28 · Orden OCR de facturas y contratos | [Implementada y medida en 32 casos sintéticos.](research/septima-vuelta.md) | Validar con originales. |
| R-29 · Localización privada de campos | [Implementada en inspect.](research/septima-vuelta.md) | Verificar valores originales. |
| R-30 · Entrenamiento contextual m9 | [Entrenado localmente con 1.400 ejemplos.](research/septima-vuelta.md) | Se conserva m5 tras la evaluación. |
| R-31 · Procedencia y contraste de señales OCR | [Implementada en inspect.](research/septima-vuelta.md) | Validar más documentos con capas divergentes. |
| R-32 · Menor pico de memoria de m5 y reutilización de inferencias idénticas | [Medida con el modelo completo.](research/septima-vuelta.md) | Investigar cuatro avisos de RSS del banco general. |

**Revisión externa desde Windows, 2026-12-11:** tandas 1, 2 y 3 corregidas. Después, aviso de texto que apenas se ve, firma de texto dirigido a una IA y sobre en toda extracción (`--bare` lo quita, para programas); queda lo propio de Windows. Detalle y límites, en [REVISION.md](REVISION.md).

**Auditoría de consumo y fugas, 2026-12-10:** resultados, fallo corregido y riesgos en [AUDITORIA.md](AUDITORIA.md).

Antes de iniciar otra rama, comprobar qué cambios están integrados: en el corte inicial `master` local estaba en `10444ca`, anterior a los commits de R-11 y R-09.

**R-11, 2026-12-09:** cuatro pruebas de integración MCP pasan. La nueva prueba
`pdf_table_selection_over_stdio_matches_expected_csv` descubre el índice de la
factura con `tamiz_outline` y comprueba el CSV de `tamiz_extract` sobre stdio.
Clippy sin avisos. Se intentó la validación con Claude Desktop Linux 18.35363.2,
perfil temporal sin credenciales y red restringida a sockets Unix. Al vencer la
ventana de 25 s no se obtuvo evidencia de `initialize`, `tools/list` ni
`tools/call` en ese perfil. El intento no acredita aceptación manual ni implica
un fallo del servidor. Pendiente: observar las tres operaciones desde Desktop;
no se usó la cuenta personal ni se solicitó inferencia de pago.

**Revisión de la PR #1, 2026-12-10** (rama `revision-pr1`, diff completo frente a
`master` salvo el vocabulario y los fixtures generados). Tres defectos, cada uno
con prueba que fallaba antes del arreglo:

- `321b82f`, R-04: el preescaneo de `/ObjStm` buscaba texto en los bytes y se esquivaba
  con nombres `#xx`, diccionarios de más de 4 KiB, `obj` o `/Filter` dentro de una
  cadena, o un `endstream` incrustado en los datos. Un PDF de 2 MB llegaba a 2 GB de
  RSS antes de que el límite de memoria devolviera 13; ahora da 13 con 9 MB. Queda a
  cargo de ese límite general lo que no se ve en los bytes crudos: `/ObjStm` de PDF
  cifrados con contraseña vacía y un xref stream sin `/Type` declarado imagen.
- `ba578b0`, R-08, y `f34a8eb`, R-06: véase la tabla.

Pruebas automáticas: fmt, Clippy (con y sin `fuzzing`), suite completa (99 unitarias,
59 de integración) y banco de 14 casos con 0 regresiones. Salida idéntica a la del
binario anterior en 112 ejecuciones sobre fixtures y 13 PDF del sistema.

Para R-02, cuando se retome: el parser EML (R-09) es posterior a los ocho objetivos
y no tiene ninguno.

**R-11, 2026-12-10:** Claude Desktop Linux 18.57950.2 incluye `2025-11-25` entre las
versiones MCP que acepta (lectura de su código, no una conexión). No se repitió el
perfil sin credenciales: `tools/call` necesita una conversación autenticada, así que
no podía cerrar la historia.

**Aceptación manual de R-11, 2026-12-10:** Claude Desktop Linux 18.57950.2, con la
cuenta y el permiso del usuario; binario release de `0a3f44e`; raíz dedicada con una
copia de `r10_invoice.pdf`.

- `initialize` y `tools/list`: constan en el registro de la aplicación, con protocolo
  `2025-11-25` y tres herramientas.
- `tools/call`: el usuario pidió `tamiz_extract` (tabla 0, CSV) en un chat y entregó el
  CSV de 5×4 exacto. La aplicación no registró esa llamada por su nombre. La acreditan
  los contadores de uno de los dos servidores que lanzó: creó un proceso hijo y escribió
  2131 bytes, lo mismo que un control con esa única llamada (1898 sin ella).

No se probaron en Desktop `tamiz_probe`, `tamiz_outline` ni los casos de error; los
cubren las pruebas stdio.

**Para la siguiente revisión:** actualizar la fila afectada con fecha, commit o artefacto, comprobación efectivamente realizada y punto exacto que falta. Distinguir siempre prueba automatizada, validación manual, integración y publicación.

**Registro de campañas R-02 (2026-12-08, rama `r-02-registro-campanas`):** `scripts/fuzz.sh` conserva el estado por objetivo en TSV. Comprobados `bash -n`, dos éxitos simulados consecutivos y un fallo simulado que conserva la salida 23 y no inicia el siguiente objetivo. Esta comprobación solo valida el registro. No se ejecutó el parser ni se reclasificó el incidente de memoria. Para pdf, docx, pptx, sheet, epub, html, data y text sigue pendiente acreditar individualmente la campaña de 30 minutos.

**Avance R-02 (2026-12-08):** infraestructura nocturna aislada, ocho objetivos
y corpus determinista preparados. El primer smoke detectó una expansión de PDF
que elevaba memoria antes del presupuesto de operadores; ahora los flujos de
contenido de página tienen un tope de 8 MiB y la regresión devuelve código 13.
Otro caso reveló un `/Encoding` desconocido que hacía abortar `pdf-extract`; se
normaliza antes de extraer y su fixture pasa. Un segundo panic por fuente Type0
sin `/DescendantFonts` se evita sustituyendo solo la fuente malformada por una
fuente estándar; su replay y regresión pasan. El benchmark de 14 casos informa
cero regresiones. En el siguiente smoke, otro PDF de 121 KiB llevó el harness
directo por encima de 2 GiB; el CLI real lo rechazó con código 13 usando su
guard de memoria. El rechazo del CLI y el fallo de RSS instrumentado son
resultados independientes. El fallo de RSS sigue abierto, igual que el smoke
completo y las campañas de 30 minutos por objetivo. El criterio de
clasificación está en [fuzz/README.md](../fuzz/README.md).

**Campañas R-02, corte 2026-12-08 18:51 UTC** (tarea local `4884335n9y`,
base `f1f6ad9`, 1.800 s por objetivo, sin red). `text` empezó a las
18:44:48 UTC y terminó tras 52 s con salida 1: libFuzzer notificó que una
entrada superó los 10 s. No es una campaña aprobada y no se ha atribuido aún
la causa. `data` empezó a las 18:45:40 UTC y seguía en ejecución en este corte.
`html`, `epub`, `sheet`, `pptx`, `docx` y `pdf` estaban en cola, no aprobados.
El registro `target/fuzz/runs/run.jCGRkiRI/results.tsv` corresponde a `text`.
Inspección estática a las 18:53 UTC: el artefacto de timeout de `text` tiene
153.703 bytes, firma PDF y SHA-256 `dd287b0f13fbde7e208ae9bc005204b05b314a0a8472cc6c0b53a7495a20ebdc`.
El objetivo pasa los bytes al despachador común con extensiones `txt` y `md`;
la firma PDF prevalece sobre ambas. Por tanto no hay evidencia de un fallo
de Markdown. No se ejecutó el artefacto ni se estableció la causa del timeout.
Durante el arranque Cargo sincronizó el lockfile aislado de fuzz con la
dependencia MIME ya presente en el proyecto principal.

**Resultado final de la tarea `4884335n9y` (2026-12-08 19:16 UTC): 0/8 campañas aprobadas.**
Duración de pared según los TSV (incluye preparación); todos recibieron presupuesto de 1.800 s:

| Objetivo | Revisión | Segundos | Resultado observado |
|---|---|---:|---|
| text | `f1f6ad9` | 52 | Timeout de una entrada; firma PDF (véase arriba). |
| data | `f1f6ad9` | 824 | Señal fatal, causa no determinada. |
| html | `a410161` | 190 | Señal fatal, causa no determinada. |
| epub | `a410161` | 158 | Señal fatal, causa no determinada. |
| sheet | `a410161` | 78 | Señal fatal, causa no determinada. |
| pptx | `a410161` | 11 | Señal fatal, causa no determinada. |
| docx | `a410161` | 463 | Señal fatal, causa no determinada. |
| pdf | `a410161` | 97 | Señal fatal, causa no determinada. |

El supervisor conservó el resumen pero filtró la salida detallada; siete señales
iguales no demuestran siete defectos distintos ni una causa común. R-02 sigue
abierta. Se añade registro completo por objetivo para no perder diagnóstico en
futuras ejecuciones. No se modificaron límites ni se contabilizó una campaña parcial.

**Control de RSS R-02 (2026-12-08, base `510ce0f`):** se midió el PDF válido
`tests/fixtures/pdf_multipage.pdf` (5.003 bytes) con `/usr/bin/time -f %M`.
En tres procesos nuevos, `tamiz extract` release dio 15.372, 15.268 y 14.984 KiB
de RSS máximo. En tres procesos instrumentados independientes, el mismo archivo
fijo repetido 1, 5 y 20 veces dio 88.476, 94.516 y 118.452 KiB respectivamente
(`-runs=N`, `ASAN_OPTIONS=detect_leaks=0`, sin mutación). Prefijos SHA-256:
fixture `4a1888a25c3e`, CLI `58615c4b9db2`, harness `40fe1369b5d7`.
La prueba CLI `memory_limit_is_reported_as_resource_limit` también pasó offline:
salida 13, stdout vacío y diagnóstico JSON. Estas medidas son controles:
el RSS máximo no mide memoria viva, y no separa el coste de ASan del parser.
No explican el incidente de 2 GiB ni cuentan como smoke o campaña.

**Compatibilidad PDF en R-02:** la validación de fuentes Type0 resuelve
referencias indirectas y conserva las codificaciones Identity y los CMap en
flujo. La prueba `pdf_type0_preserves_unicode_mapping` comprueba el texto
Unicode extraído de un PDF válido con codificación y descendientes indirectos.

**Memoria PDF en R-02:** se libera el flujo temporal tras extraer cada página.
En cinco pasadas del PDF sintético de 300 páginas, el pico de RSS de
`extract` pasó de 25.792 a 22.652 KiB (−12,2 %). Los cuatro comandos de ese
PDF mantuvieron la misma huella de salida. El benchmark completo registró
cero regresiones en 14 casos. La prueba del código 13 usa 32 MiB para seguir
alcanzando el límite de memoria antes del límite de tiempo. El resultado
mide un PDF válido y deja pendiente el fallo de RSS observado con
instrumentación.

**R-02, contenido PDF dañado (2026-12-08):** el medidor distingue un error
del decodificador de respaldo *raw deflate* de un fin normal. Si afecta al
contenido de una página o formulario, se comprueban primero los límites y
se rechaza el flujo dañado con código 15 antes de interpretar operadores.
Una prueba del parser cubre este rechazo con un flujo de tres bytes. La
comprobación de compatibilidad mantiene la recuperación de flujos válidos.
Sigue pendiente verificar el RSS instrumentado y completar las ocho campañas.

**Resultado R-06 (2026-12-07):** `-` acepta una única entrada stdin bajo el
tope de bytes, el guard de memoria y el watchdog existentes; se detectan PDF y
otros formatos por contenido. Vacío → 10, TTY → 2, exceso → 13 y productor que
no cierra → 14. `--input-format log` limpia CSI/OSC ANSI y agrupa duplicados
consecutivos en una pasada sin asignar por línea. stdin siempre usa el sobre
`source="stdin"`; el id pasó a hash del contenido renderizado, así el mismo
contenido mantiene el id entre archivo y tubería. Verificados fmt, clippy,
89 unitarios, 20 integración y banco (13 casos, 0 regresiones; cambio de schema
esperado). En ese corte faltaba prueba directa de TTY; se añadió el 2026-12-09 (véase tabla de estado).

**Resultado R-07 (2026-12-07):** `search.rs` implementa BM25 sin red ni mapas
de iteración no ordenada: NFKD, minúsculas, retirada de diacríticos, stopwords
estáticas ES/EN, k1=1,2 y b=0,75. Indexa párrafos, elementos de lista, bloques
de código y filas de tabla con cabecera; incorpora los títulos de sección al
ranking y devuelve los fragmentos en orden documental. `--section`/`--pages`
filtran antes de indexar y conservan títulos como contexto; el análisis de
inyección sigue cubriendo todo el documento. Sin coincidencias → stdout vacío,
aviso `NO_MATCH`, código 0; el presupuesto es 2000 por defecto. 10 pruebas
específicas pasan, incluida determinación byte a byte en 100 invocaciones y
texto oculto. En el PDF sintético de 300 páginas (5 ejecuciones), la búsqueda
añade 6,6 ms medianos sobre `extract` (~382 ms total), bajo el objetivo de
50 ms. fmt, clippy, 90 unitarios, 30 integración y banco (13 casos, 0 regresiones)
en verde; el cambio de `schema` es esperado.

**Resultado R-08 (2026-12-07):** `--schema-only` recorre JSON con
`serde::de::Visitor` y `BufReader`; conserva los primeros N ejemplos, hasta 32
formas adicionales por array, cuenta omitidos y recorta ejemplos de texto a
16 KiB. Un escáner de riesgo con memoria acotada revisa también los valores
omitidos, con solape entre ventanas; sus firmas se contrastan con el análisis
completo para varias clases de ataques. JSON de 50 k objetos (8,0 MB): `extract`
normal tarda 1,42 s mínimo, usa 185,0 MB RSS y emite 8,0 MB; `--schema-only`
tarda 0,77 s, usa 17,7 MB RSS (igual al suelo del banco) y emite 389 bytes
(99,995 % menos). El objetivo de <100 MB se cumple en este corpus, no es garantía
para un único objeto/string gigante; el elemento actual y el lector de string
quedan limitados por `--max-file-mb` y `--max-mem-mb`. fmt y clippy pasan; 93
unitarias, 40 de integración y el banco de 14 casos pasan con 0 regresiones;
la línea base ya incluye el nuevo caso y el cambio esperado de `schema.json`.
`tamiz-adversario` preparó los fixtures y pruebas hostiles; la sesión principal
ejecutó la verificación porque esta sesión no expuso el rol `tamiz-verificador`.
