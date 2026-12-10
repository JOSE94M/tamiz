# Relevo para Claude · 2026-12-10

**Estado.** La PR #1 está fusionada en `master` (`adf550a`, 2026-12-10) con todos los
entregables anteriores. Parte de `master` en una rama nueva. Ejecuta `git status -sb` y
`git log -5 --oneline` antes de editar. No tocar `.codex/` ni `docs/research/mcp.md`:
son archivos locales ajenos a la entrega. No hacer push a `master`.

| Paso | Estado |
|---|---|
| Implementación y pruebas automáticas | Hechas, salvo el fuzzing de R-02 |
| Revisión del diff completo de la PR #1 | Hecha el 2026-12-10: tres defectos corregidos (`f34a8eb`, `ba578b0`, `321b82f`) |
| Publicación en rama | `r-15-contrato-web` y `revision-pr1` en GitHub |
| Correcciones dentro de la PR #1 | Hecho el 2026-12-10 |
| Aceptación manual de R-11 | Hecha el 2026-12-10 en Claude Desktop 18.57950.2; evidencia en el [roadmap](ROADMAP.md) |
| Fusión en `master` | Hecha el 2026-12-10 (`adf550a`), autorizada por el mantenedor y con CI verde en la rama |

## Prioridad actual: consolidar el extractor documental

No queda trabajo en la cola activa: lo siguiente lo decide el mantenedor.
No empezar R-15 por defecto: pertenece al rumbo futuro `doc → web → db`.
El diseño se conserva para cuando se decida iniciar esa etapa. R-02 sigue última.

## Solo si se reactiva R-15: primer incremento sin red

1. Lee `docs/ARQUITECTURA.md`, `docs/WEB.md` (diseño `3878e14`) y la política
   web de `docs/DIRECCION.md`. El subcomando aún no existe y no se anunció en
   `schema.json` ni en el README. No añadas un cliente HTTP en este incremento.
2. Escribe primero una prueba de política con un resolvedor simulado y un
   conector que solo registre llamadas. Una respuesta DNS con una dirección
   no permitida entre varias debe rechazarse **antes** de llamar al conector.
   Contrasta con un caso permitido: solo puede llegar al conector una dirección
   ya validada. Haz lo mismo para una redirección. Ninguna prueba abre sockets.
3. Implementa el mínimo, verifica los casos y registra qué queda sin probar.
   El transporte real, la comprobación del par y TLS siguen pendientes; no
   cierres R-15 por tener pruebas simuladas. El protocolo y los comandos de
   verificación están en `docs/ROADMAP.md`, sección «Protocolo por historia».
   Si `cargo` no está en PATH: `export PATH="$HOME/.cargo/bin:$PATH"`.

## Qué no repetir

| Historia | Evidencia y decisión |
|---|---|
| R-09 / correo | Cerrada en `99fff29`. Incluida en esta rama. |
| R-10 / tablas PDF | `68463d6`, CI verde. Factura 5×4, números alineados a la derecha y prosa sin falso positivo. 18 comparaciones de compatibilidad y banco de 14 casos sin regresiones. |
| R-06 / terminal | `7cce90f`, CI verde. Ya existe la prueba PTY de ambas rutas stdin. |
| R-11 / MCP | Cerrada el 2026-12-10. Cuatro pruebas stdio y aceptación manual en Claude Desktop. El `tamiz` de `~/.cargo/bin` (2026-12-05) no tiene `mcp`: usar `target/release/tamiz`. |
| R-12 / AST y R-13 / OCR | Aplazadas. Las condiciones para retomarlas están en el roadmap. SQLite y diff son rumbo futuro, no trabajo iniciado. |
| R-02 / fuzzing | **Última en la cola por decisión expresa del usuario.** No relanzar campañas ni bloquear R-15. Ocho campañas terminaron sin aprobar; resultados y límites de la evidencia en `docs/ROADMAP.md`. |

**Preferencias del usuario:** avanzar entre tareas, mantener trazabilidad y
subir commits revisados a ramas de GitHub sin forzar ni fusionar `master`.
Cuando puedas elegir modelo, nunca uno de frontera. No autorizar pagos ni
activar proveedores facturados. No necesitas subagentes para el primer paso.
