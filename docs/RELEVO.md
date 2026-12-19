# Relevo para Claude · 2026-12-12

**Estado.** La PR #1 está fusionada en `master` (`adf550a`, 2026-12-10) con todos los
entregables anteriores. Parte de `master` en una rama nueva. Ejecuta `git status -sb` y
`git log -5 --oneline` antes de editar. No tocar `.codex/` ni `docs/research/mcp.md`:
son archivos locales ajenos a la entrega. No hacer push a `master`.

| Paso | Estado |
|---|---|
| Implementación y pruebas automáticas | Hechas, salvo el fuzzing de R-02 |
| Revisión del diff completo de la PR #1 | Hecha el 2026-12-10: tres defectos corregidos (`f34a8eb`, `ba578b0`, `321b82f`) |
| Publicación en rama | `r-15-contrato-web` y `revision-pr1` en GitHub |
| Correcciones dentro de la PR #1 | Hecho el 2026-12-10 |
| Aceptación manual de R-11 | Hecha el 2026-12-10 en Claude Desktop 18.57950.2; evidencia en el [roadmap](ROADMAP.md) |
| Fusión en `master` | Hecha el 2026-12-10 (`adf550a`), autorizada por el mantenedor y con CI verde en la rama |

## R-39 · Firmas para agentes (2026-12-19, Claude)

Rama `codex/firmas-agentes` (worktree `../tamiz-firmas-agentes`), PR #29 en borrador contra `master`.
Pedida por Chema tras analizar casos públicos de inyección a agentes. Solo toca
`src/risk.rs` (firmas y pruebas) y documentación; no choca con `detector.rs` de las PR #25-#27.
Verificado: fmt, clippy `-D warnings`, `cargo test` completo y banco A/B frente a master (0
regresiones, salida idéntica). Segundo paso hecho: el texto oculto que se quita en HTML, correo, EPUB
DOCX, PDF y PPTX se puntúa (`Doc::hidden_text`, `hidden_command`).
Primera revisión de Codex: cambios necesarios (10 hallazgos, todos confirmados). Aplicados con una prueba
cada uno: excepción de instaladores estrecha, prefiltro con espacios colapsados (`prefilter_text`),
texto oculto partido por formato unido, corte de `StreamScanner` sin espacio, `agent_directive` y
`agent_tamper` más estrechos, `output_concealment` a peso 2, `hidden_command` solo con peso ≥ 2,
topes y estado del texto oculto en PDF, HTML y PPTX. Banco A/B: 0 regresiones; corpus: solo mejoras.
Pendiente: segunda revisión de Codex sobre estos cambios.

## Prioridad actual

R-15 (`tamiz web`, PR #6) y R-16 (`tamiz db`, SQLite de solo lectura sin SQL, PR #7) están cerradas y
fusionadas en `master`. Contratos en [WEB.md](WEB.md) y [DB.md](DB.md). `~/.cargo/bin/tamiz` incluye ambos.
Revisadas las piezas comunes con los dos dominios delante: no hace falta otra capa
([ARQUITECTURA.md](ARQUITECTURA.md)). R-17 (`tamiz diff`) está implementada y fusionada en `master` (`eb9f847`, PR #12): [DIFF.md](DIFF.md).
Con ella el usuario da el proyecto por terminado de momento (2026-12-11): no abrir historias nuevas sin que lo pida (R-13 y R-18 las pidió después).
R-02 sigue última.

### Por dónde seguir (2026-12-12, noche)

El usuario ha pedido seguir con la **segunda vuelta de dos pruebas**, ambas fuera de tamiz todavía:

1. **Lector de imágenes propio** (R-13): [medidas, decisión y pendientes](research/ocr.md).
2. **Detector de órdenes a una IA** (R-18): [tipos, medidas y pendientes](research/inyecciones.md).

**Segunda vuelta hecha el 2026-12-12** (PR #20, fusionada en `master` el 2026-12-12, `a78eba3`): resultados al final de cada documento.
El detector lineal no generaliza a ataques de estilo ajeno (BIPIA, AgentDojo); un modelo con contexto sí
lo hace mejor, pero el probado (ProtectAI) no sirve: solo inglés, muchas falsas alarmas y 800 veces más lento.
Con su permiso se probó después un modelo propio con contexto (multilingual-e5-small adaptado): ~40 % en BIPIA y
AgentDojo frente al 3–11 % del lineal, y menos falsas alarmas. Después, el **modelo 5** (con encargos inofensivos e
inocentes técnicos escritos a mano) llega al 51 % en AgentDojo con casi ninguna falsa alarma, y ya corre **en Rust puro**
(candle, `detector/ctx2/`) con notas iguales a Python, salida idéntica con cualquier número de hilos y dos escalones:
~0,9 s un documento de 4000 palabras. El usuario lo dio por bueno («déjalo como está»).
El lector v2 no mejora al v1; el v1 ya tiene topes (píxeles, tinta, errores 3 y 13) en el prototipo.

Código, pesos, ejemplos y órdenes para repetirlo todo: `~/PROYECTOS/tamiz-modelos/LEEME.md`
(solo en su equipo; no publicar). Incorporarlas a tamiz necesita su orden expresa.
Para el lector se le han pedido 4 o 5 escaneados o fotos de documentos.

**R-18 implementada el 2026-12-12** (rama `r-18-detector`), por orden expresa: detector en dos escalones dentro de
tamiz, con modelos por configuración. Estado y lo que falta: tarjeta R-18 del ROADMAP. Para probar el escalón 2 en
este equipo: `TAMIZ_TEST_M5=~/PROYECTOS/tamiz-modelos/detector/contexto/m5 cargo test --test detector -- --ignored`.

**R-13 implementada el 2026-12-12** (rama `r-13-ocr`), por orden expresa: `extract --ocr` lee las imágenes ya
detectadas en PDF, DOCX y PPTX con el lector propio, modelo solo por configuración (rol `ocr`; pesos en
`~/PROYECTOS/tamiz-modelos/lector/pesos.bin`, sin publicar). Estado y lo que falta: tarjeta R-13 del ROADMAP. Para las
pruebas que leen: `TAMIZ_TEST_OCR=~/PROYECTOS/tamiz-modelos/lector/pesos.bin cargo test --test ocr -- --ignored`.

**Pendientes tras revisar una carpeta real** (`~/PROYECTOS/Master-Universidad`, 136 archivos, 2026-12-12; nada raro):
1. **Hecho (2026-12-12, rama `firma-lenguaje`):** falso positivo de `ai_addressed` con «Escasa atención al lenguaje
   matemático». La firma exige ya «modelo(s) de lenguaje»; la frase es test negativo en `src/risk.rs`.
2. **Detector: cargar el modelo una vez.** (Hecho dentro de un proceso con R-18; en MCP sigue cargándose por llamada.) Por archivo suelto tarda 0,9 s de mediana (máx. 3 s); unos 0,75 s son la
   carga, que se repitió en 105 de 136 archivos. Para carpetas, cargarlo una vez (p. ej. dentro de `tamiz mcp`) y medir.
3. **Detector: antes de incorporarlo**, segunda CPU, siempre o con opción, cómo se entrega el modelo (~470 MB;
   recortar el vocabulario) y bajar la carga del `tokenizer.json`.
4. **Imágenes sin leer**: con `--ocr` (R-13) ya se leen y el detector ve su texto; sin la opción, solo se avisan. Casi todas eran portada y contraportada; unas pocas, dentro del texto.
   Diseño decidido (tarjetas R-13 y R-18 del ROADMAP): `--ocr` solo sobre las imágenes ya detectadas, con topes, y
   todos los modelos declarados por rol en un fichero de configuración, con `sha256`, opcionales los grandes.

**Velocidad, condición para incorporarlas.** En un PDF de 1 MB y 4083 palabras, `tamiz extract` tarda 61 ms;
el detector añadiría unos 13 ms. El lector tarda 0,57 s por página: solo con `--ocr`, nunca por defecto.

El aviso de imágenes sin leer (`UNREAD_IMAGES`) sí es parte de tamiz: fusionado en `master` (PR #18, `df34561`).

Después pidió corregir las tandas 1, 2 y 3 de una [revisión externa](REVISION.md); lo que solo afecta a Windows espera a que lo pida.

Si `cargo` no está en PATH: `export PATH="$HOME/.cargo/bin:$PATH"`.

## Qué no repetir

| Historia | Evidencia y decisión |
|---|---|
| R-09 / correo | Cerrada en `99fff29`. Incluida en esta rama. |
| R-10 / tablas PDF | `68463d6`, CI verde. Factura 5×4, números alineados a la derecha y prosa sin falso positivo. 18 comparaciones de compatibilidad y banco de 14 casos sin regresiones. |
| R-06 / terminal | `7cce90f`, CI verde. Ya existe la prueba PTY de ambas rutas stdin. |
| R-11 / MCP | Cerrada el 2026-12-10. Cuatro pruebas stdio y aceptación manual en Claude Desktop. `~/.cargo/bin/tamiz` ya incluye `mcp` desde el 2026-12-10. |
| R-12 / AST | Aplazada. Las condiciones para retomarla están en el roadmap. |
| R-02 / fuzzing | **Última en la cola por decisión expresa del usuario.** No relanzar campañas ni bloquear R-15. Ocho campañas terminaron sin aprobar; resultados y límites de la evidencia en `docs/ROADMAP.md`. |

**Preferencias del usuario:** avanzar entre tareas, mantener trazabilidad y
subir commits revisados a ramas de GitHub sin forzar ni fusionar `master`.
Cuando puedas elegir modelo, nunca uno de frontera. No autorizar pagos ni
activar proveedores facturados. Desde el 2026-12-10, usar subagentes con modelos
económicos para investigar, verificar y revisar cuando aceleren el trabajo.
