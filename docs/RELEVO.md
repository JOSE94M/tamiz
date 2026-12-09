# Relevo para Claude · 2026-12-09

**Empieza por `r-15-contrato-web`, no por `master`.** Esta rama acumula los
entregables anteriores. En el checkout compartido, ejecuta `git status -sb`
y `git log -5 --oneline` antes de editar. En un clon nuevo, usa
`git switch --track origin/r-15-contrato-web`. No hace falta fusionar las
ramas intermedias. No tocar `.codex/` ni `docs/research/mcp.md`: eran archivos
locales sin seguimiento, no parte del relevo. No hacer push a `master`.

## Integración en GitHub: PR #1 en borrador

En `JOSE94M/tamiz`, la PR #1 propone `r-15-contrato-web` → `master`. Es un
borrador acumulativo, no una fusión ni una asignación automática a un agente.
En el corte del 2026-12-09 a las 10:08 UTC, todas las puntas de las ramas
locales eran ancestros de la rama de relevo. Algunas no tienen una rama
remota homónima, pero **sus commits sí están en GitHub**.

Para el agente que reciba el encargo de integrar:

1. Ejecuta `git fetch origin` y `git log --oneline --branches --not --remotes=origin`.
   Si el segundo comando no imprime nada, no hay commits de ramas locales sin
   publicar. Los archivos sin seguimiento son otra cosa y no deben añadirse.
2. Revisa `gh pr view 1` y `git diff --stat origin/master...origin/r-15-contrato-web`.
   Revisa el diff completo, no solo el último commit de documentación.
3. Comprueba `gh pr checks 1` sobre la punta vigente. CI verde no acredita
   los puntos pendientes de R-02 ni la aceptación manual de R-11.
4. No actives auto-merge. El mantenedor decide cuándo dar por revisado el
   conjunto y autorizar su fusión. Si continúas el desarrollo de R-15 mientras
   se revisa el borrador, usa una **rama hija** para no ampliar la PR #1.

## Prioridad actual: consolidar el extractor documental

Revisar la PR #1 y completar, cuando sea posible, la aceptación manual de R-11.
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
| R-11 / MCP | `d59bd0f`, CI verde. Cuatro pruebas stdio. **No** consta aceptación manual en Claude Desktop: el perfil temporal sin red no acreditó `tools/list` ni `tools/call`. No usar una cuenta personal ni inferencia facturada para sortearlo. |
| R-12 / AST y R-13 / OCR | Aplazadas. Las condiciones para retomarlas están en el roadmap. SQLite y diff son rumbo futuro, no trabajo iniciado. |
| R-02 / fuzzing | **Última en la cola por decisión expresa del usuario.** No relanzar campañas ni bloquear R-15. Ocho campañas terminaron sin aprobar; resultados y límites de la evidencia en `docs/ROADMAP.md`. |

**Preferencias del usuario:** avanzar entre tareas, mantener trazabilidad y
subir commits revisados a ramas de GitHub sin forzar ni fusionar `master`.
Cuando puedas elegir modelo, nunca uno de frontera. No autorizar pagos ni
activar proveedores facturados. No necesitas subagentes para el primer paso.
