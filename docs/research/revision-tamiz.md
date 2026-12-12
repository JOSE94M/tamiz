# Tamiz · Revisión de fugas y decisión de producto

12 de diciembre de 2026 · master `4499883` · [registro de cobertura](coverage-ledger.json)

## Seguimiento de las correcciones locales

El diagnóstico posterior a este apartado describe el punto de partida en `4499883`. Los números de línea son de esa revisión. Los cambios de privacidad se hicieron después, en la rama `codex/privacidad-tamiz`. El [contrato actual](../../README.md#privacidad-al-compartir-resultados) detalla cómo migrar.

| Superficie | Corrección y alcance |
|---|---|
| MCP | El hijo recibe el descriptor confinado y una etiqueta sintética. Se evita revelar el nombre real en el sobre, el perfil, el índice y los avisos. El cliente sigue conociendo su propia petición y recibe el texto devuelto. |
| Diagnósticos | Los avisos ya no incluyen la consulta ni las rutas de entrada y de modelos. Los errores de argumento usan la categoría de clap. En diff, el campo path indica before o after. La procedencia en stdout de la CLI permanece para uso local. |
| Hojas | Las marcas explícitas de fila o columna oculta en XLSX se aplican antes del análisis y la selección. Los filtros pueden reducir los resultados. Se rechazan índices ocultos ambiguos. XLS y ODS carecen de esta garantía por fila. |
| JSON | `--schema-only --schema-sample 0` conserva claves y tipos en la muestra y sigue analizando las cadenas originales. Es el valor predeterminado para esquemas por MCP. En CLI los ejemplos siguen siendo el valor predeterminado. Las claves podrían identificar personas. |
| Recursos | Se aplican límites antes de cargar el OCR y se acotan también los parámetros de OCR en MCP. Los tests del detector y OCR usan temporales con limpieza automática al salir del ámbito. No se han borrado restos previos. |
| Pendientes de producto | La anonimización de documentos, la aprobación previa de exportaciones y el límite compartido entre procesos independientes necesitan una capa adicional. No se debe presentar la detección de inyecciones como un mecanismo de eliminación de datos personales. |

### Evidencia posterior a los cambios

- Se reprodujeron las exposiciones con entradas ficticias antes de corregirlas. Las regresiones están en `tests/cli.rs`, `tests/mcp.rs`, `tests/diff.rs`, `tests/sheet_privacy.rs` y las pruebas internas del lector XLSX.
- Formato y Clippy sin avisos. Las pruebas ordinarias se ejecutaron por grupos, incluidas las de sockets locales. También pasaron las de red aislada, los dos modelos con pesos locales y 136 pruebas de la biblioteca con la característica fuzzing. Estas últimas no sustituyen las campañas de R-02.
- Una sesión de 100 extracciones MCP del libro sintético mantuvo tres descriptores en el supervisor. RSS de 8.992, 9.024 y 9.028 KiB en las llamadas 1, 50 y 100. Ninguna respuesta incluyó los marcadores ocultos ni el nombre real. La prueba no mide los picos del hijo ni descarta crecimiento en ejecuciones más largas.
- En el banco de 14 casos el RSS de PDF y HTML supera la base histórica. El binario instalado antes de la corrección también superaba esa base en los casos grandes. En tres pasadas por versión la salida coincidió en 13 casos y cambió el contrato de `schema`. Tras reservar únicamente las celdas visibles, el caso XLSX de 100.000 filas en la compilación final consumió 133.476 KiB y mantuvo la misma salida. No se modificó la referencia histórica.

## Decisión de producto

**Decisión propuesta.** Mantener el motor como herramienta local y probar una venta asistida a responsables de compras de distribuidores pequeños. La pregunta que resolvería es «con la tarifa que me acaba de enviar el proveedor, ¿qué productos dejan de ser rentables al precio de venta actual y qué debo revisar antes de importarla?». Aún no hay evidencia de demanda propia. Si ya hay acceso a despachos y ninguno a distribuidores, probar primero [la alternativa para expedientes](mercado-tamiz.md).

## Estado técnico

- El repositorio declara la versión 0.1.0 y licencia MIT. La copia local coincide con la referencia local de origin/master y no hay etiquetas locales. No se consultó la CI remota. [CI](../../.github/workflows/ci.yml) define formato, Clippy, pruebas y comprobaciones de red en Ubuntu. Antes de distribuir, preparar versiones reproducibles, inventario de licencias de dependencias y pesos, actualización y soporte del sistema operativo del comprador.
- Están integrados extracción, consulta, presupuestos de tokens, MCP, lectura web explícita, SQLite, comparación, detector y OCR. El OCR y el detector contextual requieren pesos externos al binario. El hash del detector lineal incluido coincide con [la ficha de activos](../../assets/README.md). Empezar con datos tabulares evita depender de esos modelos opcionales.
- La [auditoría de diciembre](../AUDITORIA.md) vio 3 descriptores estables y 7,9 a 8,0 MB en 3001 llamadas MCP. Es una referencia histórica. Desde entonces cambiaron 30 archivos de src y Cargo.lock. Se mantienen sin cambios directos web, db y mcp.rs, pero sí cambió el procesamiento común. [R-02](../ROADMAP.md#r-02--fuzzing-de-parsers-con-límites-activos) sigue pendiente. No se relanzaron campañas.
- Alcance puntual de privacidad y recursos, por lectura de código. La prueba de aislamiento con Bubblewrap falló al crear el socket de red del espacio aislado. No se ejecutaron el binario, pruebas, benchmarks ni una nueva auditoría de dependencias. Quedan sin verificar la memoria actual, la retención del cliente MCP y los servicios que lo rodean.

## Qué puede salir y por dónde

No vi telemetría ni subida automática de documentos en las rutas locales revisadas. La conexión explícita está en [web](../../src/web/transport.rs#L78). Una respuesta al cliente MCP ya cruza un límite de confianza. Su posterior envío a un modelo remoto o a registros depende del cliente. No se ha observado una filtración externa. Las siguientes prioridades indican orden de trabajo.

| Prioridad | Evidencia y consecuencia | Mejora y criterio de aceptación |
|---|---|---|
| Antes de compartir | [MCP](../../src/mcp_tools.rs#L134) resuelve la ruta absoluta y la pasa al hijo. El [sobre](../../src/main.rs#L1161) la incluye. Un aviso [MODEL_UNAVAILABLE](../../src/models.rs#L70) puede exponer también una ruta de configuración ajena a la carpeta documental. [MCP reenvía stderr](../../src/mcp_tools.rs#L110). | Separar origen interno e identificador público. Conservar la apertura confinada por descriptor. Ante éxito, error y modelo ausente, comprobar con rutas ficticias que ni el directorio personal ni el de configuración aparecen en la respuesta. |
| Antes de registrar | [NO_MATCH](../../src/main.rs#L1149) repite en stderr la búsqueda íntegra, que podría contener un DNI o un nombre. [diff](../../src/main.rs#L775) incluye ambos nombres de archivo. | Conservar código y contadores en los registros. Omitir términos y rutas del producto por defecto. Verificar con marcadores ficticios en stdout, stderr, respuesta MCP y registros del cliente. Véase [OWASP sobre exclusión de datos](https://cheatsheetseries.owasp.org/cheatsheets/Logging_Cheat_Sheet.html#data-to-exclude). |
| Antes de exportar | [Excel](../../src/formats/sheet.rs#L319) omite hojas ocultas pero conserva filas y columnas ocultas de hojas visibles. [schema-only](../../src/formats/data.rs#L98) conserva ejemplos. [redact](../../src/risk.rs#L573) trata firmas de inyección. Ninguna de estas opciones anonimiza el archivo. | Vista previa exacta, lista permitida de campos y aprobación. Bloquear la exportación si hay contenido oculto sin revisar. Una columna de costes ocultos y valores personales de prueba deben quedar fuera del archivo compartido. |
| Antes de concurrencia | Los [límites](../../README.md#límites-de-consumo) son por proceso. [R-18](../ROADMAP.md#L661) documenta unos 1,3 GB adicionales por proceso con el modelo grande. La frase «un núcleo» requiere matiz ante los [hilos de OCR](../../src/ocr.rs#L152). | Una tarea activa al inicio. Medir memoria máxima agregada, CPU, cancelación, hijos y descriptores en lotes repetidos con y sin modelos. Fijar cuota global y cola limitada antes de alojar trabajos de terceros. |
| Mantenimiento | [Las pruebas del detector](../../tests/detector.rs#L14) crean carpetas sin limpieza propia. Se observaron 118 directorios del usuario con ese patrón en el temporal. No se inspeccionó su contenido ni se borraron. | Usar directorios temporales con limpieza al salir y comprobar que el recuento no crece. Es residuo de pruebas, sin evidencia de documentos de clientes. |

La cobertura publicada del detector contextual varía entre 27 % y 90 % según el tipo de ataque. El [README](../../README.md#límites-conocidos) también recoge limitaciones de tablas PDF y OCR. Un aviso orienta al revisor. Una lectura incompleta debe impedir que el producto declare «todo correcto».

## Dónde cobraría

[JVR Labs](https://www.jvrlabs.es/es/tarifas) ya compara tarifas CSV localmente gratis durante su beta, con límites publicados de 2 MB y 10.000 productos por archivo. [Ablebits](https://www.ablebits.com/compare-excel-files/index.php) compara por columnas clave en Excel. [GestioERP](https://gestioerp.com/es/ayuda/entrada-rapida/importar-catalogo-del-proveedor/) ya importa catálogos con márgenes por familia. [AizuaLabs](https://aizualabs.com/soluciones/tarifas-proveedor-erp) ofrece adaptar tarifas al ERP desde 1.200 € sin IVA. Son ofertas publicadas, sin datos de ventas. Descartaría clientes cuyo ERP ya resuelva bien el proceso.

**Hipótesis de cliente.** Distribuidor de suministros industriales que recibe varias tarifas al mes y cruza a mano referencias con costes, ventas y precios de su programa de gestión. El comprador sería el responsable de compras o gerencia. Probaría el acceso mediante un implantador local de ERP que ya reciba peticiones sobre tarifas.

**Demostración.** Una referencia pasa de 8 a 9,20 € de coste neto y se vende a 12 € sin IVA. El margen bruto sobre venta baja del 33,3 % al 23,3 %. Si el mínimo es 25 %, el precio mínimo redondeado hacia arriba al céntimo sería 12,27 €. Con 500 unidades al año y sin cambiar precios ni volumen, el impacto anual estimado es de 600 € menos de margen bruto. La pantalla mostraría ambos valores de origen, el supuesto de volumen y tres decisiones posibles para compras, revisar el precio, renegociar o aceptar. El impacto estimado no equivale a dinero recuperado.

**Qué reutilizar.** El [ensayo de diff](../DIFF.md) redujo la salida de 432.908 a 716 tokens en un CSV sintético con 20.000 filas reordenadas y 50 celdas cambiadas. Mide tamaño de salida frente al diff textual, no precisión ni tiempo ahorrado por personas. Reutilizar lectura, límites, identificación por clave y validación de duplicados. [Line](../../src/diff.rs#L21) contiene texto de presentación. Para cálculos hace falta un resultado estructurado con referencia, columna, fila original, valores y estado. No interpretar Markdown ni calcular sobre una salida recortada.

**Primer producto.** Aplicación local con interfaz sencilla, dos tarifas CSV/XLSX y una exportación de ventas del ERP. Guardar solo la correspondencia de columnas por proveedor si el usuario lo elige. Usar decimales exactos. Separar altas, bajas, cambios y dudas. Rechazar claves vacías o ambiguas, mantener ceros iniciales y señalar unidades, descuentos, divisas, impuestos, fórmulas o formatos incompatibles. Sin equivalencia demostrable, dejar el cálculo pendiente. Exportar solo cambios aprobados a una plantilla de prueba, sin ejecutar fórmulas procedentes del fichero ni escribir directamente en el ERP. Comprobar soporte real en el equipo del cliente antes de prometer instalación. Usaría la web inicialmente para captar interesados y mostrar un ejemplo sintético.

## Prueba de venta en cuatro semanas

1. **Semana 1.** Hablar con diez responsables que reciban tarifas recurrentes. Pedir que enseñen su último cambio, qué tardaron, qué error detectaron tarde, cómo lo importan y quién aprueba el gasto. Descartar usos esporádicos. No solicitar archivos confidenciales por correo.
2. **Semana 2.** Hacer tres demostraciones locales con datos sintéticos o anonimizados por el cliente. Comparar contra el procedimiento habitual con cambios conocidos. Cronometrar hasta la validación final, incluyendo correcciones.
3. **Semana 3.** Ofrecer un piloto de 250 € por empresa, un proveedor, tres pares históricos y una plantilla de salida. Entrega asistida y revisión humana. Si cada instalación consume más de cuatro horas, medir por separado la adaptación y presupuestarla.
4. **Semana 4.** Continuar si dos empresas pagan, una pide repetir a 49 €/mes, la mediana de tiempo baja al menos un 30 % y ningún cambio crítico conocido queda omitido sin aviso. Un solo error silencioso bloquea la exportación automática. Si solo pagan la configuración, vender implantaciones. Si nadie paga, detener el desarrollo y revisar el segmento.

Precios y umbrales experimentales. A 25 €/hora de coste del comprador, 49 €/mes exigen ahorrar unas dos horas mensuales. Con cuatro tarifas al mes son unos 30 minutos por tarifa. Para el proveedor, 20 clientes sumarían 980 €/mes antes de gastos. Media hora de soporte mensual por cliente a 30 €/hora consumiría 300 €, dejando 680 € antes de desarrollo, captación, impuestos y otros costes. La viabilidad depende de reutilizar plantillas y limitar soporte.


## Cartera de opciones a validar

Estas cifras sirven para entrevistas y pruebas de cobro. Son estimaciones sin ventas acreditadas. Validaría una sola opción cada vez.

| Orden | Producto | Hipótesis de precio | Riesgo decisivo |
|---|---|---|---|
| 1 | Tarifas y margen | 49–149 €/mes más 250–500 € de implantación | Demasiadas adaptaciones por proveedor |
| 2 | Contratos y anexos | 29–79 €/mes | Omitir cambios sustanciales por limitaciones de lectura |
| 3 | Preparación privada para IA | 49–199 € por licencia | Harían falta detección de datos personales, sustitución y revisión local de los resultados |
| 4 | Automatización para asesorías | 79–249 €/mes | Integraciones y coste de soporte |
| 5 | Motor para desarrolladores | 19–99 €/mes | Alternativas abiertas y costes de infraestructura |

Con 10, 25, 50, 100 o 250 cuentas a 49 €/mes se facturarían respectivamente 490, 1.225, 2.450, 4.900 o 12.250 €/mes. Multiplicar por doce solo representa un año completo sin bajas. La captación y el coste de servicio siguen sin medir.

Mantendría Tamiz como motor Rust y probaría una interfaz de escritorio, por ejemplo con Tauri, si los pilotos justifican la inversión. La web podría mostrar una demo ficticia, documentación y licencias. Antes de ofrecer una versión alojada habría que resolver aislamiento entre clientes, presupuesto conjunto, borrado y retención. El trabajo técnico prioritario tras validar el piloto sería exponer cambios estructurados con coordenadas de origen, medir precisión en documentos reales y comprobar distribución en Windows.
