#!/usr/bin/env python3
"""Banco de rendimiento de tamiz (R-01): tiempo, RSS y salida por caso.

Uso:
  python3 -I scripts/bench.py                # mide e imprime JSON en stdout
  python3 -I scripts/bench.py --save         # además reescribe docs/bench-base.json
  python3 -I scripts/bench.py --compare      # compara con la línea base; exit 1 si empeora
Opciones: --runs N (5 por defecto), --only SUBCADENA.
Variable TAMIZ_BENCH_EXTRA=dir: suma los documentos de ese directorio (no versionados).

Progreso en stderr; resultados JSON en stdout. Exit: 0 bien, 1 regresión,
2 error de preparación (falta el binario, el corpus o la línea base).
Mide con os.wait4: tiempo de pared y RSS máx. de cada proceso hijo. Se compara
el tiempo mínimo de las N ejecuciones (el menos afectado por la carga del equipo).
"""
import argparse
import hashlib
import json
import os
import platform
import resource
import statistics
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target", "release", "tamiz")
BASE = os.path.join(ROOT, "docs", "bench-base.json")
FIX = os.path.join(ROOT, "tests", "fixtures")
CORPUS = os.path.join(ROOT, "target", "bench")
TIMEOUT_S = 120
# Una regresión exige superar ambos umbrales (relativo y absoluto) para no
# confundir ruido de milisegundos con un empeoramiento.
TIME_REL, TIME_ABS = 0.10, 0.010
RSS_REL, RSS_ABS = 0.10, 2048  # KB


def cases():
    f = lambda n: os.path.join(FIX, n)
    c = lambda n: os.path.join(CORPUS, n)
    out = [
        ("schema", ["schema"]),
        ("txt", [f("text_plain.txt")]),
        ("docx", [f("docx_basic.docx")]),
        ("xlsx-small", [f("sheet_basic.xlsx")]),
        ("pdf-small", [f("pdf_structure.pdf")]),
        ("html-attack", [f("html_attack.html")]),
        ("pdf300-probe", ["probe", c("big.pdf")]),
        ("pdf300-extract", [c("big.pdf")]),
        ("pdf300-max60k", [c("big.pdf"), "--max-tokens", "60000"]),
        ("pdf300-max2k", [c("big.pdf"), "--max-tokens", "2000"]),
        ("xlsx100k-max4k", [c("big.xlsx"), "--max-tokens", "4000", "--on-overflow", "sample"]),
        ("json50k", [c("big.json")]),
        ("json50k-schema", [c("big.json"), "--schema-only"]),
        ("html5mb", [c("big.html")]),
    ]
    extra = os.environ.get("TAMIZ_BENCH_EXTRA")
    if extra:
        for name in sorted(os.listdir(extra)):
            p = os.path.join(extra, name)
            if os.path.isfile(p):
                out.append(("extra:" + name, [p]))
    return out


def run_once(args):
    t0 = time.perf_counter()
    p = subprocess.Popen([BIN] + args, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    h = hashlib.sha256()
    n = 0
    deadline = t0 + TIMEOUT_S
    for chunk in iter(lambda: p.stdout.read(1 << 16), b""):
        h.update(chunk)
        n += len(chunk)
        if time.perf_counter() > deadline:
            p.kill()
            break
    _, status, ru = os.wait4(p.pid, 0)
    p.returncode = os.waitstatus_to_exitcode(status)
    return {
        "s": time.perf_counter() - t0,
        "rss_kb": ru.ru_maxrss,
        "exit": p.returncode,
        "out_bytes": n,
        "out_sha": h.hexdigest()[:16],
    }


def measure(name, args, runs):
    rs = [run_once(args) for _ in range(runs)]
    shas = {r["out_sha"] for r in rs}
    return {
        "case": name,
        "args": [os.path.relpath(a, ROOT) if os.path.isabs(a) and a.startswith(ROOT) else a for a in args],
        "min_s": round(min(r["s"] for r in rs), 4),
        "median_s": round(statistics.median(r["s"] for r in rs), 4),
        "rss_kb": max(r["rss_kb"] for r in rs),
        "exit": rs[0]["exit"],
        "out_bytes": rs[0]["out_bytes"],
        "out_sha": rs[0]["out_sha"] if len(shas) == 1 else "NONDETERMINISTIC",
    }


def compare(results, base):
    by = {b["case"]: b for b in base["results"]}
    regressions, notes = [], []
    for r in results:
        b = by.get(r["case"])
        if not b:
            notes.append("%s: sin línea base" % r["case"])
            continue
        dt, drss = r["min_s"] - b["min_s"], r["rss_kb"] - b["rss_kb"]
        if dt > TIME_ABS and dt > b["min_s"] * TIME_REL:
            regressions.append("%s: tiempo %.3f s → %.3f s (+%.0f %%)" % (r["case"], b["min_s"], r["min_s"], 100 * dt / b["min_s"]))
        if drss > RSS_ABS and drss > b["rss_kb"] * RSS_REL:
            regressions.append("%s: RSS %d KB → %d KB (+%.0f %%)" % (r["case"], b["rss_kb"], r["rss_kb"], 100 * drss / b["rss_kb"]))
        if r["exit"] != b["exit"]:
            regressions.append("%s: código de salida %d → %d" % (r["case"], b["exit"], r["exit"]))
        if r["out_sha"] == "NONDETERMINISTIC":
            regressions.append("%s: salida no determinista entre ejecuciones" % r["case"])
        elif r["out_sha"] != b["out_sha"]:
            notes.append("%s: la salida cambió (%d → %d bytes); confirmar que es intencionado" % (r["case"], b["out_bytes"], r["out_bytes"]))
        if dt < -TIME_ABS and -dt > b["min_s"] * TIME_REL:
            notes.append("%s: mejora de tiempo %.3f s → %.3f s" % (r["case"], b["min_s"], r["min_s"]))
        if drss < -RSS_ABS and -drss > b["rss_kb"] * RSS_REL:
            notes.append("%s: mejora de RSS %d KB → %d KB" % (r["case"], b["rss_kb"], r["rss_kb"]))
    return regressions, notes


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--only")
    ap.add_argument("--save", action="store_true")
    ap.add_argument("--compare", action="store_true")
    a = ap.parse_args()

    if not os.access(BIN, os.X_OK):
        print("falta %s: ejecuta `cargo build --release --locked`" % BIN, file=sys.stderr)
        return 2
    gen = subprocess.run([sys.executable, "-I", os.path.join(ROOT, "scripts", "bench_corpus.py"), CORPUS], stdout=subprocess.DEVNULL)
    if gen.returncode != 0:
        print("no se pudo generar el corpus", file=sys.stderr)
        return 2
    base = None
    if a.compare:
        try:
            with open(BASE) as f:
                base = json.load(f)
        except OSError:
            print("falta %s: ejecuta primero con --save" % BASE, file=sys.stderr)
            return 2

    todo = [c for c in cases() if not a.only or a.only in c[0]]
    results = []
    for i, (name, args) in enumerate(todo, 1):
        print("[%d/%d] %s" % (i, len(todo), name), file=sys.stderr, flush=True)
        results.append(measure(name, args, a.runs))

    report = {
        "machine": {"cpus": os.cpu_count(), "system": platform.system(), "python": platform.python_version()},
        # El hijo hereda en ru_maxrss la RSS de este proceso antes del exec:
        # por debajo de este suelo la RSS medida no es la del binario.
        "rss_floor_kb": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        "runs": a.runs,
        "results": results,
    }
    print(json.dumps(report, ensure_ascii=False, indent=1))

    if a.save:
        with open(BASE, "w") as f:
            json.dump(report, f, ensure_ascii=False, indent=1)
            f.write("\n")
        print("línea base guardada en %s" % os.path.relpath(BASE, ROOT), file=sys.stderr)

    if base:
        regressions, notes = compare(results, base)
        for n in notes:
            print("nota: " + n, file=sys.stderr)
        for r in regressions:
            print("REGRESIÓN: " + r, file=sys.stderr)
        print("%d casos, %d regresiones, %d notas" % (len(results), len(regressions), len(notes)), file=sys.stderr)
        return 1 if regressions else 0
    print("%d casos medidos" % len(results), file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
