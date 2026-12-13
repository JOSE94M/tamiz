# Sexta vuelta · Precisión de OCR y detector

Base local `1e13409` de la [PR #25](https://github.com/JOSE94M/tamiz/pull/25). Los bancos, scripts, hashes y transcripciones se conservan en el laboratorio privado `~/PROYECTOS/tamiz-modelos/sexta-vuelta`. No se modifica la instalación ni se distribuyen pesos. Sol ligero preparó los datos y ejecutó las comparaciones de laboratorio. La sesión principal diseñó los cambios, integró el código y ejecutó las pruebas de Rust.

## R-26 · Orden de lectura y contraste

### Seis páginas históricas

Las 382 líneas de la referencia TXT coinciden con la secuencia de regiones y líneas PAGE XML de [Moreno GroundTruth](https://github.com/DesenrollandoElCordel/Moreno-OCR-files/tree/3509f3e342a8a8fcc137b80ec031da275d3c1e28/Moreno-GroundTruth). Las seis páginas contienen dos columnas. Los títulos, ilustraciones y manchas interrumpen el espacio en blanco que buscaba el modo automático. La ordenación por altura intercalaba ambas columnas.

En `--ocr-auto`, R-26 busca separaciones del 40 al 60 % del ancho sobre las líneas aceptadas. Las líneas que atraviesan la separación delimitan secciones. Se requieren cinco líneas anchas con varias palabras alfabéticas por lado y al menos cuatro alternancias. Se conserva el orden vertical dentro de cada columna. Es una heurística para prosa. Una tabla con descripciones a ambos lados todavía puede confundirse con columnas.

| Modo | Error por carácter (CER) | Error por palabra (WER) | Coincidencias sin orden / 1.753 |
|---|---:|---:|---:|
| Original | 69,30 % | 90,19 % | 1.349 |
| Automático anterior | 68,75 % | 89,56 % | 1.304 |
| Automático R-26 | 15,03 % | 31,89 % | 1.304 |

Se reducen los errores de secuencia. El número de palabras reconocidas por el modo automático no cambia. Es una prueba de regresión sobre los mismos impresos que motivaron el cambio. Los bancos sintéticos conservan 155 y 141 campos correctos de 160 y 27 y 18 documentos en orden exacto de 32, respectivamente. El caso real más lento tardó 13,3 s.

### Fotografías de recibos

Se eligió el estiramiento global de contraste al 1 % en tres fotos de desarrollo de [CORD v2](https://huggingface.co/datasets/naver-clova-ix/cord-v2), de NAVER CLOVA. Se fijó antes de abrir los resultados de otras nueve fotos de la misma procedencia. El modo opcional `--ocr --ocr-photo` usa las filas originales, sin giro ni reescalado. Si la primera lectura no devuelve líneas, prueba la imagen original con el presupuesto restante.

| Muestra | Palabras anotadas | Original | Foto R-26 | Imágenes con texto, antes y después |
|---|---:|---:|---:|---:|
| Desarrollo | 51 | 6 | 13 | 3 → 3 |
| Reserva | 190 | 54 | 74 | 7 → 8 |

El binario Rust reproduce los recuentos por foto del prototipo y dio bytes idénticos a uno y ocho hilos en el control. En reserva suben las coincidencias en tres recibos, se mantienen en cinco y bajan en uno. Un solo caso aporta 17 de las 20 palabras netas adicionales. Las anotaciones son parciales, por lo que 74/190 expresa recuperación de palabras, no precisión ni exactitud de importes. La muestra no incluye contratos comerciales ni facturas españolas modernas. No usar para autorizar pagos.
