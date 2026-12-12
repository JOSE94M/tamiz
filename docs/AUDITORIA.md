> Seguimiento del 12 de diciembre de 2026 en [revisión de privacidad](research/revision-tamiz.md) y [registro de cobertura](research/coverage-ledger.json). Las mediciones de abajo corresponden a su revisión original.

# Auditoría puntual de consumo y fugas · 2026-12-10

Código revisado: `f78944e`. Revisión acotada a CPU, memoria, procesos, descriptores y datos; **no es una
auditoría de seguridad completa**. Antes de repetirla, comprobar con `git diff f78944e` qué cambió.

| Comprobación | Resultado |
|---|---|
| 25 entradas hostiles (JSON, HTML, CSV, texto, Markdown, EML, DOCX, PDF) con cuatro modos cada una, sin red | 99 de 100 ejecutadas (faltó `zalgo.txt --query`). Sin cierres por señal ni pánicos; un solo error JSON. Máximo 30,2 s y 3,8 GB. |
| Tiempo en la búsqueda de archivos por patrón | **Fallo corregido:** iba antes del plazo y de los límites de memoria. `tamiz probe --timeout-ms 500 '/usr/**/*.nada'` seguía al minuto; ahora da 14 a los 0,5 s. Prueba `glob_expansion_obeys_the_timeout`. |
| Servidor MCP, 3001 llamadas (válidas, bomba PDF, ausentes y fuera de la carpeta) | 3 descriptores y 1 hilo constantes, 7,9 → 8,0 MB, ningún proceso hijo sobrante. |
| `strace` de `extract`, `probe` y `db` (cuatro casos) | Ninguna llamada de red, ninguna escritura en disco, ningún proceso lanzado. |
| `cargo audit` | 0 vulnerabilidades; `ttf-parser` sin mantenimiento (RUSTSEC-2026-0192). |

`tamiz db` y `tamiz web` tuvieron su propia revisión hostil ([DB.md](DB.md), [WEB.md](WEB.md)).

## Riesgos que quedan

- **Por proceso, no en total.** Cada ejecución puede usar hasta 2 GB (`--max-mem-mb`; eran 4 GB al auditar) y un núcleo. Varias
  simultáneas con archivos hostiles suman; nada coordina procesos distintos.
- **Lotes, resuelto el mismo día.** No había tope total: 1000 archivos hostiles eran hasta 8 horas de un núcleo.
  Ahora son 5 minutos (`--batch-timeout-ms`). Un solo archivo lento puede gastar el plazo de los demás.
- **CPU cuadrática** en una etiqueta HTML con millones de atributos y en un CSV con una cabecera de
  100000 columnas y millones de filas cortas. El plazo las corta.
- El tope de memoria usa `RLIMIT_AS`: efectivo en Linux; no se ha probado en otros sistemas.

## Ahorro medido

Tokens o200k. «Bruto» es el contenido sin procesar; en PDF, la salida de `pdftotext -layout`.

| Documento | Bruto | tamiz |
|---|---|---|
| Wikipedia «SQLite» (web) | 39627 | 2682 |
| `struct.Vec` de Rust (web) | 307930 | 66558 |
| sqlite.org `lang_select` (web) | 957676 | 7513 |
| Tres manuales HTML locales | 301024 | 130350 |
| JSON de 50000 objetos, entero | 3133144 | 2383145 |
| El mismo con `--schema-only` (solo estructura y ejemplos) | 3133144 | 118 |
| PDF de 300 páginas, entero | 149470 | 149658 |
| El mismo, `--query` de una palabra (solo fragmentos relevantes) | 149470 | ~1500 |

En un PDF leído entero no hay ahorro frente a `pdftotext`: está en leer solo la parte necesaria.
