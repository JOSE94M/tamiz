# Relevo para Claude · 2026-12-13

[Lista consolidada de pendientes y propuestas](TODO.md) · Revisada el 13 de diciembre de 2026.

[Séptima vuelta](research/septima-vuelta.md) local en `codex/r32-inferencia`, sobre la [PR #26](https://github.com/JOSE94M/tamiz/pull/26) de la sexta fase. R-28 y R-29 añaden perfiles documentales y ubicaciones privadas. R-30 deja m9 en el laboratorio y conserva m5. R-31 contrasta señales en imágenes y texto. R-32 reduce memoria al cargar m5 y evita repetir inferencias idénticas. Consultar [TODO](TODO.md) y [reparto por modelo](EJECUCION.md). Ningún peso nuevo activado.

[Sexta vuelta](research/sexta-vuelta.md) en `codex/r27-precision-detector`, sobre la PR #25 (`1e13409`). R-26 mejora el orden de columnas y ofrece `--ocr-photo`. R-27 mantiene m5 a 0,98 y usa el presupuesto sobrante en `inspect --deep`. Consultar [TODO](TODO.md) antes de abrir otra rama. Mantener las descargas y la preparación de datos en Sol ligero.

[Quinta vuelta](research/quinta-vuelta.md) en `codex/r25-informes`. Consultar [reparto por modelo y próximos encargos](EJECUCION.md). R-22 a R-25 disponibles en esta rama. Se conserva m5, el modo profundo es opcional y la segunda CPU queda aplazada.

[Cuarta vuelta](research/cuarta-vuelta.md). R-19 a R-21 en `codex/r21-inspect`. OCR automático opcional e inspección por bloques. Se conserva m5. Pendientes otra CPU física y escaneos auténticos.

[Tercera vuelta de OCR y detector](research/tercera-vuelta.md). Prototipos en `~/PROYECTOS/tamiz-modelos/tercera-vuelta/`. Perfil experimental m5-frec verificado, sin activar en la instalación. Validar en otra CPU y con documentos independientes antes de cambiar los valores predeterminados.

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

## Prioridad actual

R-15 (`tamiz web`, PR #6) y R-16 (`tamiz db`, SQLite de solo lectura sin SQL, PR #7) están cerradas y
fusionadas en `master`. Contratos en [WEB.md](WEB.md) y [DB.md](DB.md). `~/.cargo/bin/tamiz` incluye ambos.
Revisadas las piezas comunes con los dos dominios delante: no hace falta otra capa
([ARQUITECTURA.md](ARQUITECTURA.md)). R-17 (`tamiz diff`) está implementada y fusionada en `master` (`eb9f847`, PR #12): [DIFF.md](DIFF.md).
Con ella el usuario da el proyecto por terminado de momento (2026-12-11): no abrir historias nuevas sin que lo pida (R-13 y R-18 las pidió después).
R-02 sigue última.

### Por dónde seguir (2026-12-12, noche)

R-18 y R-13 están fusionadas en master (PR #22 y #23). La [revisión de privacidad y producto](research/revision-tamiz.md)
distingue el diagnóstico en `4499883` de las correcciones posteriores. Consultar el [registro](research/coverage-ledger.json)
antes de repetir comprobaciones. La [investigación de mercado](research/mercado-tamiz.md) recoge la alternativa de despachos.
Las propuestas comerciales siguen pendientes de validación. No se ha iniciado el desarrollo de una aplicación de pago.

Antecedentes de la segunda vuelta de investigación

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
(solo en su equipo; no publicar). Los pesos externos siguen fuera del repositorio.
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
