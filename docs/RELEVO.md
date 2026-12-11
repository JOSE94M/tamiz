# Relevo para Claude · 2026-12-11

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

## Prioridad actual

R-15 (`tamiz web`, PR #6) y R-16 (`tamiz db`, SQLite de solo lectura sin SQL, PR #7) están cerradas y
fusionadas en `master`. Contratos en [WEB.md](WEB.md) y [DB.md](DB.md). `~/.cargo/bin/tamiz` incluye ambos.
Revisadas las piezas comunes con los dos dominios delante: no hace falta otra capa
([ARQUITECTURA.md](ARQUITECTURA.md)). R-17 (`tamiz diff`) está implementada y fusionada en `master` (`eb9f847`, PR #12): [DIFF.md](DIFF.md).
Con ella el usuario da el proyecto por terminado de momento (2026-12-11): no abrir historias nuevas sin que lo pida.
R-02 sigue última.

Después pidió corregir las tandas 1, 2 y 3 de una [revisión externa](REVISION.md); lo que solo afecta a Windows espera a que lo pida.

Si `cargo` no está en PATH: `export PATH="$HOME/.cargo/bin:$PATH"`.

## Qué no repetir

| Historia | Evidencia y decisión |
|---|---|
| R-09 / correo | Cerrada en `99fff29`. Incluida en esta rama. |
| R-10 / tablas PDF | `68463d6`, CI verde. Factura 5×4, números alineados a la derecha y prosa sin falso positivo. 18 comparaciones de compatibilidad y banco de 14 casos sin regresiones. |
| R-06 / terminal | `7cce90f`, CI verde. Ya existe la prueba PTY de ambas rutas stdin. |
| R-11 / MCP | Cerrada el 2026-12-10. Cuatro pruebas stdio y aceptación manual en Claude Desktop. `~/.cargo/bin/tamiz` ya incluye `mcp` desde el 2026-12-10. |
| R-12 / AST y R-13 / OCR | Aplazadas. Las condiciones para retomarlas están en el roadmap. |
| R-02 / fuzzing | **Última en la cola por decisión expresa del usuario.** No relanzar campañas ni bloquear R-15. Ocho campañas terminaron sin aprobar; resultados y límites de la evidencia en `docs/ROADMAP.md`. |

**Preferencias del usuario:** avanzar entre tareas, mantener trazabilidad y
subir commits revisados a ramas de GitHub sin forzar ni fusionar `master`.
Cuando puedas elegir modelo, nunca uno de frontera. No autorizar pagos ni
activar proveedores facturados. Desde el 2026-12-10, usar subagentes con modelos
económicos para investigar, verificar y revisar cuando aceleren el trabajo.
