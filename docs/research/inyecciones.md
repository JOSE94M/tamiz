# Detector de órdenes a una IA: especificación y primera prueba

Fecha: 2026-12-11. **Prueba, no incorporada a tamiz.** Complementa las firmas de `src/risk.rs`,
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

## Segunda vuelta

1. Más ejemplos de lo que falla: sesgo, velada, evaluación, acciones y papel; más cortos y más largos, y de varios autores.
2. Inocentes difíciles: apuntes sobre IA, manuales de programas y documentación de prompts.
3. Examen nuevo e independiente: el actual ya se ha usado para comparar variantes. Confirmar en él la ventana de 40 palabras, que en este dio 76,4 % (−0,5) con las mismas falsas alarmas en documentos reales.
4. Comparar con una red pequeña de verdad (palabras con significado y contexto), que es lo que piden «sesgo» y «velada».
5. Medir rodeos: letras cambiadas, texto partido, mezcla de idiomas, base64.
6. Si compensa, incorporarlo como motivo de riesgo propio, de aviso, con su página y su fragmento.

Código, pesos y ejemplos: `~/PROYECTOS/tamiz-modelos/detector` (local, fuera del repositorio).
