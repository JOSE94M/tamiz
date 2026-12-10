# Dirección de evolución de Tamiz

Esta guía recoge el rumbo propuesto en `TAMIZ CAMBIOS`, contrastado con el
código y el roadmap vigentes a 2026-12-07. Define prioridades y límites; no
autoriza por sí sola a implementar todos los elementos del documento fuente.
El contrato público sigue siendo `README.md`, `schema.json` y `tamiz schema`.

## Rumbo

Tamiz evoluciona desde extractor documental hacia una puerta controlada de
entrada de contexto para agentes, manteniendo Rust y un binario principal. Los
subcomandos `doc`, `web` y `db` descritos aquí son dirección futura: solo están
disponibles cuando su historia correspondiente figure implementada en el
contrato y el código.

1. **`tamiz doc` (primero):** terminar stdin, búsqueda BM25 y compactación de
   esquemas; después valorar filtros tabulares y comparación de documentos.
   Mantener `tamiz archivo.pdf ...` como atajo compatible.
2. **`tamiz web` (siguiente dominio):** lectura HTTP explícita de una URL y
   extracción de HTML/JSON mediante los parsers existentes. Por defecto no
   sigue enlaces ni ejecuta contenido.
3. **`tamiz db` (después):** inspección y consultas SQLite estrictamente de solo
   lectura, con resultados acotados. Implementado en R-16.
4. **`tamiz repo` (opcional y tardío):** reevaluar cuando haya demanda concreta.
   No iniciar ahora tree-sitter ni integrar comandos externos de git.

MCP puede ofrecer las capacidades ya existentes una vez que su aislamiento,
watchdog y límites por llamada estén resueltos. No debe preceder a una interfaz
estable ni permitir que una llamada evada `--root-dir` o los límites.

## Qué se adopta, ajusta y aplaza

| Propuesta | Decisión | Motivo / condición |
|---|---|---|
| `doc`, BM25, stdin y esquemas | Adoptar en el orden de R-06 a R-08 | Ya están previstos; cerrar historias existentes antes de ampliar combinaciones. |
| `--columns`, `--where` | Valorar después de R-08 | Gramática pequeña y determinista, tipos/errores definidos; sin expresiones ejecutables. Analizar riesgo sobre toda la fuente antes de filtrar. |
| `tamiz diff` | Aplazar | Definir normalización, orden, procedencia, riesgo de ambas entradas y presupuesto antes de programar. Historias en [DIFF.md](DIFF.md) (R-17). |
| `tamiz web` | Adoptar como nuevo dominio explícito | Es la excepción deliberada al modo local; amenaza SSRF y disponibilidad exige diseño propio abajo. |
| `tamiz db` | Adoptar después de web y de una historia de seguridad | SQLite local read-only; jamás exponer SQL irrestricto. |
| `ResourceGovernor` adaptativo, 25% de RAM libre | No adoptar como política de salida | El presupuesto cambia según host y momento. Mantener topes explícitos y reproducibles; cgroups pueden servir como límite superior defensivo si se demuestra y prueba. |
| `--max-memory`, `--timeout` | No duplicar flags actuales | Preservar `--max-mem-mb` y `--timeout-ms`; cambios de nombre requieren migración deliberada del contrato. |
| `--jobs` y pool de workers | Aplazar | Primero definir RSS agregado, orden estable de resultados/avisos, cancelación y fallos parciales. Concurrencia inicial: 1. |
| `BudgetedReader`, Strategy, Decorator | Usar solo si una frontera concreta lo necesita | Son posibles diseños, no requisitos. Reutilizar `Doc`, parsers, `risk`, `select`, `render` y `safety`; evitar capas sin más de un consumidor real. |
| Stop temprano al llenar el presupuesto | No si omite análisis de seguridad | Se puede dejar de renderizar/seleccionar, pero el riesgo debe evaluarse sobre todo el contenido limpio. Un pipeline streaming requiere demostrar semántica equivalente. |
| Tree-sitter / `tamiz repo` | Aplazar | No es requisito para doc/web/db; el agente ya puede leer código. Reevaluar demanda antes de ampliar binario y superficie. |
| OCR externo, inferencia de rangos, poda de stack traces y deduplicación mbox | Mantener aplazados según ROADMAP | Procesos externos rompen aislamiento; rangos y heurísticas requieren valor medido. No reabrir sin evidencia. |

R-04 ya limita la descompresión PDF y R-05 ya convierte falta de memoria en
error 13. No repetir esas tareas salvo que aparezca una vulnerabilidad o hueco
reproducible nuevo. R-06, R-07 y R-08 ya están implementadas; las capacidades
futuras de esta guía requieren historias propias antes de entrar al contrato.

## Invariantes y presupuesto de recursos

- stdout solo contiene el resultado; errores y avisos son JSON en stderr, con
  códigos del contrato. Misma entrada y flags producen los mismos bytes.
- Toda entrada no confiable respeta límites de tamaño, tiempo, memoria,
  profundidad y expansión. Agotar un límite definido produce error 13; expirar
  el plazo produce 14. Los límites deben cubrir también estructuras intermedias,
  no solo bytes leídos.
- El flujo de extracción conserva el orden: límites → eliminación de contenido
  oculto → análisis de riesgo → selección/filtros y presupuesto → sobre cuando
  corresponda. No se rebaja el análisis de riesgo a las filas, fragmentos o
  páginas que sobreviven al filtro.
- No depender de memoria libre del host para variar el resultado. Los límites
  automáticos del entorno solo pueden reducir el techo efectivo, nunca elevar
  el límite explícito ni alterar orden, selección o formato.
- Mantener procesamiento secuencial hasta definir y medir presupuesto agregado
  y salida determinista para lotes concurrentes. Cancelación cooperativa se
  acepta solo cuando los bucles y operaciones bloqueantes relevantes la
  comprueban realmente.
- Para cada capacidad nueva medir CPU y RSS con el corpus existente y añadir
  adversarios de tamaño, profundidad, expansión y espera. El peso del binario y
  tiempo de compilación no son criterios de rechazo; CPU/RSS en ejecución sí.

## Política para `tamiz web`

La red se usa solo al invocar explícitamente este subcomando. No hay telemetría,
cookies persistentes, credenciales implícitas, ejecución de JavaScript ni
rastreo recursivo. Antes de implementar, una historia debe cerrar al menos:

- Solo HTTP/S; resolver y validar todas las IP antes de conectar, bloquear
  loopback, privadas, link-local, multicast, reservadas y metadatos de nube.
- Validar de nuevo cada redirect y el destino efectivo de la conexión para
  reducir DNS rebinding; límite fijo de redirects y rechazar protocolos no web.
- TLS verificado; sin cookies ni cabeceras de autenticación heredadas. No
  reenviar secretos entre orígenes.
- Topes separados de tiempo total, bytes recibidos y bytes tras descompresión;
  cancelar la lectura al alcanzar cualquier límite. Limitar tamaño de cabeceras
  y número de redirects.
- Enlaces no se visitan por defecto. Si se añade `--links`, definir máximo,
  mismo origen por defecto, deduplicación y orden estable; cada URL pasa por
  todas las validaciones SSRF de nuevo.
- El contenido remoto se considera hostil y pasa por saneado, análisis de
  inyección y sobre. Ningún mensaje de la página se interpreta como instrucción.
- Diagnósticos estables para DNS, TLS, timeout, límite, HTTP y formato; jamás
  volcar cuerpos sensibles o datos remotos en stderr.

La latencia depende de DNS, servidor y red; no prometer milisegundos sin medir.
La reproducibilidad exigible es para los mismos bytes recibidos y opciones; una
respuesta HTTP puede cambiar entre solicitudes.

## Política para `tamiz db` (SQLite)

- Abrir explícitamente en modo read-only e impedir creación y escritura.
- Si se ofrece SQL, instalar authorizer que deniegue escritura, `ATTACH`,
  `DETACH`, `PRAGMA`, carga de extensiones y funciones no autorizadas. No activar
  extensiones ni funciones definidas por el usuario.
- Limitar longitud de consulta, tiempo con progress handler, filas, bytes,
  profundidad/columnas y tokens. Error estructurado al límite; no materializar
  resultados ilimitados en memoria.
- Orden de filas solo garantizado cuando la consulta lo especifica. Distinguir
  límites y muestras de totales exactos; contar todas las filas puede ser un
  escaneo costoso.
- Analizar y envolver resultados como datos no confiables. No interpretar texto
  de celdas como instrucciones ni omitir la evaluación de riesgo por filtrar
  filas.

Decidido con Chema el 2026-12-10 (R-16): filtros sencillos, sin SQL. El contrato y las
excepciones a esta política (riesgo sobre lo leído y no sobre la base entera, plazo con el
vigilante en vez de progress handler) están en [DB.md](DB.md).

## Delegación de tareas, modelos y chats

El agente principal conserva contexto del objetivo, decide interfaces, integra
cambios y responde por el resultado. Delegar investigación y validación con
entregables acotados, no la decisión final.

| Trabajo | Quién | Criterio de modelo |
|---|---|---|
| Exploración del repo / localizar puntos de extensión | Subagente read-only `explorer` | Modelo rápido/económico; pedir rutas, hechos y dudas, sin cambios. |
| Fixtures hostiles y tests adversarios | `tamiz-adversario` configurado | Modelo económico para casos acotados; solo escribe dentro de `tests/`. |
| Revisión de SSRF, SQL authorizer, límites o aislamiento | Agente independiente read-only y agente adversario para pruebas | Modelo de mayor capacidad disponible; seguridad no se delega solo a una revisión barata. |
| Implementación | Agente principal; delegar solo archivos/disciplina independientes | Modelo capaz según riesgo; interfaces y propiedad de archivos explícitas. |
| fmt, clippy, tests y benchmarks | `tamiz-verificador` si está realmente configurado en el entorno; si no, principal ejecuta las comprobaciones | Modelo rápido puede leer resultados; no afirmar que el agente está instalado si no se comprobó. |

Los nombres de modelos cambian. Elegir entre los modelos realmente disponibles en
cada sesión: económico para búsqueda mecánica y comprobaciones; capaz para diseño,
seguridad e integración. No fijar en documentación un id de modelo que pueda
quedar obsoleto. Cada delegación recibe objetivo, rutas permitidas, restricciones,
comando de verificación y formato de entrega; el principal inspecciona el diff.

Abrir un chat/subchat solo cuando el trabajo sea independiente y pueda crecer
mucho en contexto (por ejemplo, análisis de SSRF o evaluación comparativa de
SQLite). El mensaje de relevo debe incluir objetivo y no-objetivos, commit/base,
rutas, invariantes, hallazgos previos y entregable esperado. Para historias
pequeñas o cambios estrechamente acoplados, subagentes dentro del chat bastan y
evitan perder coordinación. No crear chats por rutina.

## Cómo actualizar rumbo e historias

1. Registrar aquí decisiones de alcance y riesgos transversales.
2. Convertir una capacidad elegida en una historia R-NN separada, con contrato,
   errores, memoria, CPU, criterios de aceptación y zonas del código.
3. Revisar `ARQUITECTURA.md` para reflejar los puntos de extensión reales.
4. Implementar una historia por rama/commit siguiendo el protocolo de
   `ROADMAP.md`; actualizar README, `schema.json` y `skill/SKILL.md` solo cuando
   cambie el contrato o una capacidad ya exista.
5. Medir mejora frente a la línea base; no presentar como rendimiento real una
   estimación sin benchmark.
