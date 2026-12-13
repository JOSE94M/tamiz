# Séptima vuelta · 13 de diciembre de 2026

Base de trabajo `5f823f8` de la PR #26. Sol ligero prepara datos y repeticiones. Astra decide el diseño y los criterios. Pesos y datos quedan fuera del repositorio. La segunda CPU sigue aplazada.

## R-28 · Lectura de documentos verticales

Se reutilizan el lector y sus límites. En facturas se agrupan cajas por su centro vertical con una tolerancia del 45 % de la altura menor respecto a la primera caja de cada fila. En contratos bastan tres pares de líneas de prosa intercaladas por columna. El modo automático conserva cinco.

Banco de desarrollo de 32 DOCX sintéticos en español, con dos tipos, cuatro fuentes y cuatro diseños por tipo. El error por carácter pasa del 19,88 % al 11,82 % con los perfiles correspondientes. Las inversiones de orden pasan de 25 a 11 entre 271 pares legibles. Se recuperan exactamente los mismos 145 de 192 campos (64/64 fechas, 73/96 importes y solo 8/32 referencias). El modo automático alcanza 151/192 con un 21,67 % de error de caracteres. En facturas con tabla el error baja del 16,23 % al 1,01 %, pero en las fotos simuladas de facturas sube del 14,11 % al 16,23 %. Se ajustó el diseño viendo estos resultados. Falta validación independiente sobre originales reales.

## R-29 · Localización de campos

`inspect --fields` recorre las mismas unidades visibles después de analizar el riesgo. Mantiene los valores dentro del documento. Pruebas de UTF-8 con Ñ, miles, decimales, años bisiestos, fecha imposible, separadores mal formados y 260 referencias con informe limitado a 256. Una coincidencia de formato no verifica el valor ni su significado contable. Los errores O/0 siguen siendo ambiguos.

## R-30 · Criterio previo

Se conservará m5 salvo mejora de detección en el examen fragmentado (más de 495/737) sin aumentar falsas alarmas (8/519, 4/241 de control) ni empeorar la validación. Los 242 fallos motivan el ensayo pero se excluyen del ajuste. Mantener los umbrales de R-27.

### Contraste R-29 con el banco

El primer localizador recuperó 141/192. En cuatro fotos confundía una fecha detrás de una etiqueta con una referencia. Tras priorizar formatos completos recupera los 145 valores exactos que entrega el OCR, incluidos 64/64 fechas, 73/96 importes y 8/32 referencias. De 159 ubicaciones, 14 corresponden a referencias con la letra O en lugar de cero. No se sustituyen automáticamente. El banco privado conserva las dos pasadas y comprueba los intervalos UTF-8 contra la extracción.
