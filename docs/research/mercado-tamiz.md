# ¿Pagaría un despacho por preparar un expediente antes de usar IA?

Investigación del 12 de diciembre de 2026. Los precios son tarifas publicadas por los proveedores. Las propuestas de venta y los umbrales de prueba son hipótesis propias. Queda por comprobar cuánto pagaría un cliente.

## Primera venta que probaría

Ofrecer a despachos españoles que revisan contratos y anexos cada semana una prueba en su propio equipo. El socio que autoriza el gasto recibe un ejemplo verificable de qué cambió entre versiones, dónde consultar el original y qué quedó sin leer. La persona responsable decide qué fragmentos puede compartir con la IA que ya usa. El expediente puede quedarse en su gestor habitual.

El [INE, encuesta TIC del primer trimestre de 2026](https://www.ine.es/dyngs/Prensa/ETICCE20251T2026.htm) registró uso de IA en el 33,6 % de las empresas españolas de diez o más empleados incluidas en la encuesta. Esa cifra incluye grandes empresas y otros sectores. No permite estimar cuántos despachos comprarían Tamiz. Para captar los primeros pilotos buscaría equipos que ya copian fragmentos manualmente y pueden enseñar dos versiones recientes de un mismo asunto.

## Qué puede comprar o integrar ya el cliente

| Necesidad | Alternativa y condiciones publicadas | Consecuencia para Tamiz |
|---|---|---|
| Ocultar datos antes de usar IA | [Anonimizar](https://anonimizar.app/es/) ofrece procesamiento local y OCR. Profesional cuesta 99 USD por un puesto y Estudio 249 USD por tres con carpetas y lotes. Pago único con un año de actualizaciones. | Es competencia directa si se vende solo privacidad local. Si el requisito es ocultar DNI y nombres, este proveedor cubre algo que Tamiz no ofrece. |
| Consultar una IA jurídica con protección previa de datos | [Conf AI](https://confai.app/ia-para-abogados-que-anonimiza) anuncia anonimización en el equipo y un plan con derecho español por 119 €/mes más IVA o 99 €/mes equivalentes con pago anual. | Ese precio incluye la IA jurídica. Sería engañoso atribuirlo a la preparación del documento. |
| Organizar expedientes | [Plea Essential](https://plea.legal/precios) anuncia 89 €/mes por el primer profesional y 49 €/mes adicionales por cada uno del segundo al vigésimo, sin IVA. | Medir si el despacho pagaría por un paso adicional dentro de su proceso habitual. Evitar duplicar la gestión de expedientes. |
| Incorporar extracción a otro programa | [Docling](https://github.com/docling-project/docling) admite ejecución local y OCR. El código tiene licencia MIT y los modelos tienen licencias propias. [Google Document AI](https://cloud.google.com/products/document-ai/pricing) publica para Enterprise Document OCR una tarifa estándar de 1,50 USD por mil páginas en el tramo de 1.000 a 5 millones de páginas mensuales. | Un integrador tiene alternativas económicas. El coste del OCR por sí solo difícilmente justificará una cuota de equipo. |

## Demostración con las funciones existentes

Según el [contrato actual](../../README.md) y la [dirección de producto](../DIRECCION.md), se puede hacer una demostración asistida con el binario local. El informe conjunto y la aprobación humana serían pasos manuales del piloto.

1. Abrir dos versiones de un contrato DOCX y dos anexos de tarifas XLSX. Comparar el texto por secciones y los importes por una clave estable con [`tamiz diff`](../DIFF.md). Verificar cada cambio relevante contra su original.
2. En un PDF complementario, localizar cláusulas de prórroga con `--query` y comprobar las páginas con `--page-marks`. Revisar avisos y páginas de imagen sin leer. Si hay modelo OCR instalado, probarlo en las imágenes compatibles. Una búsqueda sin coincidencias deja la cuestión pendiente.
3. Preparar una hoja de revisión con archivo, versión, página o clave, extracto candidato, avisos y decisión del revisor. Separar lo omitido por selección de lo que falló al leer. Mantener el sobre de contenido no confiable al exportar. No enviar nada automáticamente.

La hipótesis diferencial es que **revisar cambios y omisiones antes de copiar** ahorra tiempo frente a abrir archivos uno por uno. Tamiz puntúa indicios de instrucciones dirigidas a una IA. La opción `--on-injection redact` no anonimiza datos personales. El OCR puede fallar y un documento sin alertas puede contener instrucciones engañosas. Tampoco se debe prometer ahorro por leer un PDF entero, como muestra la [medición del proyecto](../../README.md#cuánto-ahorra).

## Prueba de cobro antes de desarrollar una interfaz

- **Oferta experimental.** Proponer a diez despachos cualificados un piloto de 250 € más IVA por equipo. Incluir una sesión de instalación y preparación, cinco expedientes históricos revisados por el propio despacho y una sesión de resultados. Usar material sintético para la demostración inicial. Recoger solo tiempos, recuentos de errores y decisiones de compra.
- **Comparación.** En cada expediente, fijar de antemano los cambios importantes conocidos. Alternar entre revisores el método habitual y el asistido para reducir el efecto de recordar el documento. Medir minutos hasta la aprobación, cambios importantes omitidos, falsas alarmas, archivos ilegibles y tiempo de asistencia del proveedor.
- **Criterio propuesto.** Continuar si al menos dos despachos pagan, la mediana del ahorro por expediente alcanza el 25 % sin aumentar las omisiones importantes y uno contrata continuidad. Si solo interesa ocultar datos, descartar este enfoque para ese segmento. Si se paga por configurar el flujo una vez, probar un servicio de implantación.
- **Renovación experimental.** Ofrecer por 39 €/mes más IVA por equipo de hasta tres personas la actualización de plantillas y soporte limitado a una consulta mensual. A un coste interno supuesto de 30 €/hora, la cuota equivale a 78 minutos de trabajo al mes. Con 20 expedientes habría que ahorrar 3,9 minutos por expediente solo para cubrirla. Sustituir estos supuestos por los del despacho y comprobar por separado el coste de prestar soporte.
