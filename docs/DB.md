# R-16: contrato de `tamiz db`

Estado: implementado el 2026-12-10 (`src/db.rs`, `main::db_cmd`). Lectura local de SQLite, sin escritura, sin red y
**sin SQL del usuario**. Chema aprobó empezar por filtros sencillos; el SQL de solo
lectura necesitaría una historia propia.

## Dos operaciones

- `tamiz db ARCHIVO`: una fila por tabla, por orden alfabético, con sus columnas y tipos.
  Las vistas y tablas virtuales aparecen con su clase, pero no se pueden leer. No cuenta
  filas: en una base grande exige recorrerla entera.
- `tamiz db ARCHIVO --table T`: filas de una tabla. `--columns a,b`; `--where` repetible,
  todas las condiciones deben cumplirse; `--order col` o `--order -col`; `--limit N`
  (100 por defecto, 1 a 10000) y `--offset N`.

Una condición es `COLUMNA OPERADOR VALOR` con `=`, `!=`, `<`, `<=`, `>`, `>=` o `~`
(contiene, sin distinguir mayúsculas ASCII), o bien `COLUMNA is null` / `is not null`.
El valor puede ir entre comillas simples. Sin ellas, son error los valores que casi siempre
delatan otra sintaxis (`and`/`or`, `null`, comillas dobles, `=>`), y también comparar por rango una
columna numérica con un texto: SQLite daría cero filas, o todas, sin avisar. `true` y
`false` valen 1 y 0 en columnas numéricas.

Se admiten también `--format`, `--max-tokens`, `--on-overflow`, `--strict-budget`,
`--on-injection`, `--timeout-ms` y `--max-mem-mb`. La salida va siempre en el sobre.

## Decisiones

1. **El archivo no se modifica ni se crean otros al lado.** Se abre con `mode=ro`. Con `-wal` y `-shm`
   presentes se lee con `readonly_shm=1` e incluye lo último confirmado. Un `-wal` con datos pero sin
   `-shm`, o un diario pendiente, es un error: ignorarlo daría datos antiguos sin avisar. SQLite aplica
   un `-wal` aunque la cabecera no diga WAL, así que se mira siempre la carpeta.
   Una base WAL cerrada se abre con `immutable=1`, sin bloqueos: si al terminar ha cambiado su
   tamaño, su fecha o su `-wal`, es un error (3, «retry later»), nunca una mezcla de dos momentos.
2. **Solo se lee la tabla pedida.** Un authorizer deniega todo salvo leer esa tabla y usar funciones: las
   piden los `DEFAULT` y columnas calculadas corrientes, y `trusted_schema` desactivado las limita a las
   inocuas. Además: vistas desactivadas, modo defensivo, sin extensiones y temporales en memoria.
   Nombres de tabla y columna se comprueban contra el esquema y se citan; los valores van siempre
   como parámetros.
3. **Las vistas no se leen:** ejecutarían SQL escrito por quien creó el archivo.
4. **El riesgo se evalúa sobre todas las filas leídas, antes de recortar por presupuesto,
   no sobre la base entera.** Es una excepción a la regla general: recorrer gigabytes en cada
   consulta no es viable. Por eso el sobre es obligatorio y `risk` describe solo lo leído.
5. **Límites:** 8 MiB de texto leído (13), 16 condiciones y 4096 bytes por valor (2). El plazo lo impone el vigilante del
   proceso (14), que no depende de que SQLite colabore. La memoria de SQLite la limita `RLIMIT_AS` (13).
   Sin tope de tamaño de archivo: no se carga entero.
6. `NULL` se escribe `NULL` y un binario, `[blob N bytes]`. Si quedan filas, stderr avisa con
   `MORE_ROWS` y el `--offset` siguiente, salvo que el presupuesto haya recortado la salida: entonces
   solo sale `TRUNCATED`, porque ese desplazamiento saltaría filas no mostradas. Sin `--order`, el orden es el que elige SQLite: estable para
   el mismo archivo y opciones, pero sin significado.
7. Los errores no citan nombres ni datos de la base, ni el mensaje de SQLite.
8. MCP no lo ofrece en esta historia.
9. Una columna calculada se evalúa al leerla. SQLite solo admite en ella funciones internas
   deterministas, y la memoria y el plazo siguen aplicándose.
10. Los números y `NULL` salen como texto también en JSON, igual que en las hojas de cálculo.

## Aceptación

| Caso | Evidencia |
|---|---|
| Tablas, columnas, filtros, orden y paginación | Salida exacta con el binario real. |
| Archivo y carpeta tras leer (normal, WAL abierto, WAL cerrado) | Mismos bytes y mismos archivos. |
| WAL abierto por otro proceso | Aparece la última fila confirmada. |
| WAL huérfano o diario pendiente | Error, nunca datos antiguos. |
| Otro proceso abre, escribe y cierra sin parar | Datos de un solo momento, o 3. |
| `DEFAULT CURRENT_TIMESTAMP`, columnas calculadas, booleanos | Se leen. |
| Objeto llamado como una función interna de SQLite | No altera el esquema mostrado. |
| Comillas, `;` y SQL en tabla, columna o valor | Se tratan como texto o dan 2. |
| Vista o tabla virtual | 4, sin ejecutar su SQL. Una vista disfrazada de tabla → 15. |
| Base dañada, no SQLite, vacía | 15, 4 y 10. |
| Texto de ataque en una celda | Sobre con riesgo; `block` → 16. |
| Memoria, tiempo y texto excesivo | 13, 14 y 13, con un solo error. |

## Medidas (release, 278 MB y cinco millones de filas)

Listar tablas o leer cinco filas: menos de 10 ms y 16 MB de RSS. Buscar un texto recorriendo la tabla:
0,27 s y 15 MB. Leer 10000 filas: 0,07 s y 20 MB.

## Límites conocidos

- `NULL` no se distingue del texto «NULL», ni `[blob N bytes]` de un texto igual.
- Una fila cuyas celdas elegidas son todas texto vacío no aparece.
- Los saltos de línea y espacios repetidos de una celda se reducen a un espacio, como en las hojas.
- `~` solo ignora mayúsculas en ASCII. `!=` no devuelve los `NULL`, como en SQL.
- Una columna sin tipo declarado que guarda números como texto: `=` los encuentra, `<` y `>` no. En una
  columna `DATE` con texto ISO, compara con la fecha completa: `2025` es un número y todo texto es mayor.
- Filtrar u ordenar por una columna con colación propia de una aplicación (Android) da 4; leerla funciona.
- Una columna con comas en el nombre no se puede pedir en `--columns`, ni filtrar si empieza por espacio.
- Un enlace duro a una base WAL abierta con otro nombre no ve su `-wal`: le faltarían las últimas filas.
- Sin recuentos, uniones ni agregados. `tamiz db` ya no lee un archivo llamado `db`: usa `tamiz extract db`.
- Las tablas internas de una búsqueda FTS aparecen en la lista como tablas normales.
