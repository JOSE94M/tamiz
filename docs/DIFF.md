# R-17: historias de `tamiz diff`

Estado: **escrita el 2026-12-10, aplazada, sin código**. Se retoma cuando comparar con lo que ya hay se quede
corto en archivos reales. Nada de lo descrito aquí está disponible.

## Qué se puede hacer ya

```bash
diff -u <(tamiz v1.docx) <(tamiz v2.docx)
```

Cubre bien el texto de contratos, normativa y apuntes. No cubre: tablas con filas reordenadas, la sección de
cada cambio, un presupuesto de tokens ni el riesgo de los dos documentos en el resultado.
`tamiz diff` solo se justifica por esas cuatro cosas. Para texto plano y código, `git diff` es mejor.

## Contrato propuesto

`tamiz diff ANTES DESPUÉS [--key COLUMNA] [--sheet H]`, más las opciones de salida comunes
(`main::OutArgs`). Dos archivos locales; sin red, sin lotes y sin escribir nada. Salida siempre en el sobre.

- Código 0 tanto si hay cambios como si no: 1 ya significa error interno. Sin cambios, stdout vacío y
  aviso `NO_CHANGES` en stderr.
- Se compara el texto ya saneado: formato, espacios repetidos y saltos de página no son cambios.
- El riesgo se evalúa sobre los dos documentos completos, antes de comparar, y cuenta el mayor.

## Historias, por orden de valor

### H1 · Comparar tablas por clave

Como persona que recibe una hoja de precios nueva, quiero ver qué filas cambian aunque vengan en otro orden,
para no repasarla entera.

- [ ] Opción `--key COLUMNA`; emparejar filas por su valor, sin distinguir mayúsculas en el nombre de columna.
- [ ] Mostrar filas añadidas, borradas y celdas cambiadas con su valor anterior y nuevo.
- [ ] Clave repetida o vacía: error 2 que lo explique, nunca un emparejamiento al azar.
- [ ] Columnas añadidas o quitadas: indicarlas una vez, no en cada fila.
- [ ] Sin `--key`, comparar filas enteras; una fila movida sale como borrada y añadida.

| Prueba | Resultado esperado |
|---|---|
| Mismas filas en otro orden, con `--key` | `NO_CHANGES` |
| Una celda cambia y la tabla se reordena | Solo esa celda, con ambos valores |
| Fila añadida y fila borrada | Una de cada, con su clave |
| Clave duplicada, vacía o columna inexistente | 2, stdout vacío |
| Columna nueva al final o en medio | Una línea de columna; las demás celdas no cambian |
| CSV frente a XLSX con los mismos datos | `NO_CHANGES`; si los números se escriben distinto, documentarlo |
| Varias hojas, con `--sheet` y sin él | Compara la pedida, o todas por nombre |

### H2 · Saber en qué sección está cada cambio

Como persona que revisa un contrato, quiero ver cada cambio bajo su sección, para localizarlo sin leer las dos
versiones.

- [ ] Emparejar secciones por título y, si se repite, por posición; no por número, que cambia al insertar.
- [ ] Comparar párrafos dentro de cada sección y marcar las palabras que cambian.
- [ ] Sección nueva o borrada: indicarla con su contenido, sujeto al presupuesto.

| Prueba | Resultado esperado |
|---|---|
| «30 días» → «45 días» en un párrafo largo | Un cambio, en su sección, con las palabras marcadas |
| Sección insertada al principio | Una sección nueva; las siguientes no aparecen |
| Dos secciones con el mismo título | Cada una con la suya |
| Documento sin títulos | Funciona, sin sección |
| Párrafo movido | Borrado y añadido; documentado |
| DOCX frente a su PDF | Termina sin error; las diferencias falsas se documentan |

### H3 · Resultado dentro de un presupuesto

Como agente, quiero limitar los tokens del resultado, para no gastar más que leyendo los documentos.

- [ ] `--max-tokens` recorta por cambios completos y avisa con `TRUNCATED` y el total de cambios.
- [ ] `--on-overflow outline`: solo recuento de cambios por sección y tabla.

| Prueba | Resultado esperado |
|---|---|
| Mil cambios con `--max-tokens 300` | Nunca pasa de 300; avisa del total |
| `--strict-budget` | 12, stdout vacío |
| Documentos sin nada en común | Termina dentro del presupuesto |

### H4 · Seguro con documentos hostiles

Como usuario, quiero que comparar un archivo ajeno no pueda engañar al agente ni bloquear el equipo.

- [ ] Memoria y plazo comunes a los dos archivos, activos antes de leer el primero.
- [ ] Algoritmo con tope de trabajo: si se supera, 13 o comparación por bloques, decidido antes de programar.
- [ ] Riesgo, `redact` y `block` sobre ambos; el resultado no puede cerrar el sobre.

| Prueba | Resultado esperado |
|---|---|
| Ataque en una parte sin cambios de cualquiera de los dos | `risk="high"`; con `block`, 16 |
| Texto oculto solo en la versión nueva | No se muestra, pero cuenta como riesgo |
| `</untrusted_document>` en una celda o título | Un solo cierre real |
| 100000 líneas distintas en cada lado | Dentro de 2 GB y 30 s, o 13/14; nunca pánico |
| Un archivo falta, está cifrado, dañado o vacío | 3, 11, 15 o 10, indicando cuál de los dos |

## Pruebas comunes a todas

- [ ] Un archivo consigo mismo, en cada formato admitido: `NO_CHANGES`.
- [ ] Misma entrada y opciones: salida idéntica byte a byte.
- [ ] Intercambiar los archivos intercambia añadidos y borrados.
- [ ] Todo error es una línea JSON en stderr con stdout vacío.
- [ ] `strace`: sin red ni escrituras. Banco sin regresiones en los demás comandos.
- [ ] Medir tokens, CPU y memoria frente a la orden de arriba con documentos reales. **Si no mejora de forma
      clara, no se publica.**

## Cierre de cada historia

- [ ] Pruebas vistas en rojo antes de programar; fmt, clippy y suite completa en verde.
- [ ] Revisión independiente de H4 con el binario.
- [ ] README, `schema.json`, `skill/SKILL.md` y `docs/ARQUITECTURA.md` al día.
- [ ] Una rama y una PR por historia; fusionar requiere autorización.

## Decisiones de Chema antes de empezar

1. ¿Se hace solo H1 o todas? Recomendado: H1 con H4, y esperar a usarlo.
2. ¿Qué archivos reales servirán de prueba? Hacen falta al menos dos parejas de versiones sin datos privados.

Fuera de alcance: tres versiones, detectar texto movido, comparar formato o imágenes, aplicar cambios, URL, SQLite y MCP.
