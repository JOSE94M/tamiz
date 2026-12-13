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
