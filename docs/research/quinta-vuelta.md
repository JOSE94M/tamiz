# Quinta vuelta · 13 de diciembre de 2026

## 1. R-22 · Selección contextual

Se conserva p6n. En los cinco exámenes de la [tercera vuelta](tercera-vuelta.md), admitir ventanas con nota desde −5 en vez de −3 permitió a m5 recuperar 30 positivos adicionales a costa de una falsa alarma más y 330 ventanas más. El perfil ampliado es opcional con `inspect --deep`. Mantiene la ordenación, el límite de 32, el umbral contextual 0,98 y el de la pista lineal 0,5. El informe indica el filtro aplicado. Las medidas del laboratorio son por texto y no predicen la eficacia en documentos con muchos bloques. La prueba en otro procesador queda aplazada.

## 2. m8 · Diagnóstico separado

El laboratorio privado `~/PROYECTOS/tamiz-modelos/quinta-vuelta` conserva el entrenamiento y el perfil de prueba. A partir de m5 se ajustaron la última capa del codificador, el agrupador y el clasificador, semilla 8, una pasada, tasa 0,000003 y doble peso de positivos. Se excluyeron coincidencias normalizadas con los exámenes y la validación. Se generaron mezclas solo con textos de entrenamiento. De 6.764 ejemplos, p6n dejó pasar 2.601 y excluyó tres positivos. Se reforzaron los 50 falsos negativos y una falsa alarma que cometió el clasificador entre los admitidos. Total de 1.953 ejemplos con repeticiones.

Se mantuvo 0,98 para comparar. Sobre 397 textos admitidos de validación (258 positivos), ambos modelos omitieron seis positivos y dieron cero falsas alarmas. No se optimizó el umbral sobre los exámenes. Una llamada CLI con el perfil m8 verificó la carga y marcó el control positivo en 0,91 s y 1.273.736 KiB de RSS máxima, incluyendo el arranque.

Los cinco exámenes suman 755 positivos y 524 negativos. La comparación usa las mismas ventanas y ordenación en ctx2, sin firmas. Ningún texto llegó a 32 ventanas. La pérdida del filtro cuenta positivos que sí detectaría el modelo con todas las ventanas. El resto de omisiones corresponde al clasificador con esta segmentación.

| Modelo | Filtro | Ventanas | Aciertos positivos | Falsas alarmas | Perdidos por filtro | Omitidos por clasificador |
|---|---|---:|---:|---:|---:|---:|
| m5 | −3 | 840 | 469 | 3 | 33 | 253 |
| m5 | −5 | 1.170 | 499 | 4 | 3 | 253 |
| m5 | Todos | 1.302 | 502 | 4 | 0 | 253 |
| m8 | −3 | 840 | 470 | 4 | 34 | 251 |
| m8 | −5 | 1.170 | 500 | 5 | 4 | 251 |
| m8 | Todos | 1.302 | 504 | 5 | 0 | 251 |

Se conserva m5. En ambos perfiles m8 recupera un caso de AgentDojo y añade una falsa alarma en el examen 1. No cumple el objetivo de aumentar detecciones sin añadir falsas alarmas. No se consideran estos exámenes repetidos una reserva ciega.

## 3. R-23 · OCR en imágenes reales

Se usaron seis páginas españolas del siglo XIX de [Moreno GroundTruth](https://github.com/DesenrollandoElCordel/Moreno-OCR-files/tree/3509f3e342a8a8fcc137b80ec031da275d3c1e28/Moreno-GroundTruth), de Desenrollando el Cordel, y tres fotos de recibos indonesios de [CORD v2](https://huggingface.co/datasets/naver-clova-ix/cord-v2), de NAVER CLOVA. Los originales de prueba, la atribución, el manifiesto y los hashes están en la carpeta privada `quinta-vuelta/ocr-real`. Las imágenes se insertaron en DOCX sin reescalar. Esta prueba evalúa el lector, no la detección de imágenes en PDF.

Se aplica NFKC, se ignoran diferencias de caja y se unifican espacios. CER y WER miden la distancia de edición relativa en caracteres y palabras, incluido el orden. Para CORD las referencias son parciales, por lo que solo se cuentan coincidencias de palabras con multiplicidad sin exigir orden. La primera evaluación automática dejó sin texto una página y los tres recibos que sí leía el modo original. R-23 conserva la lectura original si la corrección falla o no aporta texto. No se repone el presupuesto entre intentos. La nueva medición sobre la misma muestra es una prueba de regresión.

| Muestra | Lector original | Automático anterior | Automático R-23 |
|---|---:|---:|---:|
| Moreno, páginas con texto | 6/6 | 5/6 | 6/6 |
| Moreno, palabras coincidentes de 1.753 | 1.349 | 991 | 1.304 |
| Moreno, CER | 69,30 % | 74,47 % | 68,75 % |
| Moreno, WER | 90,19 % | 91,56 % | 89,56 % |
| CORD, recibos con texto | 3/3 | 0/3 | 3/3 |
| CORD, palabras coincidentes de 51 | 6 | 0 | 6 |

Se recuperan los cuatro vacíos, pero la precisión en recibos es baja y el orden de lectura de páginas complejas sigue pendiente. Una primera variante elegía por longitud entre el original y la corrección. Perdió tres campos sintéticos de reserva y se descartó. Mantener el modo opcional. Faltan facturas españolas modernas y contratos comerciales con referencia y permiso suficiente.

## 4. R-24 · Memoria

El recorrido de firmas conservaba el texto concatenado, su forma canónica y la copia en minúsculas durante la inferencia. Ahora se liberan antes de construir la prosa. Al crear ventanas se retienen como máximo cien referencias a palabras a la vez. La tabla de marcas de p6n pasa de 32 a 16 bits por posición y se limpia antes de reutilizar una marca. La prueba atraviesa el límite de 65.535 ventanas.

Mediana del pico de RSS en KiB, tres ejecuciones alternas por binario de release, mismo corpus, sin modelos externos. Comparación de la variante final de R-23 frente a los tres cambios juntos en R-24. Se comprueba SHA-256 de stdout en todas las ejecuciones.

| Caso | Antes | Después | Variación |
|---|---:|---:|---:|
| PDF de 300 páginas, probe | 29.932 | 28.272 | −5,5 % |
| PDF de 300 páginas, extract | 29.756 | 29.260 | −1,7 % |
| HTML de 5 MB | 63.288 | 52.960 | −16,3 % |

Los bytes coinciden. El ahorro conjunto se observa sobre todo en HTML. La pequeña diferencia de extracción PDF puede incluir ruido. No se asigna un porcentaje individual a cada cambio ni se atribuye toda la diferencia histórica a este código. Se conserva la base histórica.

## 5. R-25 · Informe de inspección y lotes

La CLI procesa hasta 32 entradas literales con presupuesto por archivo y plazo de lote. El HTML en castellano se genera desde los mismos resultados que el JSON, sin insertar rutas, fragmentos ni nombres configurables de modelos. Las políticas v1 son perfiles fijos, descritos en el [contrato](../../README.md#inspección-local). El bloqueo tiene precedencia en el código de salida. Los errores parciales siguen visibles. El recuento de revisión excluye los bloqueos.

En la primera implementación, con 32 entradas y 64 MiB quedaban temporizadores dormidos y el proceso terminaba con error interno. Un único temporizador reiniciable por lote corrigió el caso. Se verificaron orden, repeticiones, límites, entradas mixtas con error, bloqueo, conflicto de opciones, cobertura parcial y privacidad. El informe se comprobó en navegador sin red a 390 y 1440 píxeles de ancho.

La repetición de R-23 con el ajuste definitivo mantiene los 155/160 y 141/160 campos sintéticos y los 27/32 y 18/32 documentos en orden exacto. Los nueve casos reales produjeron texto. Ni la lectura de recibos ni la detección de amenazas justifican decisiones autónomas en pagos.

## Comprobaciones y límites

Pasaron formato, Clippy con avisos como errores, 373 pruebas ordinarias, seis con modelos locales y dos de red aislada. Tras ajustar el espaciado móvil se repitieron las once pruebas de inspección y Clippy.

El banco de 14 casos completó cinco repeticiones por caso. El comparador histórico salió con código 1. Mantiene seis avisos frente a la base antigua, con tiempos mínimos en tres variantes de PDF entre un 10 y un 11 % mayores, RSS máxima entre un 11 y un 13 % mayor en dos variantes PDF y un 12 % más de RSS en HTML. También cambian las salidas en los 14 casos frente al contrato antiguo. La comparación intercalada de R-24 aísla los cambios de memoria en tres casos. No se ha actualizado la base.
