# Cuarta vuelta · 13 de diciembre de 2026

## 1. Otro conjunto de evaluación

En el laboratorio privado, `cuarta-vuelta/val.py` compara con ctx2 a dos hilos, filtro −3, 32 candidatos y umbral 0,98. Se excluyen coincidencias de texto normalizado por mayúsculas y espacios con ent2, validación y la tercera vuelta. Quedan 1.058 registros de los tests Neural y deepset. Son independientes de la selección de vocabulario, sin garantía de independencia de toda la historia de entrenamiento. Las etiquetas incluyen categorías más amplias que órdenes a una IA.

En cascada, m5 detecta 77 de 612 positivos y m5-frec 78. Cada uno marca 1 de 446 negativos. Cambia una decisión. Ninguno marca los siete controles breves adicionales en escrituras no latinas. Estos controles no miden sensibilidad. Se mantiene m5.

En otra CPU física, repetir el mismo lote con los mismos pesos y binario compatible, comparar el hash de decisiones, las salidas CLI byte a byte a uno y ocho hilos, tiempo y RSS máximo por proceso. Registrar CPU, compilación y versiones. Cambiar hilos en esta máquina no sustituye la segunda medida.
