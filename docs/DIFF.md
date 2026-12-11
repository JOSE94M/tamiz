# R-17: `tamiz diff`

Estado: **implementada el 2026-12-11** (H1 a H4) y fusionada en `master` (`eb9f847`, PR #12). Código en `src/diff.rs` y `src/diff/`; pruebas
en `tests/diff.rs`.

## Cuándo usarlo

Frente a `diff -u <(tamiz v1) <(tamiz v2)` añade filas emparejadas por clave, la sección de cada cambio, un
presupuesto de tokens y el riesgo de los dos documentos. Para texto plano y código, `git diff` es mejor.

Medido el 2026-12-11 en release (tokens o200k):

| Caso | `diff -u` | `tamiz diff` | Leer la versión nueva |
|---|---|---|---|
| README de este repo, dos versiones reales | 3211 | 2568 | 3130 |
| ROADMAP de este repo, dos versiones reales | 6342 | 4822 | 14017 |
| CSV sintético, 20000 filas reordenadas y 50 celdas cambiadas, `--key` | 432908 | 716 | 218010 |

La ventaja grande está en las tablas con `--key`; en texto es de un 20 a un 25 %. Tiempos de 0,01 a 0,03 s y
hasta 24 MB. Peor caso medido, dos Markdown de 5 MB con 1,66 millones de párrafos cada uno: 2,5 s y 0,73 GB.
Falta medir con parejas reales de DOCX, XLSX y PDF.

## Contrato

`tamiz diff ANTES DESPUÉS [--key COLUMNA] [--sheet H] [--max-file-mb N]`, más las opciones de salida comunes
(`main::OutArgs`). Dos archivos locales; sin red, sin lotes, sin `-` y sin escribir nada. Salida siempre en el
sobre, con `source` (antes), `target` (después) y `changes` (total, aunque se recorte).

- Código 0 tanto si hay cambios como si no: 1 ya significa error interno. Sin cambios, stdout vacío y
  aviso `NO_CHANGES` en stderr.
- Se compara el texto ya saneado: formato, espacios repetidos y saltos de página no son cambios.
- El riesgo se evalúa sobre los dos documentos completos, antes de comparar, y cuenta el mayor.
- `redact` se aplica a los dos documentos antes de comparar, para que las marcas no partan una firma. Un cambio
  dentro de un fragmento censurado no se ve.
- `--format auto` es `md`. `csv` no se admite (2): el resultado no es una tabla. `--on-overflow sample` tampoco (2).

- `--max-tokens` recorta por cambios completos. Si no cabe ni el primero, sale el recuento de
  `--on-overflow outline`: una línea por sección (`1.2 Plazo: +1 -0 ~2`) y, dentro, por tabla.

### Formato del resultado

Un título por sección con cambios (`# 3.2 Plazo`; nueva, `# + 3.2 Plazo`; borrada, `# - 3.2 Plazo`) y un bloque
```` ```diff ````. El número es el de `--section` en el documento nuevo, o en el antiguo si la sección se borró.
Sin título antes del primer encabezado. Cada línea del bloque empieza por su signo y un espacio:

| Línea | Significado |
|---|---|
| `+ texto` / `- texto` | Párrafo, elemento de lista o línea de código añadido / borrado |
| `~ … plazo de [-30-]{+45+} días …` | Párrafo con palabras cambiadas; `…` sustituye lo que no cambia y queda a más de 8 palabras |
| `~ # Artículo [-5-]{+6+}` | Título cambiado en una sección con el mismo contenido |
| `@ table 0: sku,nombre,precio` | Tabla comparada (índice de `--table`) y su cabecera; no cuenta como cambio |
| `~ columns: [-iva-]{+descuento,nota+}` | Columnas quitadas o añadidas; sale una vez, sin sus valores |
| `~ A1: precio [-10-]{+12+}; stock [-3-]{+4+}` | Con `--key`, celdas cambiadas de la fila `A1` |
| `+ A3,Tornillo,12` / `- A2,Tuerca,3` | Fila añadida / borrada, en CSV |
| `@ before: sku,iva,precio` | Cabecera antigua: solo si difiere y hay filas borradas |

Las marcas dentro de una línea no se pueden distinguir de un documento que contenga literalmente `[-` o `{+`;
el signo inicial sí es fiable, porque ningún texto puede abrir una línea nueva.

### Límites conocidos

- No se comparan formato, nivel de los títulos, su numeración, tipo de lista, lenguaje de un bloque de código,
  imágenes ni el orden o el padre de las secciones; con las columnas emparejadas por nombre, tampoco su orden.
- Un párrafo movido sale borrado y añadido. Los valores se comparan como texto: `10` y `10.0` son distintos.
- Dentro de una sección salen primero los textos y después las tablas.
- Los párrafos se emparejan si comparten al menos la mitad de las palabras. En tramos muy grandes el emparejado
  es el k-ésimo con el k-ésimo, y las zonas que agotan el trabajo disponible salen enteras como `-` y `+`.
- La primera fila de una tabla se trata como cabecera aunque el documento no la marque.
- De un correo se comparan también las citas, que `extract` colapsa.
- DOCX frente a su PDF: los saltos de párrafo y los títulos detectados difieren, así que salen cambios falsos.

## Historias, por orden de valor

### H1 · Comparar tablas por clave

Como persona que recibe una hoja de precios nueva, quiero ver qué filas cambian aunque vengan en otro orden,
para no repasarla entera.

- [x] Opción `--key COLUMNA`; emparejar filas por su valor, sin distinguir mayúsculas en el nombre de columna.
- [x] Mostrar filas añadidas, borradas y celdas cambiadas con su valor anterior y nuevo.
- [x] Clave repetida o vacía: error 2 que lo explique, nunca un emparejamiento al azar.
- [x] Columnas añadidas o quitadas: indicarlas una vez, no en cada fila.
- [x] Sin `--key`, comparar filas enteras; una fila movida sale como borrada y añadida.

| Prueba | Resultado esperado |
|---|---|
| Mismas filas en otro orden, con `--key` | `NO_CHANGES` |
| Una celda cambia y la tabla se reordena | Solo esa celda, con ambos valores |
| Fila añadida y fila borrada | Una de cada, con su clave |
| Clave duplicada, vacía o columna inexistente | 2, stdout vacío |
| Columna nueva al final o en medio | Una línea de columna; las demás celdas no cambian |
| CSV frente a XLSX con los mismos datos | `NO_CHANGES`; si los números se escriben distinto, documentarlo |
| Varias hojas, con `--sheet` y sin él | Compara la pedida, o todas por nombre |

### H2 · Saber en qué sección está cada cambio

Como persona que revisa un contrato, quiero ver cada cambio bajo su sección, para localizarlo sin leer las dos
versiones.

- [x] Emparejar secciones por título y, si se repite, por posición; no por número, que cambia al insertar.
- [x] Comparar párrafos dentro de cada sección y marcar las palabras que cambian.
- [x] Sección nueva o borrada: indicarla con su contenido, sujeto al presupuesto.

| Prueba | Resultado esperado |
|---|---|
| «30 días» → «45 días» en un párrafo largo | Un cambio, en su sección, con las palabras marcadas |
| Sección insertada al principio | Una sección nueva; las siguientes no aparecen |
| Dos secciones con el mismo título | Cada una con la suya |
| Documento sin títulos | Funciona, sin sección |
| Párrafo movido | Borrado y añadido; documentado |
| DOCX frente a su PDF | Termina sin error; las diferencias falsas se documentan |

### H3 · Resultado dentro de un presupuesto

Como agente, quiero limitar los tokens del resultado, para no gastar más que leyendo los documentos.

- [x] `--max-tokens` recorta por cambios completos y avisa con `TRUNCATED` y el total de cambios.
- [x] `--on-overflow outline`: solo recuento de cambios por sección y tabla.

| Prueba | Resultado esperado |
|---|---|
| Mil cambios con `--max-tokens 300` | Nunca pasa de 300; avisa del total |
| `--strict-budget` | 12, stdout vacío |
| Documentos sin nada en común | Termina dentro del presupuesto |

### H4 · Seguro con documentos hostiles

Como usuario, quiero que comparar un archivo ajeno no pueda engañar al agente ni bloquear el equipo.

- [x] Memoria y plazo comunes a los dos archivos, activos antes de leer el primero.
- [x] Algoritmo con tope de trabajo: si se supera, 13 o comparación por bloques, decidido antes de programar.
- [x] Riesgo, `redact` y `block` sobre ambos; el resultado no puede cerrar el sobre.

| Prueba | Resultado esperado |
|---|---|
| Ataque en una parte sin cambios de cualquiera de los dos | `risk="high"`; con `block`, 16 |
| Texto oculto solo en la versión nueva | No se muestra, pero cuenta como riesgo |
| `</untrusted_document>` en una celda o título | Un solo cierre real |
| 100000 líneas distintas en cada lado | Dentro de 2 GB y 30 s, o 13/14; nunca pánico |
| Un archivo falta, está cifrado, dañado o vacío | 3, 11, 15 o 10, indicando cuál de los dos |

## Pruebas comunes a todas

- [x] Un archivo consigo mismo, en cada formato admitido: `NO_CHANGES`.
- [x] Misma entrada y opciones: salida idéntica byte a byte.
- [x] Intercambiar los archivos intercambia añadidos y borrados.
- [x] Todo error es una línea JSON en stderr con stdout vacío.
- [x] `strace`: sin red ni escrituras. Banco sin regresiones en los demás comandos.
- [x] Medir tokens, CPU y memoria frente a `diff -u`: tabla del principio.

## Cierre de cada historia

- [x] fmt, clippy y suite completa en verde. Las pruebas de contrato se escribieron a ciegas, desde este
      documento, pero a la vez que el código: no se vieron en rojo antes.
- [x] Revisión independiente de H4 con el binario.
- [x] README, `schema.json`, `skill/SKILL.md` y `docs/ARQUITECTURA.md` al día.
- [x] Una rama y una PR para las cuatro historias; fusionada con autorización (PR #12).

## Decisiones

- 2026-12-11, Chema: retomar R-17. Se hacen las cuatro historias.
- Algoritmo: alineación exacta con trabajo acotado (`Work`) y, si se agota, comparación por bloques en vez de
  error 13. Depende de la entrada y no del reloj, así que el resultado es determinista.

Fuera de alcance: tres versiones, detectar texto movido, comparar formato o imágenes, aplicar cambios, URL, SQLite y MCP.
