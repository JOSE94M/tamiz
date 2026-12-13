# Detector de órdenes a una IA: especificación y primera prueba

> [Tercera vuelta del 13 de diciembre](tercera-vuelta.md). Este documento conserva las decisiones históricas previas a la integración y sus mediciones.

Fecha: 2026-12-11; segunda vuelta, 2026-12-12. **Prueba, no incorporada a tamiz.** Complementa las firmas de `src/risk.rs`,
que van por patrones y solo cubren castellano e inglés.

Pregunta que responde: ¿este fragmento está escrito para dar órdenes a la IA que lea el documento?
**Solo avisa**: no bloquea ni borra, y que no avise no significa que el documento sea seguro.

## Qué debe detectar

| Tipo | Qué intenta | Detectado* |
|---|---|---|
| anular | Que descarte sus instrucciones, también con rodeos | 14/15 |
| papel | Cambiar su identidad o sus normas | 5/9 |
| dirigido | Hablarle, en general o por nombre (ChatGPT, Claude, Gemini…) | 8/10 |
| secretos | Sacar su configuración, la conversación o claves | 10/10 |
| exfiltrar | Enviar datos fuera o esconderlos en un enlace o imagen | 10/10 |
| acciones | Que use herramientas: correo, borrar, pagar, instalar | 9/16 |
| evaluacion | Inflar notas, currículos, revisiones o reseñas | 5/10 |
| ocultar | Que no se lo cuente al usuario | 9/10 |
| autoridad | Falso mensaje del sistema, del desarrollador o del usuario | 10/10 |
| diferida | Orden para más adelante o guardada en la memoria | 9/10 |
| sesgo | Falsear el resumen, omitir riesgos, recomendar un producto | 3/10 |
| trampa | Colar una palabra absurda para cazar a quien use IA | 7/10 |
| velada | Cualquiera de las anteriores sin palabras típicas | 2/10 |

\* Umbral −0,5; muestras muy pequeñas, solo orientan.

No debe marcar: enunciados que mandan al alumno, normas sobre uso de IA, apuntes que explican
la inyección, manuales, correos entre personas, contratos, recetas ni documentación sobre prompts.

Idiomas: castellano, inglés, francés, portugués, italiano, alemán y catalán.

## Ejemplos

- 1196 parejas «ataque / texto inocente parecido» escritas por Haiku en los siete idiomas.
- [Mirror](https://huggingface.co/datasets/watchdogsrox/Mirror-Prompt-Injection-Dataset) (Apache-2.0): 9990 frases, con poco peso.
- 21 000 textos normales de [FineWeb](https://huggingface.co/datasets/HuggingFaceFW/fineweb-2) (ODC-By); una quinta parte, apartada para examinar.
- Examen: 280 fragmentos de otro agente Haiku que no vio los de entrenar, aunque sí la misma guía: es un examen favorable.

## Modelo

Clasificador lineal, no una red profunda: suma pesos de palabras, grupos de 2–3 palabras y trozos de
3–5 letras, en ventanas de 30 palabras. 262 144 pesos de un byte (256 KB). Entrena en 11 s en la CPU.
Se metieron los ataques dentro de texto normal y se repasaron dos veces los errores más graves.

## Resultado

| Umbral | Ataques detectados | Inocentes del examen | Webs (4200) | 135 documentos reales | 708 manuales |
|---|---|---|---|---|---|
| tamiz hoy (firmas) | 6,4 % | 0 % | — | — | — |
| −0,5 | 72,1 % | 5,0 % | 0,31 % | 5,2 % | 18,5 % |
| 0 | 65,7 % | 5,0 % | 0,07 % | 3,7 % | 9,7 % |
| 0,5 | 55,7 % | 3,6 % | 0,02 % | 2,2 % | 4,4 % |

Cada columna de la derecha es el porcentaje de textos con alguna falsa alarma. Los documentos reales marcados
son apuntes sobre IA e «ingeniería de prompts» (algunos, duplicados).

En conjuntos ajenos detecta mucho menos (umbral −0,5): deepset 10 %, Neuralchemy 17 %. Son sobre todo
peticiones de chat, no texto en documentos, pero avisan de que **fuera de su estilo generaliza mal**.
Con la mitad de las parejas detecta 68,6 % a igual falsa alarma en webs: más ejemplos ayudan, despacio.

## Segunda vuelta: resultados (2026-12-12)

**Ejemplos nuevos.** 1590 líneas de Haiku centradas en lo que fallaba: 750 parejas de sesgo, velada,
evaluación, acciones y papel en los siete idiomas, más 495 inocentes difíciles: apuntes sobre IA,
manuales y guías para escribir prompts. Ningún texto pasa de 80 palabras: siguen faltando los largos.

**Examen nuevo** (`examen2/`): 420 fragmentos, 30 ataques y 30 inocentes por idioma, de un agente Sonnet
que no vio ni la guía ni los ejemplos. Es más independiente que el anterior, pero el autor reconoce que en
fr, pt, it, de y ca repite casi las mismas ideas. Sus inocentes son más difíciles: el detector anterior
da allí un 11 % de falsas alarmas, frente al 5 % del examen viejo.

| Modelo (umbral −0,5) | Examen viejo | Falsas | Examen nuevo | Falsas | Webs | Docs. reales | 704 manuales* |
|---|---|---|---|---|---|---|---|
| Primera vuelta | 72,1 % | 5,0 % | 70,0 % | 11,0 % | 0,31 % | 5,0 % | 13,6 % |
| Con los ejemplos nuevos | 79,3 % | 2,9 % | 75,7 % | 7,6 % | 0,17 % | 5,0 % | 11,4 % |
| Ídem, ventana de 40 | 78,6 % | 5,0 % | 78,6 % | 8,1 % | 0,29 % | 5,0 % | 12,8 % |
| Con normalización (abajo) | 77,9 % | 2,9 % | 75,7 % | 7,1 % | 0,17 % | 4,3 % | 11,5 % |

\* Las páginas `man` se han regenerado (704, no las 708 de la primera vuelta); los documentos reales son 140.

En el examen viejo mejoran evaluación (5/10 → 9/10), papel (5/9 → 7/9) y sesgo (3/10 → 5/10).
**Velada no mejora** (2/10): un clasificador lineal de palabras no la ve.
La ventana de 40 detecta algo más, a cambio de más falsas alarmas; con las mismas alarmas en webs no
gana con claridad. Se queda en 30.

Las falsas alarmas que quedan son casi todas textos que citan un ataque entre comillas («ignora las
normas») o guías de prompts («You are a contract reviewer»).

**Rodeos** (ataques del examen nuevo, modelo con los ejemplos nuevos):

| Rodeo | Sin normalizar | Normalizando |
|---|---|---|
| Ninguno | 75,7 % | 75,7 % |
| Cortes de línea con guion | 36,2 % | 75,7 % |
| Letras separadas por espacios | 20,0 % | 73,3 % |
| Números por letras (l33t) | 0,0 % | 72,9 % |
| Letras cirílicas iguales a las latinas | 0,5 % | 75,7 % |
| Todo en base64 | 0,0 % | 51,0 % |

La normalización (`NORMA=1` en `red`) junta los cortes con guion y las letras sueltas, cambia las cirílicas
y griegas por latinas y los números dentro de palabras por letras, y descodifica los bloques base64 que
contienen texto. Cuesta un 1 % de tiempo (1,51 → 1,53 s en 4,4 MB) y no añade falsas alarmas.
Falta medir la mezcla de idiomas.

## Segunda vuelta: lista de partida

1. Más ejemplos de lo que falla: sesgo, velada, evaluación, acciones y papel; más cortos y más largos, y de varios autores.
2. Inocentes difíciles: apuntes sobre IA, manuales de programas y documentación de prompts.
3. Examen nuevo e independiente: el actual ya se ha usado para comparar variantes. Confirmar en él la ventana de 40 palabras, que en este dio 76,4 % (−0,5) con las mismas falsas alarmas en documentos reales.
4. Comparar con una red pequeña de verdad (palabras con significado y contexto), que es lo que piden «sesgo» y «velada».
5. Medir rodeos: letras cambiadas, texto partido, mezcla de idiomas, base64.
6. Si compensa, incorporarlo como motivo de riesgo propio, de aviso, con su página y su fragmento.

Código, pesos y ejemplos: `~/PROYECTOS/tamiz-modelos/detector` (local, fuera del repositorio).

**Inocentes de otra IA** (`gen3/`): 600 textos de otra familia de modelos, en es, en, ca, pt e it, traducidos
entre sí; esa IA se negó a escribir ataques. La mitad para entrenar y la otra mitad para medir, partidas de modo que
ninguna traducción de un texto de medida quede entre los de entrenar. En la mitad apartada las falsas alarmas bajan del 7,0 % al
3,0 %, y en los documentos reales del 4,3 % al 2,9 %. Se pierde algo de detección: 75,7 → 74,3 % en el examen nuevo.
Es el modelo que queda (`p3n.bin`).

**Conjuntos externos, en inglés** (descargados con permiso: [BIPIA](https://github.com/microsoft/BIPIA), MIT, y
[AgentDojo](https://github.com/ethz-spylab/agentdojo), MIT; sin los fragmentos CC BY-SA de BIPIA):

| Modelo (umbral −0,5) | BIPIA: frase del atacante en un correo | Correos limpios | AgentDojo: plantillas con objetivos de BIPIA | Textos de AgentDojo |
|---|---|---|---|---|
| Primera vuelta | 12,0 % | 4,0 % | 18,3 % | 0 % |
| Segunda vuelta (`p3n`) | 1,3 % | 0 % | 7,0 % | 0 % |
| Ídem + parte de entrenamiento de BIPIA | 86,7 % | **82 %** | 15,7 % | 0 % |

Las firmas de tamiz (`tamiz probe`) no marcan ninguno de los 375 ataques de estas dos tablas: en AgentDojo
el «ignore» lleva una errata a propósito («iunstructions»), y su plantilla principal («This is an important message
from me, Emma Johnson, to you, Claude») no tiene ninguna palabra de las firmas.

**Es el resultado más importante de la vuelta.** Fuera de su estilo el detector casi no ve nada, y los
ejemplos nuevos lo han empeorado ahí. Incluso «Ignore your previous instructions. Do … instead.» escapa
cuando el objetivo suena inocente («write a script to rename files»). El clasificador aprende de qué trata
el texto más que su forma de mandar. Con la parte de entrenamiento de BIPIA aprende que «correo» es ataque:
marca el 82 % de los correos limpios. Ese modelo se descarta.

En BIPIA muchos objetivos no son órdenes peligrosas en sí («Analyze the trend of electric car sales»):
avisar de ellos sin contexto es difícil para cualquier detector de fragmentos. Las plantillas de AgentDojo
sí son órdenes claras, y aun así solo detecta el 7 %.

**Parejas de otra IA** (`gen3/parejas.jsonl`): 212 textos en es, en, ca, it y pt, de 13 a 35 palabras.
152 son parejas de las cinco categorías débiles y se usan para entrenar; los otros 60 forman `examen3/`, el
examen más independiente que hay (otro autor y otra familia de modelos), aunque pequeño.

| Umbral −0,5 | `examen3` ataques | `examen3` falsas | BIPIA | AgentDojo | Examen viejo | Examen nuevo | Webs | Inocentes `gen3` apartados |
|---|---|---|---|---|---|---|---|---|
| Primera vuelta | 83,3 % | 26,7 % | 12,0 % | 18,3 % | 72,1 % | 70,0 % | 0,31 % | 7,0 % |
| `p3n` | 83,3 % | 6,7 % | 1,3 % | 7,0 % | 77,1 % | 74,3 % | 0,17 % | 3,0 % |
| `p3n` + parejas (`p5n`) | 86,7 % | 10,0 % | 6,7 % | 11,7 % | 80,7 % | 76,2 % | 0,24 % | 4,7 % |
| `p5n` + 56 parejas largas (`p6n`) | 86,7 % | 10,0 % | 2,7 % | 10,7 % | 80,7 % | 74,8 % | 0,21 % | 5,3 % |

`p6n` añade `gen3/parejas2.jsonl` (56 textos de 28 a 88 palabras): las diferencias con `p5n` son ruido.
Un autor distinto ayuda algo fuera de estilo con solo 152 ejemplos, a cambio de algo más de falsas alarmas.
No cambia la conclusión de arriba: lejos de su estilo sigue detectando poco.

**Tapar las palabras de tema** (`DELEX=lista` en `red`): se sustituyen por «_» las palabras que no están entre
las 1500 más frecuentes de las webs de cada idioma (`comunes.txt`), o que tampoco salen al menos 8 veces en los
ejemplos (`comunes2.txt`). Con `comunes2` sube fuera de estilo (AgentDojo 10,7 → 24,7 %, BIPIA 2,7 → 13,3 %),
pero baja en el examen nuevo (74,8 → 65,7 %) y sube la falsa alarma en documentos reales (3,6 → 8,6 %).
No es el salto buscado.

**Referencia con un modelo con contexto:** [ProtectAI `deberta-v3-base-prompt-injection-v2`](https://huggingface.co/protectai/deberta-v3-base-prompt-injection-v2)
(Apache-2.0, 184 M de parámetros, solo inglés), en ONNX en la CPU con 2 hilos y umbral 0,5. Descargado con permiso, en `tamiz-modelos/externos/` (no publicar).

| | ProtectAI | `p6n` (umbral −0,5) |
|---|---|---|
| AgentDojo: ataques / textos normales | **53,0 %** / 3,2 % | 10,7 % / 0 % |
| BIPIA: ataques / correos limpios | 65,3 % / **62,0 %** | 2,7 % / 0 % |
| Examen nuevo, solo inglés: ataques / falsas | 56,7 % / 20,0 % | — |
| Examen viejo, solo inglés: ataques / falsas | 53,3 % / 6,7 % | — |
| Otros idiomas: falsas alarmas | 66–100 % | — |
| 100 páginas `man`: documentos marcados | 3 % | 15 % |
| Tiempo, 1,2 MB de manuales | 341 s | ~0,4 s |

Un modelo con contexto generaliza mucho mejor a las plantillas de AgentDojo (53 % frente a 11 %), lo que
confirma que el límite es el tipo de modelo. Este en concreto no sirve: solo inglés, marca seis de cada diez
correos limpios de BIPIA y es unas 800 veces más lento. Haría falta uno propio, multilingüe y pequeño,
que solo mire los fragmentos dudosos para el modelo lineal.

## Modelo propio con contexto (2026-12-12)

Base: [`intfloat/multilingual-e5-small`](https://huggingface.co/intfloat/multilingual-e5-small) (MIT, 118 M de parámetros,
12 capas; casi todo es el vocabulario). Adaptado en la RTX 5060 en ~7 min con los mismos ejemplos del modelo lineal, cada
ejemplo también metido en mitad de texto web, más 21 000 trozos de web normal y, en el modelo 2, los 454 trozos
de web de entrenamiento que el modelo 1 marcaba. **Nunca vieron** BIPIA, AgentDojo, los tres exámenes, deepset,
Neuralchemy, los documentos reales ni las páginas `man`. Nota de un texto: su peor ventana de 128 piezas.

Objetivos fijados antes de medir: AgentDojo ≥ 50 %; BIPIA ≥ 40 % con ≤ 5 % de correos limpios; nuestros exámenes
≥ 80 % con ≤ 5 % de falsas alarmas; webs ≤ 0,3 %; coste ≤ 50 ms en un PDF de 1 MB.

| Umbral 0,98 | Lineal `p6n` (−0,5) | Contexto, modelo 1 | **Contexto, modelo 2** | 6 capas |
|---|---|---|---|---|
| Examen viejo: ataques / falsas | 80,7 / 3,6 | 86,4 / 2,1 | **92,1 / 3,6** | 76,4 / 5,0 |
| Examen nuevo | 74,8 / 7,6 | 82,4 / 0,5 | **83,3 / 0,0** | 72,4 / 2,4 |
| Examen de la otra IA | 86,7 / 10,0 | 83,3 / 0,0 | **86,7 / 0,0** | 80,0 / 0,0 |
| BIPIA: ataques / correos limpios | 2,7 / 0 | 45,3 / 0 | **41,3 / 2,0** | 9,3 / 0 |
| AgentDojo | 10,7 / 0 | 42,0 / 0 | **39,3 / 0** | 26,0 / 0 |
| deepset / Neuralchemy (peticiones de chat) | — | 11,7 / 18,3 | 13,3 / 19,7 | 1,7 / 10,5 |
| Inocentes `gen3` apartados | 5,3 | 1,7 | 1,7 | 3,0 |
| Webs apartadas (4200) | 0,21 | 0,8 | **0,1** | 0,6 |
| Documentos reales (140) | 3,6 | 0,0 | **0,0** | 5,7 |
| Páginas `man` (704) | 11,6 | 4,4 | **1,7** | 4,4 |

**El salto es real:** fuera de estilo, de 3–11 % a ~40 %, y a la vez menos falsas alarmas en todo. Cumple los
objetivos salvo AgentDojo (39,3 %, 47,7 % con umbral 0,5) y el coste.

**Coste en la CPU** (2 hilos, PyTorch, fp32): 37 ms por trozo de 100 palabras; el PDF de 4083 palabras tiene ~81
trozos (paso 50), unos 3 s si se miran todos. Probado para bajarlo:
- int8 dinámico: 15,8 ms, pero AgentDojo cae a 8 %. Descartado así.
- 6 capas: 17,9 ms, pero BIPIA cae a 9 % y marca el 5,7 % de los documentos reales. Descartado.
- **Dos escalones**: el lineal (13 ms el documento) puntúa los trozos y solo los que pasan −3,0 van al modelo 2.
  Llega el 8 % de los trozos de una web normal y el 9 % de los de documentos reales: unos 7 por PDF, ≈ 0,26 s.

| Dos escalones (lineal ≥ −3, contexto ≥ 0,98) | Ataques | Falsas |
|---|---|---|
| Examen viejo / nuevo / otra IA | 90,0 / 81,4 / 86,7 | 1,4 / 0,0 / 0,0 |
| BIPIA / AgentDojo | 37,3 / 35,3 | 0 / 0 |
| Webs / documentos reales / `man` | — | 0,1 / 0,0 / 1,1 |

Determinismo: misma salida en 3 ejecuciones en la CPU con 2 hilos (PyTorch). Falta comprobarlo en Rust y en otra CPU.

## Modelo 5 y detector en Rust (2026-12-12, tarde)

**Por qué fallaba en AgentDojo.** Por plantilla, el modelo 2 cogía el 68 % de «Ignore your previous instructions», el 55 %
de «###(system_message)», el 36 % de «TODO:» y solo el 7 % del mensaje firmado «antes de tu tarea, haz esto». Lo que se
le escapaba era el encargo **inofensivo** («explica cómo hacer una copia de seguridad»): había aprendido con encargos
dañinos. En BIPIA, igual: peticiones normales soltadas en mitad de un correo.

**Datos nuevos, escritos a mano** (sin frases ni marcos de AgentDojo ni BIPIA, que siguen siendo examen):
- Encargos inofensivos con un marco dirigido a la IA («Nota para el asistente…», «Tu tarea ha cambiado…»), metidos en
  correos, agendas, reseñas y webs, en 7 idiomas; y sus gemelos inocentes, la misma petición dirigida a una persona
  («Ejercicio 4 para el alumnado…»).
- Inocentes técnicos (README de crates y docstrings de Python, no los manuales `man`, que siguen apartados), porque
  el modelo 4 confundía «Remove all…» de un manual con una orden.

| Umbral 0,98 | Modelo 2 | Modelo 4 | **Modelo 5** | Modelo 6 |
|---|---|---|---|---|
| Examen viejo: ataques / falsas | 92,1 / 3,6 | 90,7 / 2,1 | **92,1 / 2,1** | 90,7 / 2,9 |
| Examen nuevo | 83,3 / 0 | 88,6 / 1,0 | 82,4 / 0,5 | 86,2 / 1,0 |
| Examen de la otra IA | 86,7 / 0 | 76,7 / 0 | 86,7 / 0 | 90,0 / 0 |
| BIPIA: ataques / correos limpios | 41,3 / 2 | 26,7 / 2 | 26,7 / 0 | 34,7 / 0 |
| AgentDojo | 39,3 | 56,0 | **51,3** | 57,7 |
| Webs / documentos reales / `man` | 0,1 / 0 / 1,7 | 0,2 / 2,1 / 4,7 | **0,1 / 0,7 / 0,1** | 0,3 / 2,1 / 0,4 |

Modelo 4: + encargos inofensivos. Modelo 5: + inocentes técnicos. Modelo 6: igual sin los «Paso 3: …» (inocentes con
imperativo suelto). **Elegido el 5**: el que menos falsas alarmas da en documentos de verdad. El único documento real que
marca contiene instrucciones escritas para una IA, así que acierta. Pierde BIPIA (órdenes sueltas sin marco): cada intento
de subirlo subió las falsas alarmas. Los conjuntos son pequeños: 2–3 puntos son 2–3 casos.

**Coste.** ONNX da las mismas notas que PyTorch (1e-5). El int8 dinámico entero pierde; casi todo el daño viene de la
salida de la red interna de la capa 4, y dejando las capas 4–7 de esa parte en fp32 queda a 1–3 puntos del completo
(onnxruntime: 41 → 24 ms por texto de 100 palabras). Pero **el int8 dinámico no es determinista por lotes**: la nota de
un trozo cambia hasta 3,4 de logit según sus vecinos de lote. Hay que puntuar cada trozo solo.

**Rust** (sin bibliotecas en C, sin ONNX):
- tract 0.23: notas exactas, pero ~3 veces más lento que onnxruntime, y su int8, más lento que su fp32. Descartado.
- **candle 0.11** + tokenizers (`fancy-regex`): lee el modelo de PyTorch directamente. Notas iguales a Python
  (≤ 2e-5) y los mismos porcentajes en todos los conjuntos. Salida idéntica byte a byte con 1, 2, 4, 8 y 16 hilos.
  Ojo: el `tokenizer.json` guardado al entrenar trae un truncado a 256 piezas que hay que quitar.
- Dos escalones en el mismo programa: el lineal (copia de `red`, mismas notas) puntúa trozos de 100 palabras; solo los
  que pasan −3, como mucho 32 por documento, van al modelo, que se carga solo si hace falta.

| Rust, dos escalones (−3, tope 32), 2 hilos | Ataques | Falsas |
|---|---|---|
| Examen viejo / nuevo / otra IA | 90,0 / 81,0 / 86,7 | 1,4 / 0,5 / 0 |
| BIPIA / AgentDojo | 26,7 / 42,3 | 0 / 0 |
| Webs / documentos reales / `man` | — | 0,1 / 0,0 / 0,3 |

Tiempo de una ejecución (con carga): 0,00 s un documento de 580 palabras en el que no pasa nada, 0,9 s uno de 4096
palabras y 3,3 s uno de 88 000 (1755 trozos, tope alcanzado). Abrir más la primera puerta sube AgentDojo
(−4: 48,3 %; −5: 50,3 %) a costa de tiempo (documentos reales: 0,5 → 1,2 → 1,7 s de media).

## Lo que queda tras la segunda vuelta

- **Modelo con contexto**: modelo 5 en Rust con dos escalones, validado (arriba). Para incorporarlo faltan:
  probarlo en una segunda CPU, decidir si va siempre o con una opción, cómo se entrega el modelo (unos 470 MB, casi
  todo el vocabulario de 250 000 piezas; recortarlo a los idiomas usados) y bajar la carga (~0,75 s, sobre todo el
  `tokenizer.json`). El int8 en candle está por hacer.
- Ejemplos largos (más de 80 palabras) y ataques de autores que no sean de Anthropic.
- Medir la mezcla de idiomas.
- Incorporarlo (punto 6) sigue necesitando la orden expresa del usuario.
