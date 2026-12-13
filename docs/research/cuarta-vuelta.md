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
