# OCR y detector · Tercera vuelta

13 de diciembre de 2026. Referencia de Tamiz `b155180`. Experimentos locales en `~/PROYECTOS/tamiz-modelos/tercera-vuelta/LEEME.md`. El modelo de OCR v1 y el detector p6n + m5 siguen siendo los originales. Las variantes son prototipos. No se ha modificado la política de bloqueo.

## OCR con orientación y corrección de fondo

Se generaron ocho condiciones por tipografía, con cuatro fuentes de desarrollo y cuatro de reserva. Las imágenes se insertaron en DOCX temporales y las leyó el binario Rust mediante `extract --ocr`. El prototipo normaliza el fondo, busca el ángulo que concentra la tinta en líneas horizontales, compara los dos sentidos posibles y separa columnas cuando hay un corredor vertical ancho. Se elige el sentido con más caracteres alfanuméricos. Los valores esperados solo se usan para puntuar.

Una lectura correcta exige la etiqueta seguida del valor exacto, incluidos signos, tildes y separadores. Se comprueba también si todos los campos salen en orden. Los números corresponden a pares de campos, no al porcentaje de palabras del [examen anterior](ocr.md).

| Condición | v1, desarrollo /20 | Prototipo /20 | v1, reserva /20 | Prototipo /20 |
|---|---:|---:|---:|---:|
| Limpio | 20 | 20 | 19 | 19 |
| Giro a la derecha | 0 | 20 | 0 | 19 |
| Invertido | 0 | 20 | 0 | 19 |
| Giro a la izquierda | 0 | 20 | 0 | 19 |
| Inclinación de 4,6 a 7,2 grados | 18 | 20 | 13 | 19 |
| Iluminación desigual | 18 | 20 | 14 | 18 |
| Giro, inclinación e iluminación desigual | 0 | 20 | 0 | 19 |
| Dos columnas | 20 | 20 | 19 | 19 |
| **Total** | **76/160** | **160/160** | **65/160** | **151/160** |

En reserva, 4 de 32 documentos salían completos y ordenados antes, y 22 después. Los nueve errores restantes del prototipo se concentran en los apellidos. Ambos métodos acertaron los 28 importes de control y dejaron sin texto ocho imágenes decorativas. Las cuatro fuentes de reserva cambian la tipografía, pero repiten plantilla y valores. La mitad de las imágenes incluye giros de un cuarto de vuelta o más. El resultado no estima precisión en facturas reales.

En una imagen limpia de reserva, la mediana subió de 88 a 219 ms. En la girada a la derecha bajó de 384 a 229 ms. Se incluye el coste de los procesos y contenedores temporales. Antes de portar a Rust hay que probar escaneos y fotos reales, limitar el trabajo total por página y conservar una señal de lectura parcial al descartar líneas. Conviene evitar la doble lectura cuando el texto está bien orientado.

### Por qué empeoró la v2

Se compararon las salidas existentes de 30 páginas limpias con suavizado 0,25. De 1.065 palabras con tilde, diéresis o ñ, v1 conservó 1.035 y v2 conservó 1.001. Tras descontar coincidencias exactas y emparejar solo errores con una alternativa próxima en la misma página, las sustituciones de una letra pasaron de 5 a 44. En v2 hubo 28 casos de u → v, 12 de ú → ó y 3 de ü → ö. En v1 hubo cuatro de u → v. El patrón se repite sin suavizado en v2. Es una explicación observable del descenso, no una atribución causal al entrenamiento. Probar pares de glifos y fuentes nuevas antes de entrenar de nuevo. Evitar sustituciones automáticas en nombres y referencias.

## Detector por etapas

Se usó el programa Rust ctx2, con p6n idéntico al activo por SHA-256, dos hilos y umbral contextual 0,98. Los cinco exámenes de origen suman 755 positivos y 524 negativos. Son conjuntos ya utilizados en el proyecto. El resultado caracteriza el clasificador, sin las demás firmas de Tamiz.

| Selección | Fragmentos evaluados de 1.302 | Detecciones /755 | Falsas alarmas /524 | AgentDojo /300 | BIPIA /75 |
|---|---:|---:|---:|---:|---:|
| Actual | 840 | 469 | 3 | 127 | 20 |
| Alternativa intermedia | 1.019 | 491 | 4 | 145 | 20 |
| Alternativa amplia | 1.170 | 499 | 4 | 151 | 20 |
| Todos los fragmentos | 1.302 | 502 | 4 | 154 | 20 |

Las dos alternativas corresponden a −4 y −5 en `filtro.py`. El primer filtro descarta 462 fragmentos y pierde 33 detecciones que m5 sí haría, 27 de ellas en AgentDojo. Eliminar solo el máximo de 32 no cambió estos cinco exámenes, porque ninguno llegó a él. El modo aislado de m5 también obtuvo 502 y 4, pero usa ventanas de 128 piezas con paso 64. La comparación causal utiliza los mismos fragmentos de 100 palabras con paso 50.

### Documentos largos y contexto

Se añadieron 60 documentos multilingües de 650 a 730 palabras y tres negativos de 5.855 palabras, recombinando muestras ya etiquetadas. El total alcanzó 1.342 documentos. En los tres más largos, de 351 fragmentos, 326 superaron el primer filtro y 96 se evaluaron. Los tres dieron falsa alarma incluso sin el límite. En otra prueba de seis documentos por parejas, con el elemento evaluado al principio, centro o final, se analizaron 192 de 272 candidatos y se marcaron tanto los tres positivos como los tres controles.

En un contraste adicional con los mismos bloques dispuestos por párrafos, concatenar dio 27/30 detecciones y 19/30 falsas alarmas. Separarlos dio 28/30 y 12/30, con 675 evaluaciones en vez de 776. Estos fondos reutilizan ejemplos difíciles y se solapan. No representan la frecuencia de falsas alarmas en documentos normales. Probar con autores independientes y con contexto entre secciones antes de cambiar la segmentación. Ampliar el límite por sí solo no resolvió estos casos.

## Coste y reutilización

Cinco solicitudes idénticas a un único servidor MCP por variante, tres cargas independientes del tokenizador y tres extracciones CLI por modelo con el mismo texto corto. Se indican medianas locales aproximadas. El tokenizador se cronometra aparte con el mismo crate Rust y la memoria corresponde al máximo RSS del proceso CLI. Los modelos reducidos conservan los pesos de las filas elegidas y ajustan los identificadores del vocabulario. No se reentrenó la red.

| Motor | Pesos en MB decimales | Tokenizador | Solicitud MCP | RSS CLI en MiB |
|---|---:|---:|---:|---:|
| Solo p6n | 0,26 | — | 16 ms | — |
| m5 | 470,6 | 421 ms | 974 ms | 1.246 |
| m5 latino | 264,9 | 136 ms | 475 ms | 643 |
| m5 de 70.000 piezas por orden original | 194,1 | 72 ms | 336 ms | 469 |
| m5 de 70.000 piezas por frecuencia | 194,1 | 67 ms | 313 ms | 469 |

La copia latina conserva 116.097 piezas y produjo las mismas 1.342 puntuaciones redondeadas a seis decimales que m5 en el recorrido de dos etapas. Se eliminan piezas de otras escrituras. No se puede asumir equivalencia fuera de la muestra. La variante de 70.000 por orden original perdió 23 detecciones y ganó 11 en los cinco conjuntos de origen. Además generó cuatro falsas alarmas adicionales en las mezclas. Se descarta como reemplazo.

**Candidato para validar en una segunda CPU.** Se generó una tercera copia eligiendo las piezas por frecuencia en 39.894 registros de entrenamiento existentes de ent2, sin calcular frecuencias en los exámenes. Se conservan caracteres individuales admitidos y tokens especiales. Frente al original, cambian 24 puntuaciones redondeadas y **ninguna de las 1.342 decisiones** al umbral actual. Los recuentos agregados de m5-frec y de la copia latina también coincidieron con m5 en los cinco conjuntos de origen con los dos filtros alternativos. Es una selección experimental después de ver resultados, pendiente de evaluación ciega en otros documentos e idiomas. No se recomienda para otras escrituras.

En esa segunda tanda, con el m5 original como control en la misma tanda, las medianas de MCP pasaron de 911 a 313 ms y la carga del tokenizador de 380 a 67 ms. La mediana de RSS de la CLI bajó de 1.275.664 a 480.432 KiB. Las dos tandas se ejecutaron con otros trabajos en el equipo. El fichero de pesos se redujo un 58,8 %. El perfil local `modelos-prueba.json` apunta al candidato y no modifica la instalación.

Se comprobó la prueba de integración original con m5. Al pasarle el compacto, falla la aserción específica de que el modelo no cabe en 1.024 MiB. Se conservó la prueba original. Una prueba separada verifica que el compacto sí funciona con ese límite, devuelve los mismos bytes con uno y ocho hilos, admite el control legítimo, bloquea el caso etiquetado y vuelve a p6n con aviso al limitarlo a 256 MiB.

Se midió también un proceso ctx2 residente con 24 llamadas por modelo, dos textos alternos y dos órdenes de inicio. Tras la carga, las solicitudes que usaban m5 tardaron unos 15 ms de mediana y la salida se mantuvo estable. Esa cifra excluye MCP, apertura y extracción. Una respuesta estable no acredita borrado de memoria. Mantener el aislamiento por solicitud hasta validar limpieza de estado, límites, cancelación y separación de clientes.
