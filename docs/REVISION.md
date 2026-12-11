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

## Límites conocidos

- DOCX: el texto blanco sobre el relleno de un cuadro de texto o de un estilo de tabla se sigue descartando.
  Aceptar esos fondos sin resolver transparencias y tintes permitiría colar texto oculto: necesita historia propia.
- PDF: si un flujo tiene sintaxis que lopdf no entiende, se leen los flujos por separado. El estado gráfico
  pasa de uno a otro, pero se pierde lo que hubiera detrás del error en ese flujo.

## Pendiente, sin historia abierta

- Confirmado con el binario: F-04, F-05, F-06, F-09, F-10, F-11, F-13 a F-18, F-20, F-22, F-23, F-27, S-02, S-05, W-07.
- F-25 (valla de tablas) solo se reproduce con una tabla de una columna; F-26, solo con el byte inválido en el cuerpo.
- Leído en el código, sin probar en Windows: W-02 (MCP rechaza toda llamada) y W-03 (aborto sin JSON).
- Sin comprobar: F-19, F-21, F-24, F-28 y los demás `W`.
- Capacidades nuevas (`M-NN`): solo con demanda.
