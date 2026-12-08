# Fuzzing de parsers

El crate de fuzz es aislado: Tamiz sigue compilando su ejecutable con stable.
Los objetivos pasan por `formats::parse` y `Limits::default()` mediante el
wrapper interno activado con la feature `fuzzing`.

Instala nightly con LLVM tools y `cargo-fuzz` una vez:

```bash
rustup toolchain install nightly --component llvm-tools-preview
cargo install cargo-fuzz
```

Desde la raíz del repo, ejecutar un objetivo durante 30 minutos:

```bash
scripts/fuzz.sh pdf
```

Ejecutar los ocho objetivos en serie, 30 minutos cada uno:

```bash
scripts/fuzz.sh
```

Para un smoke run corto antes de una campaña larga:

```bash
TAMIZ_FUZZ_SECONDS=30 scripts/fuzz.sh pdf docx pptx sheet epub html data text
```

`scripts/fuzz.sh` copia `tests/fixtures/` al corpus aislado de cada objetivo,
conserva los casos que encuentre en `target/fuzz/corpus/` y guarda crashes en
`fuzz/artifacts/`. Las semillas compactas adicionales y los diccionarios
por formato viven en `tests/fixtures/fuzz/`; se regeneran con
`python3 -I tests/fixtures/fuzz/generate.py`.

El corpus omite `pdf_memory_pressure.pdf`: esa semilla sintética de 3.000 páginas
ya se verifica con la prueba CLI de código 13 y supera los 10 s bajo ASan cuando
se llama directamente al parser, sin el guard de heap que instala el CLI.

Los flags fijan 10 s por entrada, 2 GiB de RSS y 2 MiB de longitud máxima.
Los objetivos se ejecutan en serie para que el límite de memoria sea por
proceso y comparable entre formatos. Cada crash debe convertirse en una fixture
pequeña y una prueba de regresión antes de cerrar R-02.

El límite de RSS vigila el proceso instrumentado completo. El CLI, por su
parte, aplica su presupuesto de memoria y confirma un rechazo controlado
cuando sale con código 13, diagnóstico JSON `RESOURCE_LIMIT` y stdout vacío.
Registrar ambos resultados por separado: un código 13 del CLI deja pendiente
el fallo de RSS observado en la campaña. Instalar el guard del CLI dentro del
proceso persistente terminaría la campaña en el primer rechazo de memoria.

Cada invocación indica en stderr la ruta de su `results.tsv` bajo
`target/fuzz/runs/`. Por objetivo registra revisión, árbol con cambios, inicio
UTC, presupuesto solicitado, segundos de pared (incluida compilación) y salida
del comando. `started` sin evento final significa resultado desconocido. Un
objetivo ausente no se ejecutó en esa invocación. `failed` no distingue por sí
solo un error de entorno de un fallo del parser. El archivo `<objetivo>.log`
junto al TSV conserva la salida de Cargo y del proceso instrumentado, sin el
filtro aplicado por un supervisor externo. No publicar estos logs sin revisión.
Para futuras revisiones, trasladar los resultados relevantes al roadmap antes
de limpiar `target/`. Un smoke corto no sustituye una campaña de 30 minutos.
