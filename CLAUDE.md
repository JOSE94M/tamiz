# tamiz

Extractor determinista de documentos para agentes (Rust, binario único).
Contrato de usuario y códigos de salida: `README.md` y `tamiz schema`.

Para retomar el trabajo: [relevo para Claude](docs/RELEVO.md) (lleva su propia fecha).

- **Antes de tocar código**: lee [docs/ARQUITECTURA.md](docs/ARQUITECTURA.md) (pipeline, módulos, dónde cae cada cambio).
- **Trabajo planificado**: [docs/ROADMAP.md](docs/ROADMAP.md). Cada historia `R-NN` sigue su "Protocolo por historia" y termina con la tabla de estado actualizada y un commit propio.
- **Dirección del producto**: [docs/DIRECCION.md](docs/DIRECCION.md) decide alcance doc → web → SQLite, aplazamientos, controles de red/SQL y delegación. Consultarla al planificar dominios, recursos, agentes, modelos o subchats.
- **Invariantes** (detalle en ROADMAP, "Principios"): stdout solo datos, stderr JSON; salida byte a byte determinista; pipeline límites → oculto → riesgo → presupuesto → sobre; toda lectura o descompresión con tope y error 13; local por defecto, sin telemetría ni procesos externos. Red solo en `tamiz web` explícito, bajo la política de `docs/WEB.md`; nunca en MCP ni en los demás comandos.
- **Verificación**: agente `tamiz-verificador` (fmt, clippy `-D warnings`, tests, bench). Fixtures hostiles: agente `tamiz-adversario`.
- Los comentarios `HU-0N` de `src/` son de la v0.1; las historias nuevas son `R-NN`.
