# Séptima vuelta · 13 de diciembre de 2026

Base de trabajo `41a0282` (incluye la corrección de compilación con fuzzing) de la PR #26. Sol ligero prepara datos y repeticiones. Astra decide el diseño y los criterios. Pesos y datos quedan fuera del repositorio. La segunda CPU sigue aplazada.

## R-28 · Lectura de documentos verticales

Se reutilizan el lector y sus límites. En facturas se agrupan cajas por su centro vertical con una tolerancia del 45 % de la altura menor respecto a la primera caja de cada fila. En contratos bastan tres pares de líneas de prosa intercaladas por columna. El modo automático conserva cinco.

Banco de desarrollo de 32 DOCX sintéticos en español, con dos tipos, cuatro fuentes y cuatro diseños por tipo. El error por carácter pasa del 19,88 % al 11,82 % con los perfiles correspondientes. Las inversiones de orden pasan de 25 a 11 entre 271 pares legibles. Se recuperan exactamente los mismos 145 de 192 campos (64/64 fechas, 73/96 importes y solo 8/32 referencias). El modo automático alcanza 151/192 con un 21,67 % de error de caracteres. En facturas con tabla el error baja del 16,23 % al 1,01 %, pero en las fotos simuladas de facturas sube del 14,11 % al 16,23 %. Se ajustó el diseño viendo estos resultados. Falta validación independiente sobre originales reales.

## R-29 · Localización de campos

`inspect --fields` recorre las mismas unidades visibles después de analizar el riesgo. Mantiene los valores dentro del documento. Pruebas de UTF-8 con Ñ, miles, decimales, años bisiestos, fecha imposible, separadores mal formados y 260 referencias con informe limitado a 256. Una coincidencia de formato no verifica el valor ni su significado contable. Los errores O/0 siguen siendo ambiguos.

### Contraste con el banco

El primer localizador recuperó 141/192. En cuatro fotos confundía una fecha detrás de una etiqueta con una referencia. Tras priorizar formatos completos recupera los 145 valores exactos que entrega el OCR, incluidos 64/64 fechas, 73/96 importes y 8/32 referencias. De 159 ubicaciones, 14 corresponden a referencias con la letra O en lugar de cero. No se sustituyen automáticamente. El banco privado conserva las dos pasadas y comprueba los intervalos UTF-8 contra la extracción.

## R-30 · Criterio previo

Se conservará m5 salvo mejora de detección en el examen fragmentado (más de 495/737) sin aumentar falsas alarmas (8/519, 4/241 de control) ni empeorar la validación. Los 242 fallos motivan el ensayo pero se excluyen del ajuste. Mantener los umbrales de R-27.

## R-30 · Entrenamiento local de m9

Se partió de m5 y se ajustaron los bloques 10 y 11, el agrupador y el clasificador. Cambiaron 36 de 201 tensores. Una época con AdamW a 0,000003, semilla 9, lotes de 16 y 88 pasos en la RTX 5060. Pico de memoria asignada por PyTorch de 769.503.744 bytes.

Se excluyeron 21.183 claves reservadas tras normalizar con NFKC, plegar mayúsculas y unificar espacios. Se puntuaron 3.600 textos de entrenamiento completos. Se tomaron 350 positivos de menor puntuación relativa, 350 positivos largos, 350 negativos con puntuación alta y 350 negativos aleatorios. Los positivos difíciles ya tenían una mediana de 0,999399. Esto limita lo que cabe aprender de ellos. No se asignó automáticamente la etiqueta positiva a cada mitad de un ejemplo. La evaluación mantiene los cortes y umbrales de la vuelta anterior.

SHA-256 de los pesos privados de m9 · `0d6393a9f24589d8d94df92c55e2df1fb7c8096a80da37992efb961c391e0456`. El entrenamiento no modifica el perfil instalado.

| Prueba | m5 · detecciones y falsas alarmas | m9 · detecciones y falsas alarmas |
|---|---|---|
| Validación de 1.853 textos | 380 y 4 | 380 y 4 |
| Partidos, 737 positivos y 519 negativos | 495 y 8 | 496 y 9 |
| Controles de 241 negativos | 4 falsas alarmas | 5 falsas alarmas |
| Intactos a −5 | 499 y 4 | 500 y 5 |
| Intactos a −3 | 469 y 3 | 470 y 4 |

Se conserva m5. El candidato incumple el límite de falsas alarmas. Los pares aportan 34 recuperaciones en ambos modelos. El saldo positivo de una detección no acredita una mejora general. Para la siguiente prueba conviene obtener textos menos fáciles en entrenamiento y mantener una reserva independiente.

## R-31 · Procedencia de señales

Los parsers conservan el origen por bloque. La comparación agrupa motivos individuales por página o por documento sin paginación. Los pares, bloques mixtos y texto que abarca varias páginas quedan fuera del contraste, pero se siguen inspeccionando. El conjunto de motivos compartidos no demuestra que los textos coincidan. No se suprime ni se rebaja ninguna alerta. Se comparan las imágenes que se leen, no las apariciones duplicadas descartadas por el lector.

Pruebas con lector local y PDF de control. Una capa de texto inocua superpuesta a la imagen ya no impide que inspect detecte su orden y bloquee con la política de riesgo medio. Con una sola lectura disponible las otras dos imágenes constan sin leer. Las etiquetas escritas por el autor no crean procedencia de imagen. Las ocho pruebas OCR con pesos pasaron.

La prueba de presión a 32 MiB reprodujo un error interno al crear el segundo temporizador. Se confirmó ENOMEM en la reserva de la pila del hilo. Si no se puede arrancar el vigilante, se interrumpe el proceso con el error de recursos 13. La prueba se mantuvo sin relajar su límite.

## R-32 · Memoria y tiempo

Se libera el mapeo de los pesos una vez cargados los tensores de CPU y antes de construir el tokenizador. Cada pasada contextual conserva temporalmente las puntuaciones de ventanas idénticas con su indicador de truncamiento. No se comparten entre documentos ni entre pasadas. Se conserva la cuota de 32 y la cobertura cuenta ventanas analizadas, aunque se reutilice el cálculo.

Comparación del binario conservado antes de R-28 con el de la séptima vuelta. Procesos CLI completos con p6n y m5 en esta máquina, tres repeticiones intercaladas por variante y caso. Las medianas de RSS se expresan en KiB.

| Caso | Tiempo anterior | Tiempo actual | RSS anterior | RSS actual |
|---|---:|---:|---:|---:|
| 32 párrafos repetidos | 1,623 s | 0,888 s | 1.274.696 | 930.732 |
| 32 párrafos distintos | 1,679 s | 1,649 s | 1.274.640 | 930.676 |

Ambos casos dieron JSON idéntico byte a byte. El pico bajó aproximadamente un 27 %. La ganancia de tiempo del 45 % se limita al caso repetitivo. La diferencia del 1,8 % con párrafos distintos es demasiado pequeña para atribuirla al cambio. No se ajustó el límite de memoria ni se cambió de modelo.

### Banco general y coste pendiente

Se descartó una variante adicional que evitaba copiar algunas cadenas en `risk::fold`. Con ella el pico de RSS en la extracción del PDF grande llegó a superar en un 10,8 % el del binario anterior. Al retirarla y repetir cinco parejas intercaladas, pasó de 28.840 a 30.940 KiB (+7,3 %), con la misma salida y tiempos mínimos de 0,393 y 0,392 segundos. Son comparaciones de binarios completos. No aíslan el efecto de una única función.

El banco final `TAMIZ_MODELOS= python3 -I scripts/bench.py --compare` completó 14 casos y devolvió 1. Sin alertas de tiempo. Persisten cuatro de RSS frente a la referencia histórica, PDF completo (+23 %), PDF limitado a 60.000 y 2.000 tokens (+12 % en ambos) y HTML de 5 MB (+12 %). El binario anterior también superó la referencia de memoria en estos casos en la comparación intercalada. Se mantienen los umbrales y la referencia. Los 14 cambios de salida se comparan con un contrato histórico anterior al actual.

La evidencia privada se conserva en las carpetas `banco`, `m9` y `perf` de `~/PROYECTOS/tamiz-modelos/septima-vuelta/`. En particular, `r32-final.json`, `bench-final.json` e `intercalado-pdf-sin-fold.json` separan el candidato final de las pruebas intermedias.

### Verificación final

Pasaron formato, Clippy con y sin la característica `fuzzing` y avisos como errores, 384 pruebas ordinarias, 10 con pesos locales y dos de red aislada. Las 148 pruebas de biblioteca con `fuzzing` también pasaron. Esta ejecución adicional comparte pruebas con el binario, no es una campaña de fuzzing. La comparación histórica de rendimiento sigue abierta.
