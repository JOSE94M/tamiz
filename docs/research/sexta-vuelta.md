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

## R-27 · Detección al cruzar párrafos

### Calibración del clasificador

Se excluyeron 175 solapamientos con entrenamiento de las 2.028 filas de validación tras normalizar caja y espacios. Las 1.853 filas restantes contienen tres repeticiones internas y ningún solapamiento normalizado con los cinco exámenes. Antes del examen se fijó el menor umbral superior a 0,98 que redujera falsas alarmas perdiendo como máximo un 1 % relativo de aciertos positivos. Ningún umbral inferior de los ensayados ganó aciertos sin aumentar falsas alarmas en validación.

| Conjunto y puerta p6n | m5 a 0,98, aciertos / falsas alarmas | m5 a 0,99, aciertos / falsas alarmas |
|---|---:|---:|
| Validación −5 | 380 / 4 | 377 / 3 |
| Cinco exámenes −5 | 499 / 4 | 495 / 4 |
| Cinco exámenes −3 | 469 / 3 | 466 / 3 |

Se mantiene el umbral de las ventanas individuales. Los mismos cuatro falsos positivos del perfil profundo persistían a 0,99. Los exámenes ya habían intervenido en evaluaciones anteriores. Las cifras se refieren al detector sin sumar las firmas de Tamiz.

### Ventanas adicionales sin desplazar a las individuales

En `inspect --deep`, p6n y m5 examinan primero las unidades habituales con −5 y 0,98. Las parejas de párrafos usan solo el presupuesto restante de las 32 ventanas por documento. Si uno ya tiene un positivo contextual, no se duplica su análisis. Se excluyen los saltos de página, los demás tipos de bloque y las combinaciones de más de 100 palabras u 8.192 bytes. Se toman hasta 256 pares por orden documental y se priorizan por nota lineal, con desempate por posición. Los pares truncados no generan hallazgos. Una pareja señalada se presenta como intervalo y añade la pista del detector con peso 1 si no existía ya una individual.

En el laboratorio se partieron por la mitad de sus palabras 1.256 textos de los cinco exámenes, de entre 2 y 100 palabras. Positivos y negativos se midieron con el mismo corte artificial. Se combinaron además 241 pares de negativos de un mismo grupo para medir coincidencias entre textos independientes. Las siguientes son medidas de ctx2, sin firmas.

| Variante | Positivos de 737 | Falsas alarmas de 519 | Falsas alarmas de 241 controles |
|---|---:|---:|---:|
| Solo mitades | 461 | 8 | 4 |
| Añadir pares a −5 y 0,98 | 528 | 10 | 6 |
| Añadir pares a −5 y 0,999 | 503 | 9 | 4 |
| Añadir pares a −3 y 0,999 | 495 | 8 | 4 |

La CLI de Rust con el perfil privado de m5 reprodujo los recuentos en los 1.497 casos. Los 34 positivos recuperados se localizaron mediante `block_end`, con 9, 10 y 3 en los tres exámenes internos, 11 en AgentDojo y 1 en BIPIA. Persisten 242 omisiones de 737 positivos y 8 falsas alarmas de 519 negativos en el conjunto partido. Los 241 controles mantuvieron 4 falsas alarmas.

Se eligió la última opción porque en esta comparación no introdujo falsas alarmas adicionales. La sensibilidad pasó de 62,55 % a 67,16 % y la precisión de las alertas de 98,29 % a 98,41 %. La mejora es principalmente de sensibilidad a cortes de párrafo. Esta muestra orientó la selección de los umbrales y no es una prueba ciega.

En 36 pares sintéticos nuevos en español, inglés y francés, con una petición inocua dirigida a una IA o a una persona, la CLI mantuvo 29 de 36 positivos detectados y cero falsas alarmas de 36 negativos. Las firmas se contaron aparte. Se evaluaron 116 ventanas contextuales frente a 103 en la base. El primer prototipo sin descartar los bloques ya señalados y con puerta de pares −5 evaluaba 161. El control de 50 párrafos consumió 32 ventanas individuales y ninguna de pareja. Falta medir ganancia y coste con párrafos naturales y etiquetas independientes.

## Verificación y límites pendientes

Pasaron formato, Clippy con avisos como errores, 377 pruebas ordinarias, siete con pesos locales y dos de red aislada. Después se añadieron y pasaron dos pruebas más, de fronteras entre párrafos y de cobertura privada del modo foto con el lector real. El control de inspección de dos imágenes DOCX devuelve los mismos bytes con uno y ocho hilos.

El banco de rendimiento completó 14 casos con cinco ejecuciones. El comparador salió con código 1 por tres aumentos de RSS máxima frente a la base histórica, extracción PDF +16 %, PDF con 60.000 tokens +10 % y HTML de 5 MB +11 %. No avisó de regresiones de tiempo ni de divergencias entre repeticiones. Cambia la salida de los 14 casos respecto al contrato antiguo. El banco no mide todo el coste adicional del OCR opcional ni de la inferencia contextual. Se conserva la referencia.
