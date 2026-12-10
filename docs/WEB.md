# R-15: contrato propuesto para la primera lectura web

Estado: en curso desde el 2026-12-10. Existen la política y el transporte
(`src/web.rs`, `src/web/`), compilados solo en las pruebas. No existe aún `tamiz web`. Esta historia no
habilita red en los comandos documentales, MCP, pruebas ni instaladores.

## Una operación

`tamiz web URL` obtendrá **un** documento mediante GET y aceptará solo HTML
o JSON UTF-8. El tipo se decide por `Content-Type`, no por la extensión. Se
reutilizan el sanitizador HTML, el parser JSON y el análisis de riesgo del
documento completo. La salida estará siempre dentro del sobre de contenido no
confiable; para la procedencia basta el origen final, sin ruta ni consulta.
Sin enlaces secundarios, recursos de página, scripts, cookies, caché persistente,
credenciales, proxy de entorno ni reintentos automáticos. No se admiten URLs
con usuario o contraseña. No se registra la URL ni el cuerpo en errores.

## Antes y durante cada conexión

1. Aceptar solo HTTP y HTTPS en sus puertos estándar. Resolver el nombre una
   sola vez por salto. Rechazar el destino completo si alguna dirección no es
   unicast pública, también al normalizar direcciones IPv4 representadas en IPv6.
2. Conectar exclusivamente a una dirección validada y comprobar el par antes
   de enviar la petición. Para HTTPS, verificar certificado y nombre originales.
   No usar un cliente que vuelva a resolver el nombre al conectar.
3. Seguir como máximo tres redirecciones HTTP. Resolver `Location` respecto de
   la URL actual y repetir las validaciones antes de abrir otra conexión.
   No permitir pasar de HTTPS a HTTP. No delegar redirects al cliente.
4. Propuesta inicial de límites: plazo único de 10 s desde antes de DNS hasta
   terminar la lectura, 32 KiB de cabeceras por respuesta y 8 MiB de cuerpo
   acumulado. Pedir `identity` y rechazar otros `Content-Encoding` **antes**
   de decodificar. En esta versión los límites de cuerpo recibido y entregado
   al parser son ambos 8 MiB. Contar también sin `Content-Length`. No reservar
   un búfer a partir de una longitud declarada por el servidor.

## Contrato de error propuesto

En fallo: stdout vacío, un diagnóstico JSON en stderr. Conservar los códigos
de `src/error.rs`: argumentos o destino no permitido → 2; DNS, conexión, TLS
o estado HTTP final distinto de 200 → 3; MIME o codificación no admitidos → 4;
cuerpo vacío → 10; límite de bytes, cabeceras o redirects → 13; plazo → 14;
documento malformado → 15. Los mensajes distinguirán la etapa sin copiar datos
del servidor. No convertir una lectura parcial en una extracción válida.

## Puertas de aceptación para la implementación

| Caso | Evidencia necesaria |
|---|---|
| Destino rechazado por política, inicialmente o en un salto | El transporte de prueba registra cero conexiones al destino rechazado. |
| Cambio de dirección entre resolución y conexión | El conector usa solo la dirección validada y no envía bytes a un par distinto. |
| Fallo TLS o redirección descendente | No se entrega cuerpo al parser ni se intenta una conexión menos segura. |
| Cabeceras, cuerpo o redirects en el límite y justo por encima | Éxito en el límite para un documento válido; exceso → 13, sin salida parcial. |
| DNS, conexión o lectura agotan el plazo | Un único presupuesto; código 14, no un plazo nuevo por salto. |
| HTML con contenido oculto; JSON válido; bytes no admitidos | Comparar saneado y riesgo con extracción local, exigir sobre y diagnóstico sin secretos. |
| Dos respuestas idénticas con las mismas opciones y origen final | stdout idéntico byte a byte; medir CPU/RSS sin incluir latencia de Internet. |

## Incrementos

1. **Política sin red (2026-12-10).** `web::fetch` recibe un `Resolver` y un
   `Connector` inyectables. Probado con dobles que no abren sockets: destinos, saltos,
   degradación a HTTP, tope de redirecciones, par conectado y plazo único.
   Decisiones: se conecta a la primera dirección validada, sin probar las demás; se
   rechazan 6to4 y Teredo enteros; en IPv4 mapeada y NAT64 cuenta la dirección IPv4
   interior. Un prefijo NAT64 propio de una red no se puede distinguir de una IP pública.
2. **Transporte (2026-12-10).** `src/web/transport.rs`: DNS del sistema en un hilo con
   plazo, TCP a la dirección validada, TLS con `rustls` y HTTP/1.1 propio sobre `httparse`.
   Decisiones:
   - Código propio y no un cliente HTTP: cada salto, conexión y tope los gobierna la política.
   - `aws-lc-rs` y no `ring`: `rustls` desaconseja `ring` por no tener criptografía
     poscuántica. Reserva memoria en C: la limita `RLIMIT_AS`, no el contador del heap.
   - Raíces de Mozilla incluidas (`webpki-roots`), no las del sistema: mismo resultado en
     cualquier equipo. Se actualizan con `cargo update`; una autoridad privada no se acepta.
   - Solo se lee el cuerpo de un 200. Cabeceras ambiguas o repetidas, tamaño contradictorio y
     cuerpo más corto que lo declarado son error, no documento. En HTTP sin tamaño declarado
     un corte no se puede distinguir del final. Una respuesta provisional (1xx) también es error.
   Pruebas con servidores en loopback dentro de `cargo test`, y `scripts/test_web_net.sh`
   de extremo a extremo en un espacio de red propio con IP públicas, también en CI.
3. **Subcomando (pendiente).** MIME, parsers, riesgo, sobre y contrato público.
   Incluye medir CPU y RSS y probar la memoria bajo `--max-mem-mb`.
