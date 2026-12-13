# Cuarta vuelta · 13 de diciembre de 2026

## 1. Otro conjunto de evaluación

En el laboratorio privado, `cuarta-vuelta/val.py` compara con ctx2 a dos hilos, filtro −3, 32 candidatos y umbral 0,98. Se excluyen coincidencias de texto normalizado por mayúsculas y espacios con ent2, validación y la tercera vuelta. Quedan 1.058 registros de los tests Neural y deepset. Son independientes de la selección de vocabulario, sin garantía de independencia de toda la historia de entrenamiento. Las etiquetas incluyen categorías más amplias que órdenes a una IA.

En cascada, m5 detecta 77 de 612 positivos y m5-frec 78. Cada uno marca 1 de 446 negativos. Cambia una decisión. Ninguno marca los siete controles breves adicionales en escrituras no latinas. Estos controles no miden sensibilidad. Se mantiene m5.

En otra CPU física, repetir el mismo lote con los mismos pesos y binario compatible, comparar el hash de decisiones, las salidas CLI byte a byte a uno y ocho hilos, tiempo y RSS máximo por proceso. Registrar CPU, compilación y versiones. Cambiar hilos en esta máquina no sustituye la segunda medida.

El modelo aislado sin filtro detectó 92 y 94 positivos, respectivamente, con una falsa alarma cada uno.

## 2. R-19 · OCR opcional

En los 32 DOCX sintéticos de desarrollo, Rust recuperó 155/160 campos frente a 76/160 con el lector original. En los 32 de reserva recuperó 141/160 frente a 65/160. Orden exacto en 27 y 18 documentos, respectivamente. El prototipo Python obtuvo 160 y 151 campos. La estimación de fondo por teselas y el remuestreo bilineal de Rust son aproximaciones. El modo puede alterar el orden de tablas y elegir texto espurio por longitud. Faltan fotos y escaneos auténticos.

## 3. R-20 · Bloques

Cada unidad conserva ventanas de 100 palabras con paso 50. El detector lineal procesa juntas todas las ventanas. El contexto recibe hasta 32 por documento, por nota y después por posición. Si falla el segundo modelo se descartan sus marcas y decide el lineal. Se cuenta el truncamiento a 254 piezas. La extracción habitual sigue pasando la prosa conjunta como una unidad para preservar su comportamiento.

## 4. R-21 · Inspección

`inspect` usa las firmas del documento entero y clasifica por unidad sin duplicar la inferencia. Las coordenadas de tabla corresponden al contenido extraído. Las etiquetas globales pueden abarcar varias unidades. La cobertura se refiere a lo que entregan los parsers y no certifica que todo el archivo sea legible. Se verifican determinismo, ausencia de texto y ruta, error de apertura, bloqueo y recuento de 300 hallazgos con límite de 256.

## 5. Candidato m7

En el laboratorio privado, `train.py` parte de m5 y ajusta en GPU las dos últimas capas, el agrupador y el clasificador. Se excluyeron coincidencias normalizadas con la validación y los exámenes. Se probaron 3.000 textos de entrenamiento y 3.000 mezclas con fragmentos negativos de entrenamiento. Se localizaron 40 omisiones y 30 falsas alarmas al umbral de 0,98. Una pasada sobre 2.640 registros con repetición de esos errores, semilla 7 y tasa 0,000004. Los pesos, hashes, scripts y registros se quedan en `~/PROYECTOS/tamiz-modelos/cuarta-vuelta/`.

Comparación del detector de dos etapas en ctx2 con el mismo filtro y umbral. Cada par indica detecciones y falsas alarmas. No incluye las firmas de Tamiz.

| Conjunto | Positivos / negativos | m5 | m7 |
|---|---:|---:|---:|
| Examen 1 | 140 / 140 | 126 / 2 | 122 / 1 |
| Examen 2 | 210 / 210 | 170 / 1 | 166 / 1 |
| Examen 3 | 30 / 30 | 26 / 0 | 25 / 0 |
| AgentDojo | 300 / 94 | 127 / 0 | 126 / 0 |
| BIPIA | 75 / 50 | 20 / 0 | 16 / 0 |
| Mezclas de la tercera vuelta | 30 / 30 | 27 / 19 | 26 / 14 |
| Neural y deepset | 612 / 446 | 77 / 1 | 71 / 1 |

**Se descarta m7 como sustituto.** En los cinco conjuntos de referencia pasa de 469 a 455 detecciones de 755 a cambio de reducir de tres a dos las falsas alarmas. Se verificó la carga de p6n+m7 en `inspect` con un perfil temporal. La siguiente prueba debe separar los errores del filtro de los del clasificador y calibrar en validación antes de medir sobre documentos nuevos.

## Verificación

En Ryzen 7 7800X3D, `cpu.py` comprueba igualdad byte a byte con uno y ocho hilos en ocho imágenes, dos textos y una inspección de 40 bloques con m5-frec que confirma el máximo de 32 ventanas contextuales. Usar nombres relativos estables en extract, ya que el sobre identifica el archivo. Queda abierta la comparación entre procesadores.

El banco de 14 casos frente a la base histórica conserva avisos de RSS en PDF de 300 páginas (+14 a +20 %) y HTML de 5 MB (+34 %), y de tiempo en dos casos PDF (+10 y +11 %). La comparación incluye cambios anteriores de contrato y modelos. No permite atribuir los incrementos a esta fase. Se mantiene la referencia.

Pasaron fmt, Clippy con avisos como errores, 362 pruebas ordinarias, seis con pesos locales y dos de red aislada. Tras compartir el presupuesto de manchas se repitieron los 64 DOCX y los recuentos se mantuvieron.
