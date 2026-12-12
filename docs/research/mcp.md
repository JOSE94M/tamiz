# MCP por stdio en R-11

R-11 implementa la revisión clásica `2025-11-25` que exige el criterio de aceptación con `initialize`. A 8 de diciembre de 2026 la revisión vigente es `2026-07-28`: usa `server/discover` y negocia por petición. Un cliente que solo implemente esa revisión necesita compatibilidad clásica para conectar con tamiz. [Versionado oficial](https://modelcontextprotocol.io/specification/versioning)

El cliente clásico envía versión, capacidades e identidad en `initialize`. El servidor devuelve la versión que soporta y anuncia la capacidad `tools`. Después, el cliente envía `notifications/initialized` y puede descubrir e invocar herramientas. El cierre de stdin termina la sesión. [Ciclo de vida clásico](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)

Cada línea UTF-8 de stdin o stdout lleva un mensaje JSON-RPC. Las notificaciones carecen de identificador y se procesan en silencio. Los errores de sintaxis y de estructura tienen los códigos −32700 y −32600 respectivamente. [Transporte stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) · [JSON-RPC 2.0](https://www.jsonrpc.org/specification)

`tools/list` publica el nombre y el esquema de entrada de cada herramienta. `tools/call` devuelve bloques de contenido y puede marcar fallos de ejecución con `isError`; una herramienta desconocida produce un error de protocolo. [Herramientas](https://modelcontextprotocol.io/specification/2025-11-25/server/tools)
