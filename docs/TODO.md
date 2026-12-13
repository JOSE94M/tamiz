# Tamiz · Tareas pendientes

La [PR #25](https://github.com/JOSE94M/tamiz/pull/25) en borrador parte de la [PR #24](https://github.com/JOSE94M/tamiz/pull/24). La sexta vuelta está en la [PR #26](https://github.com/JOSE94M/tamiz/pull/26) sobre la #25. Este índice reúne pendientes y propuestas. El [roadmap](ROADMAP.md) conserva el estado de las historias y [Dirección](DIRECCION.md) delimita el alcance.

## Séptima vuelta · [Pruebas y decisiones](research/septima-vuelta.md)

- [x] R-28. Perfiles de lectura para facturas y contratos verticales.
- [x] R-29. Localizar importes, decimales, fechas y referencias sin divulgar valores en inspect.
- [x] R-30. Entrenar m9 excluyendo los 242 fallos del examen.
- [x] Contrastar m9 y m5 con el protocolo congelado de R-27. Se conserva m5 por las falsas alarmas.
- [ ] Sol ligero. Preparar positivos de entrenamiento difíciles con cortes naturales y ejemplos benignos independientes. Astra medio decidirá si compensa otro ajuste tras revisar los errores y la procedencia.
- [x] R-31. Contrastar imágenes y texto en la inspección de amenazas.
- [x] R-32. Medir y reducir memoria y tiempo de inferencia.
- [ ] Sol ligero. Ampliar controles de PDF con capas discrepantes y casos DOCX con tablas mixtas. Astra medio revisará si procede comparar texto literal además de motivos.
- [ ] Sol ligero. Repetir las mediciones de PDF y HTML en la misma máquina con la referencia intacta. Astra medio debe aislar el origen de la memoria adicional sin reducir cobertura.
- [ ] Sol ligero. Validar en facturas y contratos reales autorizados con transcripción independiente. La otra CPU sigue aplazada.

## Sexta vuelta · [Precisión y resultados](research/sexta-vuelta.md)

- [x] Publicar la quinta vuelta en la [PR #25](https://github.com/JOSE94M/tamiz/pull/25) sobre la #24.
- [x] R-26. Medir el orden de lectura, recuperación de palabras y errores OCR. Comparar recibos nuevos sin ajustar sobre ellos.
- [x] Calibrar m5 sobre 1.853 filas y contrastar el umbral en cinco exámenes. Se conserva 0,98.
- [x] R-27. Medir instrucciones repartidas entre párrafos con el presupuesto contextual restante.
- [x] Verificar contratos y recursos. Persisten tres avisos históricos de memoria en PDF y HTML.
- [ ] Sol ligero. Buscar documentos de dos columnas de otra procedencia y recibos con transcripción completa, autorizados y sin datos privados. Medir CER, WER y exactitud de importes a ciegas.
- [ ] Sol ligero. Preparar documentos con límites naturales entre párrafos, títulos, páginas y tablas. Mantener etiquetas y autores independientes del ajuste. Comparar falsas alarmas, omisiones, truncamientos y tiempo con y sin contexto adicional.
- [ ] Astra medio o, si se usa Claude y hace falta rediseñar el experimento, Opus 5.5. Revisar la evidencia antes de cambiar los valores predeterminados. Sonnet 5.5 puede mantener las pruebas y el contrato.
- Sigue aplazada la comparación en otra CPU.

## Quinta vuelta · [Ejecución y modelos](EJECUCION.md) · [Medidas](research/quinta-vuelta.md)

- [x] 1. Ampliar el filtro inicial bajo petición y mantener los límites.
- [x] 2. Entrenar m8 y separar las pérdidas del filtro y del clasificador. Se conserva m5.
- [x] 3. Medir OCR sobre nueve imágenes reales. Pendientes facturas españolas y contratos.
- [x] 4. Aislar el coste de memoria en PDF y HTML.
- [x] 5. Añadir a inspect lotes, informes visuales y políticas locales.
- **Aplazado por Chema**. Otra CPU física queda fuera de esta fase.

## Cuarta vuelta · [Resultados y límites](research/cuarta-vuelta.md)

- [x] 1. Contrastar m5-frec con otras fuentes y controles de escritura. Falta repetir en otra CPU física.
- [x] 2. Portar el preprocesamiento OCR opcional a Rust con presupuesto compartido.
- [x] 3. Analizar bloques con selección contextual acotada por documento.
- [x] 4. Entregar inspección local con ubicaciones y cobertura.
- [x] 5. Entrenar y evaluar m7 en el laboratorio privado. Descartado como sustituto por perder 14 detecciones.

## Entrega, privacidad y recursos

- [ ] Revisar los cambios de contrato de la PR #24 con clientes existentes, especialmente las etiquetas MCP, los diagnósticos, las muestras JSON y los filtros XLSX. Tras aprobarla, fusionar y comprobar qué binario usan la CLI y MCP.
- [ ] XLS y ODS. Probar filas y columnas ocultas con marcadores ficticios. Excluirlas antes de buscar, comparar o exportar. Señalar cuándo no se puede comprobar la visibilidad.
- [ ] Comprobar qué retienen y reenvían los clientes MCP con datos ficticios. Incluir claves JSON, nombres de hojas y registros de errores. Documentar la configuración por cliente.
- [ ] Revisar dependencias con Cargo Audit, incluido el estado de ttf-parser, rustls, webpki-roots y rusqlite. Registrar resultados y probar las actualizaciones necesarias.
- [ ] Perfilar el coste residual de PDF y HTML frente a la base histórica después de R-24. Medir aparte los modelos externos. Conservar la base.
- [ ] Medir memoria, CPU, cancelación, hijos y descriptores con varias instancias. Antes de ofrecer un servicio compartido, fijar cuota global y cola acotada en el supervisor.
- [ ] Validar los límites de memoria fuera de Linux antes de prometer soporte en otras plataformas.

Consultar la [revisión de privacidad](research/revision-tamiz.md) y el [registro de cobertura](research/coverage-ledger.json) antes de repetir pruebas. La PR ya corrige las rutas y consultas identificadas, las celdas ocultas de XLSX y la limpieza de temporales nuevos en los tests de modelos.

## OCR y detector · Evaluación

R-13 y R-18 ya están integradas. Mantener OCR v1 y p6n + m5 como referencias. La [tercera vuelta](research/tercera-vuelta.md) se ejecutó en tamiz-modelos con pesos existentes. Las variantes son experimentales y no cambian los valores por defecto.

- [ ] Ampliar el examen a contratos y facturas españolas con escaneos auténticos, fotos de móvil, tablas, importes, tildes y ñ. Separar entrenamiento y evaluación por documento y procedencia.
- [x] Probar textos de 650 a 5.855 palabras, mezcla de idiomas y controles por parejas. Comparar análisis conjunto y por bloques.
- [ ] Ampliar el examen de amenazas con documentos largos, fragmentos de más de 80 palabras, varios idiomas, autores distintos y ejemplos legítimos difíciles. Medir detección y falsas alarmas por separado.
- **Aplazado**. Validar OCR y detector en otra CPU física. Comparar salida byte a byte, tiempos y memoria con distintos números de hilos.
- [x] Medir qué candidatos pierde el primer filtro del detector y cuántos quedan fuera del límite de 32 fragmentos. Comparar con el modelo contextual aislado.
- [x] Medir la carga de m5 y su tokenizador por solicitud MCP. Comparar con inferencia residente.
- [ ] Validar limpieza de memoria, cancelación y aislamiento antes de reutilizar un proceso entre clientes.
- [ ] Revisar licencias, distribución, versiones y hashes de los pesos antes de publicarlos o incorporarlos al binario.

Referencias de [OCR](research/ocr.md) y [detección](research/inyecciones.md).

## Ampliaciones y experimentos

- [x] OCR v3. Probar orientación, inclinación, iluminación, contraste y columnas con el lector v1. Identificar las principales sustituciones de v2 en palabras con tildes.
- [ ] Comprobar la causa de las confusiones de glifos y validar el preprocesamiento con documentos reales antes de recomendarlo por defecto.
- [ ] Medir exactitud por campo en tablas, importes, decimales y referencias. Indicar regiones dudosas y líneas descartadas sin exponer texto sensible.
- [ ] Estudiar JBIG2, CCITT, JPEG 2000, EMF/WMF e imágenes en línea de PDF con límites de recursos. Comparar texto visible y capa OCR.
- [ ] Próximo detector. Evaluar instrucciones entre secciones, suplantación, solicitudes de divulgación e instrucciones en imágenes. Medir falsos positivos de inspect en tablas, JSON y bloques de código.
- [x] Probar tres reducciones de vocabulario y comparar decisiones, tiempo y memoria con m5.
- [ ] Ampliar la validación de m5-frec con positivos en otras escrituras. Investigar destilación y cuantización determinista. Rechazar variantes que cambien las decisiones según el lote.
- [x] Diseñar `tamiz inspect` con hallazgos por página o celda, cobertura parcial, modelos usados, contenido omitido y políticas de revisión o bloqueo.
- [ ] Evaluar detección local de datos personales y secretos, campos permitidos, vista previa y aprobación humana. La opción `redact` actual solo trata firmas de inyección.
- [ ] Valorar inspección estática de enlaces, macros y contenido activo sin ejecutarlos ni abrir conexiones.
- [ ] Dejar para una evaluación posterior códigos QR y barras, escritura manuscrita y fórmulas matemáticas.

## Formatos y compatibilidad

- [ ] Medir [diff](DIFF.md) con parejas reales de DOCX, XLSX y PDF. Validar altas, bajas, cambios y omisiones frente a una revisión manual.
- [ ] Revisar los [límites conocidos](REVISION.md#límites-conocidos) de PDF, incluidas capas OCR con sellos, flujos dañados, adjuntos, recortes y tablas entre páginas.
- [ ] Evaluar contraste y texto oculto en HTML, DOCX y PPTX, imágenes sin avisar, cabeceras, pies y notas. Validar porcentajes y ceros iniciales en XLS y ODS.

## Producto · Hipótesis comerciales

- [ ] Validar [tarifas y márgenes](research/revision-tamiz.md) con diez entrevistas, tres demostraciones y pilotos de pago. Medir ahorro, errores críticos y coste de soporte antes de desarrollar una aplicación de escritorio.
- [ ] Si se valida, definir salida estructurada de cambios con trazabilidad, decimales exactos, perfiles de proveedor y exportación aprobada al ERP.
- [ ] Contrastar la alternativa de [revisión de expedientes](research/mercado-tamiz.md) y la de inspección local para IA. Evaluar escritorio, integración y licencias según el comprador.
- [ ] Antes de distribuir, verificar instalación y actualizaciones, licencias y soporte. Si se aloja el servicio, definir aislamiento, borrado y retención por cliente.

## Aplazado por decisión previa

- [ ] Windows. Reproducir W-02, W-03 y los demás casos W de la [revisión externa](REVISION.md#pendiente-sin-historia-abierta) cuando se solicite.
- [ ] R-12, análisis de repositorios y ampliaciones de MCP o SQLite. Retomar únicamente con demanda demostrada.
- [ ] **R-02, última en la cola.** Clasificar el pico de memoria instrumentado según la [guía de fuzzing](../fuzz/README.md). Completar prueba corta y 30 minutos por objetivo para PDF, DOCX, PPTX, hojas, EPUB, HTML, datos y texto. Guardar revisión, duración y resultado de cada campaña.
