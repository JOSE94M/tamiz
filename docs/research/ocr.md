# R-13 · OCR embebido: resultado de la prueba

> [Tercera vuelta del 13 de diciembre](tercera-vuelta.md). Este documento conserva las decisiones históricas previas a la integración y sus mediciones.

Fecha: 2026-12-11. **Decisión: viable, con un lector propio en Rust. Aún no está en tamiz**:
faltan las comprobaciones del final y la orden de incorporarlo.

## Qué se ha comparado

Examen: 30 páginas de apuntes en castellano (8507 palabras), limpias a 200 ppp y
estropeadas a propósito (gris, giro de 0,4–0,6°, 75 % de tamaño, desenfoque, ruido, JPEG 55).
La verdad es el texto del propio PDF. No hay escaneados auténticos en la muestra.

| Lector | Palabras, limpias | Palabras, estropeadas | Con tilde o ñ (limpias) | Memoria |
|---|---|---|---|---|
| `ocrs` con sus modelos | 72,4 % | 78,1 % | 0 % | 480–580 MB |
| Detección de `ocrs` + PP-OCRv5 latino | 96,9 % | 93,8 % | 95,7 % | ~225 MB |
| **Propio** | 96,1 % | **97,0 %** | **97,2 %** | **59 MB** |

Además, 142 líneas reales de rúbricas en imagen: 1,25 % de letras erróneas el propio y
1,22 % el latino. Esa verdad se corrigió partiendo de la salida del latino: puede favorecerle.

`ocrs` queda descartado: su alfabeto no tiene tildes ni eñe.

## El lector propio

- Busca líneas por contraste con el fondo local, endereza cada una y la lee con una red
  convolucional de 1 013 705 parámetros (CTC). Para leer, 207 líneas de Rust y una sola dependencia, `image`.
- Entrenado con líneas inventadas: vocabulario en castellano y 133 tipos de letra del equipo,
  10 000 pasos, 30 minutos en una RTX 5060. Los documentos del examen no se usaron para entrenar.
- Pesos: 4 MB. Tiempo: 0,57 s de media por página y 1,7 s la peor, con 2 hilos.
- Determinismo: 20 ejecuciones idénticas, y las 30 páginas iguales compilando con
  `target-cpu=x86-64-v3`. Falta otra CPU física.
- Suavizado de 0,25 antes de leer: corrige la confusión «u»/«v» en letra muy nítida. Elegido con las páginas
  impares; en las pares, 96,9 % limpias y 97,4 % estropeadas. En las rúbricas empeora un poco (1,11 → 1,25 %).

Licencias: el modelo latino es Apache-2.0 y `ocrs`, MIT/Apache-2.0; el propio no incluye nada de ellos.
Antes de publicar los pesos hay que revisar las licencias de los 133 tipos de letra usados.

## Segunda vuelta

1. Entrenar con letra más nítida para no necesitar el suavizado; más pasos y más idiomas.
2. Cinco escaneados auténticos, fotos de móvil y una segunda CPU.
3. Entradas hostiles: imágenes gigantes, miles de líneas, descompresión (error 13).
4. Si todo pasa: `--ocr` explícito, nunca automático; `--ocr-threads` (2 por defecto), tope de
   páginas y salida 10 sin la opción. El texto leído debe pasar por la misma revisión de riesgo.

## Segunda vuelta: lector v2 (2026-12-12)

Cambios (`entrenador2/`, `lector2/`, `pesos2.bin`): una cuarta parte de las líneas se dibuja sin suavizado de bordes,
como un escaneo umbralizado; se añaden palabras de francés, italiano, portugués y alemán, y 14 letras
(ã, õ, ì, ù, ï, ë y mayúsculas). 20 000 pasos, 2 h 10 min en la RTX 5060: la mitad de rápido por paso que antes, sin causa aclarada.

| Examen de 30 páginas | v1, suavizado 0,25 | v1, sin suavizado | v2, sin suavizado | v2, suavizado 0,25 |
|---|---|---|---|---|
| Palabras, limpias | 96,1 % | 93,3 % | 95,3 % | **96,2 %** |
| Palabras, estropeadas | 97,0 % | **97,3 %** | 97,2 % | 96,6 % |
| Con tilde o ñ, limpias | **97,2 %** | 94,7 % | 92,7 % | 94,0 % |
| Rúbricas: letras erróneas | 1,25 % | 1,11 % | **0,94 %** | 1,01 % |

- Sin suavizado, la letra nítida mejora 2 puntos (93,3 → 95,3 %), pero el suavizado aún ayuda.
- **Empeoran las palabras con tilde o ñ** (97,2 → 94,0 %). No es que se coman las tildes (14 de 962 en
  ambas versiones) ni que salgan letras de los idiomas nuevos: la causa está sin aclarar.
- Tiempo igual en las dos (0,99 s de media y 1,7 s la peor, con el equipo ocupado), y salida idéntica en 3 ejecuciones.

**Decisión: se queda la v1.** La v2 solo gana en las rúbricas; pierde donde más importa, en castellano con tildes.

## Segunda vuelta: entradas hostiles (2026-12-12)

Lector de la primera vuelta, sin topes propios, en el mismo equipo:

| Entrada | Resultado |
|---|---|
| PNG con basura tras la cabecera | Se cae al instante (`panic`, salida 101): error de descodificación |
| PNG de 30 000 × 30 000 en blanco (900 MB de píxeles en 0,9 MB), entero o truncado | Se cae al instante (salida 101): lo frena el tope de memoria del crate `image` (`InsufficientMemory`) |
| Línea de 200 000 × 40 píxeles | 0,19 s, 68 MB, sin líneas |
| Ruido blanco y negro de 4000 × 4000 | 1,97 s, 198 MB, 198 «líneas» |
| Página de 2400 × 60 000 con 5000 líneas | **Más de 300 s y 1,15 GB**: cortado por tiempo |

La causa de la lentitud: agrupar letras en líneas compara cada mancha de tinta con todas las líneas abiertas,
y crece al cuadrado.

**Con topes** (prototipo `lector/`, mismo día): error en JSON por stderr y código de salida; 3 si no se puede
descodificar y 13 si se pasa un tope. Las dimensiones se leen de la cabecera antes de descomprimir.

| Entrada | Tope | Resultado |
|---|---|---|
| PNG con basura | — | Salida 3 (`DECODE`), al instante |
| 30 000 × 30 000, entero o truncado | 40 millones de píxeles (A4 a 600 ppp ≈ 35) | Salida 13 (`LIMIT_PIXELS`), al instante |
| 2400 × 60 000 con 5000 líneas | píxeles | Salida 13, al instante |
| 2400 × 16 000 con 1300 líneas | 60 000 manchas de tinta (una página densa tiene unas 15 000) | Salida 13 (`LIMIT_INK`), 1,7 s y 276 MB |
| Ruido de 4000 × 4000 | no lo alcanza | Igual que antes: 2,1 s y 202 MB |

Las 60 páginas del examen dan la misma salida byte a byte que sin topes.
Falta un tope de páginas por documento, que corresponde a tamiz al incorporarlo.

Código, pesos y examen: `~/PROYECTOS/tamiz-modelos/lector` (local, fuera del repositorio).

## Dentro de tamiz (R-13, 2026-12-12)

`extract --ocr` con el lector v1 y los topes de arriba; el de páginas es `--ocr-max-images` (20 por archivo).

**Calibración del filtro** con los 30 PDF del máster que tienen imágenes sin leer (442 líneas distintas, puntuadas a mano):
con el corte del prototipo (confianza > 0,6), las portadas fotográficas daban basura como `\ A e / " p N N / o yo Z (`
y un dibujo de fórmulas daba `+b a+b a+b / / % N / %`. Por encima de 0,9 apenas queda basura, y las rúbricas,
diagramas y lemas se conservan. Las líneas que sobrevivían sin ser texto eran todas símbolos sueltos: se descartan
también las líneas sin una palabra de 3 letras ni un número de 2 cifras. Resultado: lemas de portada («Universidad
Europea Ve más allá»), una rúbrica completa y dos diagramas legibles; ninguna línea de basura.

**Coste real** (este equipo, 2 hilos): un tema con portada y contraportada pasa de 0,06 s a 1,4 s (80 MB) y otro de
0,10 s a 2,7 s (134 MB): las portadas fotográficas son lo más caro. Por eso nunca va por defecto.
