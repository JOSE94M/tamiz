# Séptima vuelta · 13 de diciembre de 2026

Base de trabajo `5f823f8` de la PR #26. Sol ligero prepara datos y repeticiones. Astra decide el diseño y los criterios. Pesos y datos quedan fuera del repositorio. La segunda CPU sigue aplazada.

## R-28 · Lectura de documentos verticales

Se reutilizan el lector y sus límites. En facturas se agrupan cajas por su centro vertical con una tolerancia del 45 % de la altura menor respecto a la primera caja de cada fila. En contratos bastan tres pares de líneas de prosa intercaladas por columna. El modo automático conserva cinco.

Banco de desarrollo de 32 DOCX sintéticos en español, con dos tipos, cuatro fuentes y cuatro diseños por tipo. El error por carácter pasa del 19,88 % al 11,82 % con los perfiles correspondientes. Las inversiones de orden pasan de 25 a 11 entre 271 pares legibles. Se recuperan exactamente los mismos 145 de 192 campos (64/64 fechas, 73/96 importes y solo 8/32 referencias). El modo automático alcanza 151/192 con un 21,67 % de error de caracteres. En facturas con tabla el error baja del 16,23 % al 1,01 %, pero en las fotos simuladas de facturas sube del 14,11 % al 16,23 %. Se ajustó el diseño viendo estos resultados. Falta validación independiente sobre originales reales.
