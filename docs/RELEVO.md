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

## Prioridad actual: R-15, lectura web

El mantenedor la reactivó el 2026-12-10. Es el primer paso de `doc → web → db`: las
piezas comunes se extraen cuando un segundo dominio las necesite, no antes. R-02 sigue última.

- **Hecho:** incrementos 1 (política) y 2 (transporte). No llegan al binario: el módulo es
  `cfg(test)` y sus dependencias son de desarrollo.
- **Siguiente:** incremento 3, el subcomando. Lee `docs/WEB.md` (contrato, decisiones e
  incrementos). Al activarlo, quita `cfg(test)` y pasa `url`, `httparse`, `rustls` y
  `webpki-roots` a dependencias normales.
- `scripts/test_web_net.sh` prueba la red de verdad sin salir a Internet.
- Si `cargo` no está en PATH: `export PATH="$HOME/.cargo/bin:$PATH"`.

## Qué no repetir

| Historia | Evidencia y decisión |
|---|---|
| R-09 / correo | Cerrada en `99fff29`. Incluida en esta rama. |
| R-10 / tablas PDF | `68463d6`, CI verde. Factura 5×4, números alineados a la derecha y prosa sin falso positivo. 18 comparaciones de compatibilidad y banco de 14 casos sin regresiones. |
| R-06 / terminal | `7cce90f`, CI verde. Ya existe la prueba PTY de ambas rutas stdin. |
| R-11 / MCP | Cerrada el 2026-12-10. Cuatro pruebas stdio y aceptación manual en Claude Desktop. `~/.cargo/bin/tamiz` ya incluye `mcp` desde el 2026-12-10. |
| R-12 / AST y R-13 / OCR | Aplazadas. Las condiciones para retomarlas están en el roadmap. SQLite y diff son rumbo futuro, no trabajo iniciado. |
| R-02 / fuzzing | **Última en la cola por decisión expresa del usuario.** No relanzar campañas ni bloquear R-15. Ocho campañas terminaron sin aprobar; resultados y límites de la evidencia en `docs/ROADMAP.md`. |

**Preferencias del usuario:** avanzar entre tareas, mantener trazabilidad y
subir commits revisados a ramas de GitHub sin forzar ni fusionar `master`.
Cuando puedas elegir modelo, nunca uno de frontera. No autorizar pagos ni
activar proveedores facturados. Desde el 2026-12-10, usar subagentes con modelos
económicos para investigar, verificar y revisar cuando aceleren el trabajo.
