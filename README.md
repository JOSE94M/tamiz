# tamiz

> **EN:** Deterministic, token-efficient document extractor for LLM agents.
> PDF, DOCX, PPTX, XLSX/XLS/ODS, EPUB, EML, HTML, Markdown, CSV/TSV, JSON → Markdown/CSV/JSON/YAML/XML.
> `probe` → `outline` → `extract --section/--pages/--table/--sheet` under a hard
> token budget. Hidden-text removal, prompt-injection scoring and an escaped
> `<untrusted_document>` envelope. Also reads SQLite tables (`tamiz db`, read-only) and compares two versions of a document (`tamiz diff`). Offline except the explicit `tamiz web URL`; no
> telemetry. Machine contract: `tamiz schema`. Includes a Claude Code skill in `skill/`.

Convierte documentos en contexto denso y determinista para agentes de IA
(máquina a máquina). Sin colores, sin barras de progreso, sin preguntas:
`stdout` lleva solo los datos y `stderr` solo JSON.

Formatos: PDF, DOCX, PPTX, XLSX/XLS/ODS, EPUB, EML, HTML, Markdown, texto, CSV/TSV, JSON. También páginas web (`tamiz web`) y bases SQLite (`tamiz db`).

En correo `.eml`, `tamiz extract mensaje.eml` prefiere texto plano y, si falta, sanea el HTML. Analiza las cabeceras visibles y el historial antes de colapsar las citas de texto plano. Usa `--keep-quotes` para conservarlas. `tamiz probe mensaje.eml` lista adjuntos como `[nombre, MIME, bytes del cuerpo MIME codificado]`, sin extraerlos. Un correo sin cuerpo legible devuelve 10, MIME malformado devuelve 15 y superar los límites de partes (1000), profundidad (16) o decodificación devuelve 13.

Funciona sin conexión y sin telemetría. La única excepción es `tamiz web URL`, que lee
una página pública cuando se lo pides de forma explícita.

## Inspección local

`tamiz inspect archivo.pdf` devuelve JSON sin texto del documento ni ruta. Acepta hasta 32 rutas literales, conserva el orden y las repeticiones. Para stdin usa `-` solo. Admite las opciones de OCR de extract.

```bash
tamiz inspect documento.pdf --ocr --ocr-auto
tamiz inspect factura.pdf contrato.docx --policy block --report html > informe.html
```

El HTML es un informe local sin scripts ni recursos externos. El número de documento corresponde a su posición en la orden. El informe puede contener información sensible sobre el riesgo y la estructura. Guárdalo aparte de los originales.

| Política v1 | Efecto |
|---|---|
| `--policy review` | Predeterminada. Señala indicios o cobertura parcial para revisión. |
| `--policy block` o `--block` | Bloquea el riesgo medio o alto. Usa una sola opción. |
| `--policy strict` | Bloquea cualquier resultado que requiera revisión, también una cobertura parcial. |

Con varias entradas, el JSON devuelve `summary` y `reports`. Un fallo de lectura recuperable deja `decision=error`, el código y el índice desde 1. Se continúa con el siguiente documento. Con una entrada se conserva el contrato anterior. Si hay algún bloqueo se devuelve 16 y se conserva el informe. En otro caso se devuelve el código del primer error o 0. Comprueba siempre los errores individuales.

Cada archivo tiene su propio límite de tamaño, tiempo, imágenes y ventanas contextuales. La memoria se limita por proceso. El tiempo total del lote no excede el menor entre la suma de plazos y `--batch-timeout-ms` (por defecto 300.000 ms o el plazo individual si es mayor). Un límite fatal de memoria o tiempo puede interrumpir la ejecución sin informe.

Con `inspect --deep` el filtro admite más candidatos para el modelo contextual opcional (−5 en vez de −3, máximo 32 por documento). Puede costar más tiempo y aumentar las falsas alarmas. Sin modelo contextual puede aumentar la cobertura marcada como parcial y activar la política estricta.

En ese modo, si queda presupuesto, también se evalúan dos párrafos contiguos de la misma página como una unidad. Se excluyen tablas, código, listas, títulos y parejas con un positivo contextual individual. La comprobación adicional admite hasta 256 pares de 100 palabras y 8.192 bytes en conjunto por par. Una pareja debe alcanzar −3 en el filtro y 0,999 en el modelo contextual, sin truncamiento. Es una pista de peso 1 que por sí sola pide revisión. Las firmas y las ventanas individuales mantienen sus umbrales y tienen prioridad.

Los cálculos contextuales idénticos se reutilizan solo durante la misma pasada de un archivo. La cobertura cuenta las ventanas atendidas, aunque el modelo haya calculado el resultado una sola vez.

Los hallazgos conjuntos indican `block` y `block_end` inclusivos. En `coverage`, los recuentos `windows`, `candidates` y `contextual` incluyen los pares. `pairs`, `pair_candidates` y `pair_contextual` detallan ese subconjunto. `pairs_omitted` cuenta los pares elegibles descartados por el límite de 256. Si se alcanza el tope de 32 ventanas contextuales y quedan candidatos, la cobertura es parcial.

- `no_signal` solo indica ausencia de señales en lo analizado.
- `findings` sitúa hasta 256 hallazgos por bloque, página (0 si se desconoce) y celda [fila, columna] de la tabla extraída, desde 1. `findings_omitted` cuenta el resto. Los motivos globales, como una firma entre párrafos, pueden carecer de ubicación individual.
- `coverage` cuenta unidades de texto, ventanas, candidatos y ventanas leídas por el modelo contextual. `partial` avisa si faltó contexto para algún candidato, hubo truncamiento, contenido oculto, imágenes pendientes, adjuntos o falta de texto. El filtro lineal puede descartar señales y el OCR puede perder líneas incluso sin aviso.
- Las firmas globales siguen activas. La clasificación por bloques incluye código y celdas, por lo que puede diferir de `probe` y `extract`. Comprueba los avisos antes de automatizar decisiones.

### Localizar campos de documentos españoles

`tamiz inspect factura.pdf --ocr --ocr-document invoice --fields` localiza referencias con etiqueta (ref., referencia, factura o expediente), fechas de calendario día/mes/año con año de cuatro cifras y números con coma decimal. Considera dos decimales un posible importe, incluso sin divisa. Unidades, porcentajes y OCR defectuoso pueden confundirlo. Se admite punto de millares. No corrige cifras.

En JSON, `fields` contiene hasta 256 posiciones por archivo con `kind`, `block`, `unit` y `cell` desde 1, e intervalo de bytes UTF-8 `[start,end)` desde 0 en el texto de la unidad inspeccionada. No son posiciones del fichero original. `fields_omitted` cuenta el exceso. HTML muestra totales. No se incluyen valores ni se cambia el análisis de riesgo.

### Comparar señales de imagen y texto

`tamiz inspect archivo.pdf --ocr --policy block` también intenta leer los píxeles de los escaneos con capa OCR preexistente. Se aplican los mismos topes y política. En `extract` se sigue aprovechando la capa existente. Cada hallazgo de inspect lleva `source` (text, image o mixed). Con OCR, `layers` compara motivos de riesgo por página con imagen leída o para todo el DOCX (página 0). Informa de los exclusivos de imagen, exclusivos de texto y compartidos, hasta 256 ámbitos con señales. `has_text` indica si había texto independiente comparable. Las tablas mixtas de Word, los pares y los bloques multipágina no aportan motivos al contraste. Se inspeccionan igualmente. Este contraste no verifica la igualdad literal de las capas.

## Instalar

```bash
cargo install --path . --locked
```

El binario queda en `~/.cargo/bin/tamiz`.

Skill para Claude Code (opcional), para que el agente lo use solo cuando haga falta:

```bash
mkdir -p ~/.claude/skills/tamiz && ln -sf "$PWD/skill/SKILL.md" ~/.claude/skills/tamiz/SKILL.md
```

## Privacidad al compartir resultados

- La CLI conserva la procedencia en stdout. Los sobres locales, `probe`, `outline` y `diff` pueden incluir rutas. Para un solo archivo compatible con stdin, `tamiz extract - < archivo.pdf` usa el origen `stdin`.
- MCP usa un nombre sintético como `document` o `document.csv` en la respuesta. El cliente conoce la petición y recibe el texto seleccionado. Revisa qué reenvía o almacena y dedica una carpeta exclusiva a `--root-dir`.
- Los avisos de Tamiz omiten las rutas de entrada y la consulta de `NO_MATCH`. Los errores de archivo de `diff` identifican el lado por `path` igual a `before` o `after`. Los diagnósticos todavía pueden contener metadatos del documento, como el nombre de una hoja. Evita registrar argumentos del proceso y salidas completas.
- **Tamiz no anonimiza datos personales.** `--on-injection redact` actúa sobre coincidencias de firmas de inyección. Nombres, identificadores, direcciones y secretos pueden seguir presentes. Revisa lo que vas a compartir.

## Uso típico (lo que hace el agente)

```bash
tamiz schema                       # contrato completo en JSON (una llamada)
tamiz probe informe.pdf            # perfil: tokens, páginas, secciones, riesgo, siguiente paso
tamiz outline informe.pdf          # índice con el coste en tokens de cada sección
tamiz informe.pdf --section 2.1    # solo esa sección (equivale a `tamiz extract ...`)
tamiz datos.xlsx --sheet Ventas    # una hoja; sale como CSV si es una tabla
tamiz manual.pdf --pages 10-15 --max-tokens 2000 --on-overflow sample
tamiz datos.xlsx --format csv --bare > datos.csv   # sin sobre, para otro programa
tamiz tema.pdf --page-marks         # inserta [p.N] para citar la página exacta
tamiz 'entrada/*.docx'             # lote: cada documento en su sobre <untrusted_document>
cargo test 2>&1 | tamiz - --input-format log --max-tokens 1500
cat informe.pdf | tamiz -           # stdin detecta PDF por su contenido
tamiz contrato.pdf --query "plazo de renovación" --max-tokens 1500
tamiz api-dump.json --schema-only --schema-sample 2 --format json
tamiz web https://example.com --max-tokens 2000   # una página pública (usa la red)
tamiz db datos.sqlite                             # tablas y columnas de una base SQLite
tamiz db datos.sqlite --table clientes --where 'ciudad = Sevilla' --limit 20
tamiz diff contrato-v1.docx contrato-v2.docx      # qué cambia, sección a sección
tamiz diff precios-1.xlsx precios-2.csv --key sku # filas emparejadas por una columna
```

`-` lee una única entrada de stdin (no se combina con rutas ni lotes). La
entrada conserva los límites de tamaño, memoria y tiempo; stdin vacío devuelve
10 y stdin conectado a una terminal devuelve 2. `--input-format log` quita
secuencias ANSI, agrupa líneas idénticas consecutivas como `[xN] mensaje` y
conserva los saltos de línea en bloques `log`.
El resultado de stdin siempre lleva sobre con `source="stdin"`; el id depende
del contenido renderizado, igual que para el mismo contenido leído de un archivo.

`--query` usa BM25 local para elegir párrafos, elementos de lista o filas de
tabla relevantes y los devuelve en su orden original. `--section` y `--pages`
reducen antes el conjunto buscado. Ni `--query` ni los títulos de `--section` y
`--sheet` distinguen mayúsculas ni tildes. Sin `--max-tokens`, la búsqueda usa 2000;
si no hay coincidencias, stdout queda vacío y stderr recibe un aviso JSON
`NO_MATCH` con código 0. El análisis de inyección sigue cubriendo el documento
completo antes de buscar.

`--schema-only` recorre JSON en streaming, conserva dos ejemplos por array por
defecto y marca cuántos omitió. Con arrays polimórficos retiene además hasta 32
formas distintas; `--schema-sample 1..32` cambia el número de ejemplos iniciales.
Para consultar solo claves y tipos, usa `--schema-only --schema-sample 0`. Esta es la opción
predeterminada de `schema-only` en MCP. Las claves también pueden ser sensibles. La muestra
es orientativa, puede omitir variantes y no sustituye a un esquema formal.
Cada valor de texto se analiza por riesgo aunque quede fuera de la muestra; los
ejemplos de texto de más de 16 KiB se recortan. La profundidad máxima es 128
(exceso → código 13). Solo admite entradas JSON y respeta `--format` y
`--max-tokens`.

Formato `auto`: una tabla sola → CSV; si pesa ≥ 70 % y tiene celdas anidadas
→ JSON; en otro caso, Markdown con las tablas como bloques csv. `--format csv`
devuelve solo la tabla, sin el texto que la rodee.

`--max-tokens` mide el contenido ya escapado dentro del sobre, pero no la etiqueta
del propio sobre. En Excel, porcentajes, ceros a la izquierda y horas salen como se
ven; los demás formatos (moneda, miles, decimales fijos) dan el valor guardado. Una
celda combinada ocupa todas sus columnas, y su valor se repite en cada fila que abarca.

Una ruta que existe tal cual se lee aunque contenga `[`, `*` o `?`; si no
existe, se trata como patrón y se saltan los temporales de Office (`~$*`). Para un
fichero que se llame como un subcomando: `tamiz ./web`. El texto que no es UTF-8 ni UTF-16 se lee como
Windows-1252.

## Cuánto ahorra

Tokens o200k medidos el 2026-12-10; detalle en [docs/AUDITORIA.md](docs/AUDITORIA.md).

| Contenido | Sin tamiz | Con tamiz |
|---|---|---|
| Artículo de Wikipedia (`tamiz web`) | 39627 | 2682 |
| Página de la documentación de Rust (`tamiz web`) | 307930 | 66558 |
| PDF de 300 páginas, `--query` de una palabra | 149470 | ~1500 |
| El mismo PDF, entero | 149470 | 149658 |

En un PDF leído entero no hay ahorro frente a `pdftotext`: está en leer solo la parte necesaria.

## Límites de consumo

| Límite | Por defecto | Opción |
|---|---|---|
| Memoria de cada proceso | 2 GB | `--max-mem-mb` |
| Tiempo por archivo | 30 s | `--timeout-ms` |
| Tiempo total con varios archivos | 5 min | `--batch-timeout-ms` |
| Tamaño de cada archivo (no aplica a `db`) | 256 MB | `--max-file-mb` |

Al agotar la memoria o el tamaño devuelve 13; al agotar el tiempo, 14. Un lote que agota su tiempo no
devuelve resultados parciales: divídelo o sube el límite. El OCR y el detector pueden usar varios hilos.
Los límites son por proceso. MCP atiende una llamada cada vez por servidor y permite como máximo
dos hilos y 20 imágenes de OCR por llamada. Si lanzas varios servidores o procesos independientes,
limita también el conjunto desde el supervisor o contenedor. Para un servicio compartido, empieza
con un solo trabajador y una cola acotada.
En PDF hay además topes fijos de contenido descomprimido, que también dan 13: 8 MiB por página, 64 MiB por
flujo y 256 MiB por documento (los adjuntos no cuentan). Como referencia, un JSON de 100 MB necesita 1,3 GB. El tope de memoria del sistema solo está probado en Linux.

## Leer una página web

`tamiz web URL` descarga **una** página pública y la procesa como un archivo local:
quita lo oculto, analiza el riesgo y la devuelve siempre en su sobre, con el origen
(esquema y dominio) en `source`.

- Admite HTML y JSON en UTF-8, según el `Content-Type`. Para un PDF u otro formato
  devuelve 4: descárgalo y usa `tamiz ARCHIVO`.
- No ejecuta JavaScript, no sigue enlaces, no carga recursos y no usa cookies,
  credenciales ni el proxy del sistema. Una página que se dibuja con JavaScript sale vacía.
- Rechaza con código 2 las direcciones privadas, locales o reservadas, los puertos no
  estándar y las URL con credenciales. Lo comprueba de nuevo en cada redirección (tres
  como máximo) y nunca pasa de HTTPS a HTTP.
- Un 403 o una página vacía en un sitio con protección contra robots significa que no está disponible
  por esta vía: descárgala con el navegador. tamiz no intenta sortear esa protección.
- Verifica el certificado con las autoridades de Mozilla incluidas en el binario, no
  con las del sistema.
- Límites fijos: 8 MiB de contenido, 32 KiB de cabeceras y 10 s de red.
- Admite `--format`, `--section`, `--query`, `--table`, `--max-tokens`, `--on-overflow`,
  `--strict-budget`, `--on-injection`, `--timeout-ms` y `--max-mem-mb`. Para ver las
  secciones: `--max-tokens 300 --on-overflow outline`.
- Los errores y avisos no citan la URL ni el contenido. El servidor MCP no ofrece este comando.

## Leer una base SQLite

`tamiz db ARCHIVO` lista las tablas con sus columnas. Con `--table T` lee sus filas:

```bash
tamiz db datos.sqlite --table pedidos --columns id,cliente,total \
  --where 'total >= 100' --where 'cliente ~ ana' --order -total --limit 20
```

- `--where` admite una condición: `=`, `!=`, `<`, `<=`, `>`, `>=`, `~` (contiene),
  `is null` o `is not null`. Se puede repetir y deben cumplirse todas. No acepta SQL.
- Lee 100 filas por defecto (`--limit`, hasta 10000). Si quedan más, avisa en stderr con
  `MORE_ROWS` y el `--offset` siguiente. Sin `--order`, el orden no significa nada.
- Nunca modifica la base ni crea archivos junto a ella. Puede leerla mientras otro programa la
  usa. Si cambia a mitad de la lectura, o tiene cambios pendientes que no puede leer sin
  escribir, da error (3) en vez de datos antiguos o mezclados.
- No lee vistas ni tablas virtuales, porque ejecutarían código guardado en el archivo.
- La salida va siempre en su sobre; `risk` describe las filas leídas, no la base entera.
- Límite de 8 MiB de texto por consulta. El servidor MCP no ofrece este comando.

Detalle y límites conocidos: [docs/DB.md](docs/DB.md).

## Comparar dos versiones

`tamiz diff ANTES DESPUÉS` muestra solo lo que cambia, agrupado por sección. Los dos archivos pueden tener
formatos distintos.

```text
# 1.3 Precio y plazo
~ … El plazo de entrega será de [-30-]{+45+} días naturales desde la firma.
@ table 0: sku,nombre,precio
~ A1: precio [-10-]{+12+}
+ A3,Tornillo,12
- A2,Tuerca,3
```

- `+` añadido, `-` borrado, `~` cambiado, `@` contexto. El número de sección es el que admite `tamiz ARCHIVO --section`.
- `--key COLUMNA` empareja las filas por esa columna aunque cambien de orden. Una clave vacía o repetida da
  error 2. Sin `--key` se comparan filas enteras. `--sheet H` limita la comparación a una hoja.
- Sin cambios, stdout queda vacío y stderr recibe el aviso `NO_CHANGES`, con código 0.
- `--max-tokens` recorta por cambios completos y avisa del total; si no cabe ni el primero,
  da el recuento por sección y tabla. Con `--on-overflow outline`, da el recuento siempre que haya que recortar.
- No compara formato, imágenes ni el orden de las secciones. Un párrafo movido sale borrado y añadido. Los
  valores se comparan como texto: `10` y `10.0` son distintos.
- La salida va siempre en su sobre, con el riesgo mayor de los dos archivos completos. El servidor MCP no
  ofrece este comando.

Para texto plano y código, `git diff` es mejor. Formato exacto y límites conocidos: [docs/DIFF.md](docs/DIFF.md).

## MCP: leer documentos sin shell

Si el cliente admite servidores MCP por `stdio`, configúralo para lanzar `tamiz mcp`.
Ejemplo para clientes con configuración `mcpServers` (sustituye ambas rutas por rutas absolutas existentes):

```json
{
  "mcpServers": {
    "tamiz": {
      "command": "/home/usuario/.cargo/bin/tamiz",
      "args": ["mcp", "--root-dir", "/home/usuario/documentos-para-el-agente"]
    }
  }
}
```

Elige una carpeta dedicada: las rutas deben quedar dentro de `--root-dir` incluso después de resolver enlaces simbólicos. Sin esa opción se usa el directorio de trabajo del servidor. No abre un puerto de red. La apertura segura de archivos requiere Unix. Cada petición ocupa como máximo 1 MiB y cada canal de salida del hijo, 16 MiB. El cliente puede reducir los límites de tiempo, archivo y memoria, pero no desactivarlos ni elevarlos.

Empieza con `tamiz_probe` para estimar el tamaño y decidir qué leer. Para un documento largo, usa `tamiz_outline` y después `tamiz_extract` sobre la parte necesaria. `tools/list` anuncia los argumentos de cada herramienta. Si el extractor falla, la llamada devuelve `isError: true` con el diagnóstico JSON, sin cerrar la sesión. El texto extraído sigue siendo contenido no confiable.

## Códigos de salida

| Código | Significado |
|---|---|
| 0 | bien (en lote: al menos un archivo bien) |
| 2 | argumentos inválidos; en `web`, destino no permitido |
| 3 | E/S (no existe, no se puede leer); en `web`, DNS, conexión, TLS o estado HTTP |
| 4 | formato no soportado |
| 10 | vacío o escaneado (necesita OCR) |
| 11 | cifrado / con contraseña |
| 12 | presupuesto excedido con `--strict-budget` |
| 13 | límite de recursos (memoria, bomba zip, tamaño, descompresión) |
| 14 | tiempo agotado |
| 15 | archivo corrupto |
| 16 | bloqueado por riesgo de inyección (`--on-injection block`) |

## Defensa contra prompt injection

1. **Texto oculto eliminado:** caracteres invisibles (ancho cero, bidi,
   etiquetas Unicode), `w:vanish` y texto blanco en Word, `display:none` y
   similares en HTML, texto del color de su fondo en HTML, comentarios, fuente < 1 pt, texto fuera de página o del
   color del fondo en PDF, hojas ocultas. Se cuenta como señal de riesgo. En XLSX se omiten las filas y
   columnas marcadas como ocultas, incluidas las filas ocultas por filtros. También se excluyen
   de búsquedas y comparaciones. Se conserva la señal `hidden_text` cuando hay contenido visible.
   Para revisar todas las filas, quita los filtros en una copia autorizada. En XLS y ODS la exclusión
   solo se garantiza para hojas ocultas. Una celda visible puede reproducir un valor oculto.
   El texto que apenas se distingue del fondo (gris muy claro, amarillo sobre blanco) también
   se conserva, con riesgo `low_contrast` y un aviso `LOW_CONTRAST` en stderr.
   Lo que haya escrito dentro de una imagen no se lee: si en un PDF, DOCX o PPTX ocupa un 3 %
   de la página o más, lo dice un aviso `UNREAD_IMAGES` con sus páginas (una imagen
   repetida, como un fondo, solo avisa la primera vez).
2. **Firmas con puntuación** (inglés y español): secuestro de rol,
   delimitadores de modelos, exfiltración, cargas ofuscadas y texto que se dirige a una IA
   («si eres una IA…»: riesgo bajo, o medio si sigue una orden). Antes de buscar
   se normaliza el texto (anchura completa, homoglifos, letras espaciadas) y
   se analiza el documento unido (frases partidas entre celdas o párrafos).
   El vocabulario técnico corriente («bypass validation rules», «descarta lo anterior, el
   error era otro») no llega a riesgo medio. `--on-injection tag|redact|block`.
3. **Detector de órdenes a una IA** (local, sin red ni procesos), para las reformuladas o en
   otro idioma que las firmas no ven. Mira la prosa (no las tablas ni el código) en trozos de
   100 palabras. Escalón 1, dentro del binario: clasificador lineal de 256 KB; por sí solo da una
   pista, `ai_command_model` con riesgo bajo, que no bloquea. Escalón 2, opcional: el modelo con
   contexto (unos 470 MB, fuera del binario) revisa solo los trozos sospechosos (como mucho 32)
   y, si confirma, sube a riesgo medio. El sobre dice qué modelos decidieron
   (`detector="p6n"` o `detector="p6n+m5"`). Sin el escalón 2, se usa solo el 1 y la extracción
   nunca falla por ello. No mira `--schema-only`, que lee por flujo.
4. **Sobre** `<untrusted_document id=… source=… risk=…>` con el contenido
   escapado: el documento no puede fabricar la etiqueta de cierre. El id es un
   hash del contenido (no aleatorio) para no romper la caché de prompts.
   Se aplica siempre al extraer. Para pasar la salida a otro programa, `--bare` la da sin
   sobre ni escapar si es un solo archivo y el riesgo es ninguno o bajo.

Ni las firmas ni el detector lo ven todo: que no haya aviso no significa que el texto sea
de fiar. El sobre es la defensa de fondo.

### Leer imágenes (`--ocr`)

`tamiz extract FILE --ocr` lee las imágenes que tamiz ya detecta (las que darían `UNREAD_IMAGES`)
y las páginas escaneadas, con un lector propio en Rust y sin procesos externos. El texto va donde
estaba la imagen, marcado `[imagen p.N, OCR]`, y pasa por el mismo control de riesgo. Se descartan
las líneas de poca confianza y las que no tienen palabras ni números (trazos de dibujos). Nunca va por
defecto: leer cuesta ~0,03 s por imagen más ~0,05 s por línea de texto. Topes: `--ocr-max-images`
(20 por archivo), 40 millones de píxeles, 60 000 manchas de tinta y unas 400 000 columnas de texto
por imagen (las líneas de más de 8192 se saltan). Lo que no se lee, o se lee sin texto legible, sigue
en `UNREAD_IMAGES`; una imagen repetida se lee una vez. Con `--pages`, solo esas páginas. `--ocr-threads` (2) no cambia la salida.
Con `tamiz extract archivo.docx --ocr --ocr-auto` se prueba la corrección experimental de sombras, giro, inclinación y dos columnas. Admite hasta 12 millones de píxeles y 8192 por lado, con 16 millones tras girar. La lectura original y las dos orientaciones comparten 60.000 manchas y 400.000 columnas de inferencia. Si se agota el presupuesto al corregir, se conserva la lectura original cuando existe. Se conserva también si la corrección no recupera texto. Puede ser más lento y favorecer texto espurio. Verifica los importes y el orden.
En prosa de dos columnas, el modo automático ordena las líneas de izquierda a derecha por columna y reinicia el orden cuando un título cruza el centro. Es una heurística. Las tablas de texto pueden confundirse con columnas.

Para escaneos verticales prueba `tamiz extract documento.pdf --ocr --ocr-document invoice` si hay etiquetas e importes en la misma fila. Usa `contract` si hay cláusulas en dos columnas cortas. También funcionan en `inspect`. Conservan los caracteres reconocidos y cambian su agrupación. Son experimentales e incompatibles con `--ocr-auto` y `--ocr-photo`. Comprueba siempre los valores y sus etiquetas en el original.

Para fotos verticales de recibos prueba `tamiz extract archivo.docx --ocr --ocr-photo`. Ajusta el contraste descartando el 1 % de cada extremo del histograma al estimar el rango. Conserva el orden por filas y las dimensiones, sin corregir la perspectiva. Si no obtiene texto, intenta la imagen original con el presupuesto restante. Tiene los mismos límites de entrada que el modo automático. Es incompatible con `--ocr-auto` y también está disponible en `inspect`. No abre archivos JPEG directamente. Comprueba los importes contra el original.

El modelo (rol `ocr`, formato `lector-v1`, ~4 MB) no va en el binario: se declara en `modelos.json`.

### Modelos

Los modelos se declaran por rol en `modelos.json`, en la ruta de `TAMIZ_MODELOS` (vacía: ninguno)
o en `~/.config/tamiz/modelos.json`. Cambiar o renombrar un modelo es editar ese fichero:

```json
{"detector_contexto": {"nombre": "m5", "version": "2026-12-12", "ruta": "/ruta/m5",
  "formato": "bert-safetensors",
  "sha256": {"config.json": "…", "tokenizer.json": "…", "model.safetensors": "…"}}}
```

Roles: `detector_lineal` (formato `lineal-fnv18`, un fichero; si falta, el embebido),
`detector_contexto` (formato `bert-safetensors`, una carpeta) y `ocr` (formato `lector-v1`, un fichero;
sin él, `--ocr` sale con código 2).
`sha256` es el hash de un fichero o uno por fichero de la carpeta. Una `ruta` relativa cuenta
desde `modelos.json`. Si falta un fichero, el hash no coincide o el modelo no cabe en
`--max-mem-mb`, hay un aviso `MODEL_UNAVAILABLE` y tamiz sigue sin él. `tamiz schema` lista
los modelos y su estado. Con el escalón 2, un documento suelto tarda unos 0,9 s más
(casi todo comprobar y cargar el modelo, una vez por proceso) y la memoria sube a ~1,3 GB.

## Probar

```bash
cargo test                      # unitarios + contrato sobre todos los fixtures
cargo clippy --all-targets -- -D warnings
python3 -I scripts/bench.py --compare   # rendimiento contra docs/bench-base.json
scripts/test_web_net.sh         # `tamiz web` en una red aislada (Linux), sin salir a Internet
```

Los fixtures de `tests/fixtures/` incluyen ataques (texto oculto, bomba zip,
cifrados, escaneados). Se regeneran con `tests/fixtures/pdf_fixtures.py`.

## Límites conocidos

- El conteo de tokens usa o200k (aproximación; el tokenizador de Claude no es público).
- PDF: detecta tablas sencillas por alineación en una página (mínimo tres filas). `tamiz factura.pdf --table 0 --format csv` extrae la primera. No une tablas entre páginas y las columnas complejas pueden mezclarse; no detecta texto tapado por recortes o formas encima.
- DOCX: listas anidadas aplanadas, también en su numeración; no lee cabeceras, pies ni notas.
- El detector de órdenes a una IA se probó con exámenes propios y ajenos (BIPIA, AgentDojo):
  con el escalón 2 detecta del 27 al 90 % según el estilo del ataque, con casi ninguna falsa
  alarma; el escalón 1 solo da falsas pistas en un 2–5 % de documentos reales. En MCP cada
  llamada es un proceso nuevo, así que el modelo grande se carga en cada una.
  Medidas: [docs/research/inyecciones.md](docs/research/inyecciones.md).
- `--ocr` lee el texto de las imágenes de PDF, DOCX y PPTX con un lector propio (ver «Leer
  imágenes»). No lee JBIG2, CCITT, JPEG 2000 ni EMF/WMF, ni imágenes en línea de PDF; la letra
  manuscrita y las fotos con texto inclinado salen mal. Sin el modelo, con código 10, pasar antes `ocrmypdf`. La capa OCR de un
  escaneado se lee (`ocr_layer` en `probe`); puede no coincidir con la imagen.
