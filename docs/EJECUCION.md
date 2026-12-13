# Tamiz · Reparto por modelo y guía de ejecución

Punto de partida: [cuarta vuelta](research/cuarta-vuelta.md), [dirección del proyecto](DIRECCION.md) y [roadmap](ROADMAP.md). R-19 a R-21 ya aportan OCR opcional, detección por bloques e inspección local. Se conserva m5 como referencia. Consultar el progreso en [TODO](TODO.md). Los criterios siguientes son propuestas de aceptación. La prueba en otra CPU física queda aplazada.

## Reparto y orden

El agente principal fija el alcance, los conjuntos de evaluación y los criterios antes de experimentar. Decide la aceptación, integra los cambios y comprueba el contrato. Cada encargo lleva objetivo, base Git, rutas de lectura y escritura, comando de comprobación y entregable. El responsable de cada historia sigue el protocolo de `ROADMAP.md`.

- **GPT-6.2 Sol ligero (`gpt-6.2-sol low`)** es obligatorio para encargos de descarga y datos triviales. Es también la primera elección para inventarios, deduplicación, preparación de manifiestos, ejecuciones repetitivas, comprobaciones mecánicas y lectura de resultados de fmt, Clippy, tests y benchmarks. Si Sol ligero no está disponible, los encargos de descarga o datos triviales quedan pendientes de esa sesión. Registrar cualquier sustitución para las demás comprobaciones.
- **GPT-6.3 Astra medio** se reserva para diseñar experimentos, interpretar errores de clasificación, decidir interfaces y políticas, diagnosticar asignaciones difíciles e integrar cambios con impacto transversal. Comprobar la disponibilidad al abrir cada encargo. En Claude, las preferencias son Sonnet 5.5 para trabajo habitual y Opus 5.5 para decisiones excepcionales, sujetas a disponibilidad. Estas preferencias no cambian el requisito de Sol ligero.
- Usar `tamiz-verificador` para comprobar una historia cuando esté disponible. Delegar las pruebas defensivas previstas por el protocolo en `tamiz-adversario` dentro del alcance autorizado. Revisar los cambios y la evidencia en el hilo principal.
- Ejecutar en el orden 1 a 5. Se puede preparar material antes, manteniendo las decisiones y las mediciones de cada fase en orden.

## 1. Mejorar la primera etapa p6n

**Entradas.** Perfil vigente p6n+m5, documentación de [detección](research/inyecciones.md), corpus del laboratorio, `src/detector.rs` y `assets/detector/p6n.bin`. Fijar primero las particiones, los hashes y el perfil de referencia. La cuarta vuelta usó filtro −3, 32 candidatos y umbral contextual 0,98 para su comparación.

**Trabajo.** Instrumentar la evaluación local por documento con recuentos de ventanas, admisión, posición en la selección y truncamiento. Separar ausencia de ventana útil, rechazo por umbral y exclusión por el máximo de candidatos. Contrastar el resultado de m5 con la selección normal y en una evaluación aislada del filtro. Medir en validación el efecto de ajustes del filtro o de candidatos sobre positivos recuperados, falsas alarmas, número de ventanas remitidas, tiempo y RSS. Mantener aparte el resultado de las firmas del canal normal.

**Delegación.** Sol prepara manifiestos, comprueba duplicados y ejecuta la matriz. Astra interpreta dónde se pierden detecciones y decide si basta calibrar el filtro o merece la pena preparar un candidato para p6n.

**Aceptación y relevo.** Entregar una tabla por conjunto con referencia y candidato, desglose de pérdidas, coste y decisión. Pactar en validación los mínimos de recuperación y los máximos de falsas alarmas y coste antes de abrir la reserva. Conservar p6n si no aparece una mejora que cumpla esos límites. Al retomar, empezar por congelar la referencia y producir el primer desglose con p6n+m5.

## 2. Evaluar un candidato m8

**Entradas.** Referencia m5, evidencias de m7 en la [cuarta vuelta](research/cuarta-vuelta.md), particiones fijadas y diagnóstico de la etapa 1. Los pesos, scripts y registros del entrenamiento permanecen en el laboratorio privado.

**Trabajo.** Mantener tres grupos de errores con sus recuentos: pérdidas antes de llegar al clasificador, omisiones del clasificador entre las ventanas admitidas y falsas alarmas tras clasificar. Las pérdidas de la primera etapa sirven para diagnosticar p6n. Preparar el entrenamiento con errores de clasificación extraídos solo de entrenamiento, deduplicar respecto a validación y reserva, y documentar procedencia, versión, semilla y hashes. Calibrar en validación antes de medir sobre documentos nuevos. Comparar p6n+m5 y p6n+m8 con idéntica selección de ventanas y, si se acepta un reemplazo de p6n, medir por separado las combinaciones con el nuevo filtro. Reportar firmas por separado.

**Delegación.** Sol verifica manifiestos, prepara tablas y reproduce corridas con el alcance autorizado. Astra decide qué errores representan el objetivo, cómo equilibrarlos y si el candidato debe adoptarse.

**Aceptación y relevo.** Entregar métricas por conjunto y documentos, cambios de decisión agregados y coste de carga e inferencia. Pactar antes de medir en reserva la mejora requerida y el margen admisible de falsas alarmas y recursos. Mantener m5 si el candidato no supera dichos criterios. Al retomar, reproducir m5 con la matriz de admisión y clasificación antes de entrenar.

## 3. Probar OCR en originales auténticos

**Entradas.** `src/ocr/`, pruebas OCR, los 64 DOCX sintéticos ya medidos y una colección auténtica de facturas, contratos y fotos o escaneos. Priorizar originales públicos con permiso adecuado o documentos aportados expresamente con autorización. Incluir varios grados de desenfoque, perspectiva, iluminación y complejidad de tablas en cada partición en la medida que permita el corpus.

**Trabajo.** Preparar una transcripción de referencia local con campos, bloques y orden de lectura esperados. Separar desarrollo de reserva por documento y origen, incluidas capturas distintas del mismo original. Comparar OCR opcional con el lector original con idéntica entrada y presupuesto. Medir campos correctos, texto espurio, integridad de tablas, orden, avisos, CPU y RSS por clase. Corregir individualmente los defectos reproducibles y conservar regresiones sintéticas que representen sus propiedades.

**Delegación.** Sol descarga únicamente fuentes públicas autorizadas, inventaría metadatos y ejecuta la matriz sobre el corpus permitido. La persona autorizada para acceder a los originales privados prepara o comprueba su transcripción en local. Astra decide qué defectos justifican cambios del OCR y revisa sus efectos sobre el orden y las tablas.

**Aceptación y relevo.** Entregar tamaños por clase, métricas frente al lector original, defectos observados y pruebas con los límites vigentes. Abrir la reserva una vez fijados criterios por clase y costes aceptables. Al retomar, verificar permiso y procedencia de cada entrada y cerrar el manifiesto antes de medir. Si falta alguna clase, reflejar el hueco en la evaluación.

## 4. Atribuir y corregir las regresiones de memoria en PDF y HTML

**Entradas.** `scripts/bench.py`, `scripts/bench_corpus.py`, `docs/bench-base.json` y los casos PDF de 300 páginas y HTML de 5 MB. La cuarta vuelta recoge +14 a +20 % y +34 % de RSS respectivamente frente a una base histórica. La comparación agrega varios cambios y deja abierta su atribución.

**Trabajo.** Reproducir ambos casos y controles pequeños en el mismo equipo, con artefactos comparables de release, perfiles y configuración registrados. Ejecutar varias repeticiones, conservar duración y RSS máximo por proceso, y comparar medianas y dispersión. Acotar el primer cambio que explica cada incremento con puntos Git comparables. Medir el flujo habitual y aislar las fases candidatas con evidencia de asignaciones o medidas controladas. Antes y después de cada arreglo, comparar salidas, avisos y comportamiento de error 13 y 14 donde corresponda.

**Delegación.** Sol ejecuta la matriz, documenta las condiciones y comprueba los resultados. Astra atribuye el coste y decide el parche mínimo según el origen, con revisión de límites y semántica.

**Aceptación y relevo.** Entregar causa y evidencia por formato, medida del arreglo frente a una base contemporánea y comparación con el banco completo. Mantener la referencia histórica mientras se hace el diagnóstico. Al retomar, capturar primero los dos casos y sus controles y registrar qué revisiones son realmente comparables.

## 5. Convertir `inspect` en un producto local

**Entradas.** `src/inspect.rs`, `tests/inspect.rs`, contrato en `README.md` y `tamiz schema`, y hallazgos de R-21. Las coordenadas describen unidades extraídas y la cobertura depende de los parsers. El informe actual omite texto y ruta.

**Trabajo.** Definir tres entregas acotadas con aceptación independiente.

1. Un informe visual local generado a partir del mismo esquema de inspección, con resumen, hallazgos por unidad y aviso explícito de cobertura y truncamiento. Si se usa HTML, escapar todos los campos, mantener los recursos en local y usar datos ya estructurados. Toda muestra opcional de contenido o ruta requiere diseño y aprobación del contrato.
2. Inspección secuencial por lotes con orden estable, límites por archivo y total definidos, recuentos y errores por entrada, y semántica documentada de fallos parciales. Definir qué identificador puede quedar en el informe y cómo se interpretan los códigos de salida con resultados mixtos.
3. Políticas locales declarativas y versionadas que decidan advertir o bloquear sobre los hallazgos existentes. Definir precedencia, validación de configuración, comportamiento con cobertura parcial y fallo de modelo, y evidencia legible de la decisión. Evitar reglas ejecutables y mantener los criterios reproducibles.

**Delegación.** Sol inventaría entradas, prepara ejemplos de informe con datos ficticios y verifica esquemas y salidas doradas. Astra decide el contrato, el tratamiento de datos y la interacción entre bloqueo, lotes y errores parciales. Revisión independiente de privacidad, límites y renderizado local conforme a las reglas de la historia.

**Aceptación y relevo.** Probar informes en casos limpio, con hallazgos, truncado y con fallo de parser o modelo. Un lote con fallos parciales debe producir el informe y el código definidos, con el mismo orden y bytes al repetirlo en igualdad de condiciones. Una política inválida debe fallar con diagnóstico estructurado. Verificar los invariantes de stdout, stderr, ausencia de datos sensibles por defecto y límites. Al retomar, revisar la salida actual y escribir los ejemplos de contrato antes de implementar cada entrega.

## Datos y entrega de resultados

Conservar localmente corpus, pesos, textos de detección, originales de OCR y transcripciones privadas. Usar cuentas y fuentes autorizadas en descargas externas de trabajo, separadas del comportamiento de Tamiz. Compartir con el repo resultados agregados, hashes de artefactos compartibles, comandos reproducibles y fixtures sintéticos o expresamente redistribuibles. Compartir con subagentes solo datos cuyo acceso esté autorizado y sea imprescindible para su encargo. No enviar originales privados, recortes ni transcripciones a modelos o servicios remotos. El binario y los informes de inspección mantienen los invariantes locales del proyecto.

Cada relevo indica revisión y condiciones de ejecución, rutas de artefactos, verificaciones y resultados, incertidumbres, decisión y primer paso reproducible. Una línea que cambie el contrato se convierte en historia R-NN antes de integrarse y actualiza la documentación que le corresponda.

## Continuación de la séptima vuelta

Leer la [medición](research/septima-vuelta.md) y el [TODO](TODO.md). El laboratorio privado conserva `septima-vuelta/banco`, `m9` y `perf`. No versionar documentos, pesos ni transcripciones.

1. GPT-6.2 Sol ligero prepara un banco independiente autorizado de facturas y contratos reales, registra procedencia y separa originales por emisor. Ejecuta las cuatro lecturas compatibles por separado y compara campos por tipo, incluidas las confusiones entre O y 0. Entrega recuentos por formato y diseño.
2. Sol ligero selecciona textos de entrenamiento por baja puntuación real, longitud y cortes naturales. Excluye duplicados de todas las reservas y entrega la distribución antes de entrenar. Astra medio decide si los datos justifican otro candidato. Mantener m5 si aumentan las falsas alarmas.
3. Sol ligero prepara pruebas de capas OCR con señales coincidentes, divergentes y ausentes. Sonnet 5.5 puede mantener pruebas y documentación. Astra medio revisa políticas y cambios de procedencia. En Claude, reservar Opus 5.5 para rediseños excepcionales.
4. Sol ligero repite el banco intercalado con informes largos y lotes. Registrar RSS, tiempo y diferencias de salida. Mantener la otra CPU aplazada.

## Punto de partida tras la sexta vuelta

Leer los [resultados](research/sexta-vuelta.md) y el [TODO](TODO.md). Los comandos de reproducción y los hashes están en las carpetas privadas `ocr`, `detector` y `pares` de `~/PROYECTOS/tamiz-modelos/sexta-vuelta/`. En el próximo banco conservar como controles la lectura por filas, la lectura automática y el modo de foto. Comparar el detector por separado de las firmas. En `inspect --deep` distinguir hallazgos individuales de intervalos con `block_end`. Los controles anteriores siguen siendo útiles para detectar regresiones, pero ya sirvieron para elegir variantes.

## Encargos de referencia tras la quinta vuelta

Empezar por [resultados y límites](research/quinta-vuelta.md). La base funcional es `codex/r25-informes`. Comprobar la rama y el estado reales antes de reutilizar esta referencia. Los resultados privados viven en `~/PROYECTOS/tamiz-modelos/quinta-vuelta/`. Escribir las nuevas mediciones en una carpeta distinta. No sustituir los modelos instalados ni publicar datos del laboratorio.

| Orden y objetivo | Quién comienza y qué entrega | Cuándo escalar y cómo cerrar |
|---|---|---|
| 1. Comprobar el filtro en documentos completos | Sol ligero prepara un manifiesto nuevo por origen, idioma y longitud. Mide los mismos archivos con `inspect` y `inspect --deep` con m5 configurado. Registra candidatos, ventanas leídas y truncadas, falsas alarmas y tiempos. | Sonnet 5.5 puede revisar el código de medición. Astra medio decide si compensa ampliar la selección. Separar positivos que no entraron en las 32 ventanas y positivos que el modelo no reconoció. No usar estos datos para entrenar. |
| 2. Analizar errores residuales antes de otro entrenamiento | Sol ligero resume `metricas.json` por grupo. En entrenamiento agrupa errores por tipo y evita duplicados de texto y procedencia entre particiones. La cifra de 253 omisiones describe los exámenes de m5 sin filtro y no es una lista para entrenar. | Astra medio o, en Claude, Opus 5.5 si hace falta rediseñar el experimento. Decidir el umbral en validación. Exigir más detecciones sin aumentar falsas alarmas en ambos perfiles, controlar memoria y confirmar sobre reserva nueva. |
| 3. Facturas y contratos españoles | Sol ligero busca originales públicos autorizados, verifica licencia, atribución, anonimización y hash. Preparar campos de referencia para importes, fechas, identificadores y cláusulas sin deducirlos de la salida OCR. Conservar aparte originales, fotos y transcripciones. | Sonnet 5.5 puede implementar el comparador por campo. Astra medio revisa errores de segmentación, columnas y decimales. Informar coincidencia exacta y documentos vacíos por origen, además de CER y WER. Repetir los controles sintéticos y los nueve reales. |
| 4. Explicar el coste residual | Sol ligero ejecuta `rss.py BASE CANDIDATO` desde el repo y `python3 -I scripts/bench.py --compare` en la misma máquina sin otras cargas. Separar modelos desactivados de perfiles con pesos. Registrar hashes y versiones. | Astra medio aísla parser, firmas y detector con una variante por cambio. No aprobar un ahorro que altere la salida. Explicar cada desviación de la base antes de considerar actualizarla. |
| 5. Validar la utilidad de la inspección | Sol ligero prepara casos ficticios limpio, dudoso, bloqueado y con error. Sonnet 5.5 puede mantener plantilla y pruebas. Comparar la política y cobertura en JSON y HTML. La demo queda en `demo/demo.html`. | Chema valida con potenciales compradores si pueden localizar un documento por índice y decidir qué revisar. Medir tiempo por lote y errores de decisión. Reservar Astra medio u Opus 5.5 para cambios de contrato, aislamiento o política. No contactar clientes ni compartir documentos sin autorización. |

Para cambios sencillos de código y documentación en Codex, empezar con Sol ligero. En Claude, usar Sonnet 5.5 para esas tareas. La disponibilidad de Claude no se ha verificado en esta sesión. El coste de entrenar o ejecutar los clasificadores locales es independiente del modelo que coordina el trabajo. No hay que lanzar dos modelos para cada paso.
