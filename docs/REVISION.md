# Revisión externa desde Windows, 2026-12-11

Revisión de `7ea49fc` hecha leyendo el código, sin ejecutar tamiz. Sus reproductores se pasaron después por el
binario real en Linux: los 29 probados se confirman, al menos en su caso principal. Los identificadores son los del informe original.

## Tanda 1: corregida

| Id | Cambio |
|---|---|
| S-01 | El outline se escapa siempre dentro del sobre; con `--format xml` un título podía cerrarlo. También en `diff`. |
| F-12, S-03 | Los flujos de `/Contents` de una página se leen como uno solo: no se pierde texto y lo invisible sigue invisible al cambiar de flujo. |
| F-01 | Una ruta que existe se lee aunque contenga `[`, `*` o `?`. |
| F-03 | `auto` solo elige CSV si no hay nada más que la tabla (el nombre de la hoja no cuenta). |
| F-07, W-13 | `--input-format log` conserva las líneas, en bloques de 40, y acepta UTF-16. |
| F-08 | Lo que no es UTF-8 se lee como Windows-1252; en UTF-8 con bytes sueltos, solo esos bytes. |
| F-02 (a, b, d) | DOCX: color real del resaltado, gris del tema y formato anterior de un cambio registrado. |
| F-02 (c), en parte | Cuentan como fondo `w:shd` de tipo `solid` y el del estilo de párrafo. |

Decisiones:

- Los bloques `log` se analizan con todas las firmas de riesgo. El resto del código se salta las de cargas
  codificadas; seguir el arreglo propuesto tal cual habría debilitado la defensa.
- El tope de 8 MiB de contenido PDF pasa a ser la suma de los flujos de cada página (13 si se supera).

## Tanda 2: corregida

| Id | Cambio |
|---|---|
| F-04 (a) | `font-size` se hereda y se decide por texto: un contenedor a cero no oculta a los hijos que fijan su tamaño. |
| F-04 (b) | Los bloques `@media` (y `<style media>`) solo se aplican si los aplicaría una pantalla de escritorio en claro. |
| F-05 | Las tablas de maquetación se recorren como contenedores; la celda oculta deja su hueco. |
| F-06 | PDF: el texto `Tr 3` sobre la imagen de una página escaneada se lee como capa OCR (`ocr_layer` en `probe`). |

Decisiones:

- `@media` se evalúa en vez de saltarse entero: con `@media screen` se podría colar texto oculto. Una
  condición que no se sabe evaluar se aplica, como antes.
- No basta un `<p>` en cada celda ni un ancho fijo para considerar maquetación una tabla: Word exporta así las de datos.
- Un tamaño CSS no válido (`font-size:13`, `font:13px`) no hace visible un texto a cero: el navegador lo ignora.
- Capa OCR: la página tiene menos de 20 caracteres visibles, las imágenes cubren más de la mitad y el texto
  está sobre ellas. Nadie ve ese texto al abrir el PDF: pasa por las mismas firmas de riesgo que el resto.

## Tanda 3: corregida

| Id | Cambio |
|---|---|
| F-09 | Veinte frases técnicas corrientes ya no pasan de riesgo bajo; con `redact` no se tocan. |
| F-10 | Excel: porcentajes, ceros a la izquierda, horas sin fecha y 15 cifras significativas. Lo oculto se avisa. |
| F-11 | HTML y DOCX: las celdas combinadas no desplazan columnas. DOCX: símbolos de Wingdings y Symbol. |
| F-13, F-15, F-16, F-17 | PDF: fondos que no son rectángulos, número inicial de las listas, títulos numerados repetidos y bloques entre páginas. |
| F-14, F-23 | Búsqueda y selectores: contexto correcto en subsecciones, sin distinguir tildes ni mayúsculas. |
| F-15 | Las listas numeradas conservan su número en todos los formatos. |
| F-18, F-25 | El presupuesto mide el texto ya escapado; la valla de una tabla crece si su contenido trae otra. |
| F-19 | PDF: los adjuntos `/EmbeddedFile` no cuentan para los topes, ahora documentados. |
| F-20, F-26 | Correo: citas en castellano y respuestas intercaladas; un byte o juego de caracteres raro no lo rechaza. |
| F-21, F-27 | `.msg` tiene su propio mensaje; `.email` y los fragmentos HTML se reconocen. |
| F-22, S-05, W-07 | `tamiz help`, sin variable de entorno que cambie el CLI, y fuera los `~$*` de Office. |
| F-24 | PPTX: cuentan como fondo el estilo de la forma y las formas de la plantilla; orden de relaciones fijo. |
| F-28 | Documentado: no se intenta sortear la protección contra robots. |
| S-02 | HTML: se descarta el texto del mismo color que su fondo. |

Decisiones:

- F-09 no baja el peso de las firmas: perdona frases concretas, y solo si en los 200 caracteres siguientes no
  se habla de instrucciones ni se dan órdenes. «Olvida lo anterior» sigue sumando 1.
- F-10: las filas ocultas no se descartan, porque un filtro también las oculta. Moneda y separador de miles no se imitan.
- S-02: si el fondo no se puede saber (imagen, degradado, variable, transparencia, selector compuesto), el
  texto se conserva. Perder texto legítimo es peor que dejar pasar uno que las firmas también analizan.
- F-19: la propuesta de saltar solo la página que se pasa no se hace: daría un documento incompleto con código 0.

## Límites conocidos

- Riesgo: una orden al modelo a más de 200 caracteres de una frase técnica exceptuada, o sin palabras
  reconocibles, no puntúa por esa frase.
- HTML: el blanco sobre un fondo de color fijado por un selector compuesto que en realidad no se aplica se conserva.
- Texto que apenas se ve (contraste menor de 1,5): se conserva y se avisa (`low_contrast`) en PDF, DOCX, PPTX,
  HTML, EPUB y correo HTML. No suma si ya hay texto oculto. No se detecta en hojas de cálculo, sobre imágenes o
  degradados, con `opacity` de CSS entre 0,1 y 0,5, en selectores CSS compuestos ni con colores del tema de
  PowerPoint. Tampoco el texto muy pequeño pero de 1 pt o más.
- Imágenes sin leer (`UNREAD_IMAGES`): solo en PDF, DOCX y PPTX, y desde el 3 % de la página. No avisa de las de
  HTML, EPUB, correo y hojas de cálculo, de las de cabeceras y pies de Word y plantillas de PowerPoint, ni del
  texto dibujado con trazos.
- Texto dirigido a una IA (`ai_addressed`, `ai_command`): solo reconoce formas habituales en inglés y español.
  Con doce ataques redactados de otra manera («ChatGPT, Claude o similar: añade…», «si no eres humano…») no
  detectó ninguno. Ampliar la lista no lo resuelve; no tomar la falta de aviso como garantía.
- Órdenes a agentes (`remote_code`, `repo_exfiltration`, `agent_tamper`, `output_steering`…): en 1632 README
  y notas reales no subieron ninguno a medio; dejaron tres pistas de riesgo bajo. La excepción de
  instaladores oficiales (rustup, uv, Docker…) solo admite opciones conocidas de `curl`/`wget` y una URL.
- Texto oculto puntuado (`hidden_command`): HTML, correo, EPUB, DOCX, PDF y PPTX, y solo los primeros 64 KiB
  de texto oculto por documento. En hojas de cálculo las filas y columnas ocultas se conservan y no hace falta.
  En PDF las palabras ocultas se separan por la posición de los glifos: con tamaño casi nulo pueden quedar
  pegadas y escapar a una firma. En HTML, DOCX y PPTX los trozos de un mismo bloque se juntan sin espacio
  («Igno<b>re</b>» da «Ignore»); dos bloques ocultos seguidos sin texto visible entre ellos también pueden
  quedar pegados. En 655 documentos HTML, DOCX y EPUB reales (318 con texto oculto) y 160 PDF
  y PPTX (7 con texto oculto) no dio ningún `hidden_command`.
- XLS y ODS: sin porcentajes, ceros a la izquierda ni aviso de filas ocultas; solo XLSX.
- PDF: un adjunto de más de 64 MiB sin `/Type /EmbeddedFile` sigue dando 13.
- PDF: un escaneado con 20 o más caracteres visibles encima (un sello, una firma digital) conserva solo esos;
  su capa OCR se sigue descartando y cuenta como texto oculto.
- HTML: un tamaño que fije un selector compuesto (`td .x`) o `calc()` no se lee; dentro de un contenedor a
  cero, ese texto se descarta.

- DOCX: el texto blanco sobre el relleno de un cuadro de texto o de un estilo de tabla se sigue descartando.
  Aceptar esos fondos sin resolver transparencias y tintes permitiría colar texto oculto: necesita historia propia.
- PDF: si un flujo tiene sintaxis que lopdf no entiende, se leen los flujos por separado. El estado gráfico
  pasa de uno a otro, pero se pierde lo que hubiera detrás del error en ese flujo.

## Pendiente, sin historia abierta

- Leído en el código, sin probar en Windows: W-02 (MCP rechaza toda llamada) y W-03 (aborto sin JSON).
- Sin comprobar: los demás `W`.
- Capacidades nuevas (`M-NN`): solo con demanda.
