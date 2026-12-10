#!/usr/bin/env python3
"""Genera el corpus sintético del banco (R-01) en target/bench/ (sin dependencias).

Uso: python3 -I scripts/bench_corpus.py [DIR]
Determinista: misma versión del script → mismos bytes. Si un archivo ya existe
con el tamaño esperado no se regenera.
"""
import json
import os
import random
import sys
import zipfile
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "target", "bench")

VOCAB = (
    "el la de que y en un una por con para los las del se no al lo como más pero sus "
    "contrato cláusula proveedor cliente plazo pago factura importe servicio entrega "
    "datos sistema módulo informe análisis resultado tabla sección anexo norma riesgo "
    "the of and to in is for on with as by data report system value table section"
).split()


def words(rng, n):
    return " ".join(rng.choice(VOCAB) for _ in range(n))


def pdf(path, pages=300):
    rng = random.Random(1)
    objs = {3: b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"}
    kids, n = [], 10
    for p in range(1, pages + 1):
        lines = []
        y = 750
        if p % 3 == 1:
            lines.append((16, "%d. Capitulo %d" % (p // 3 + 1, p // 3 + 1)))
        for _ in range(40):
            lines.append((10, words(rng, 12)))
        body = bytearray()
        for size, s in lines:
            t = s.encode("cp1252", "replace").replace(b"\\", b"\\\\").replace(b"(", b"\\(").replace(b")", b"\\)")
            body += b"BT /F1 %d Tf 50 %d Td (" % (size, y) + t + b") Tj ET\n"
            y -= size + 6
        data = zlib.compress(bytes(body), 6)
        objs[n + 1] = b"<< /Length %d /Filter /FlateDecode >>\nstream\n" % len(data) + data + b"\nendstream"
        objs[n] = (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents %d 0 R "
            b"/Resources << /Font << /F1 3 0 R >> >> >>" % (n + 1)
        )
        kids.append(n)
        n += 2
    objs[2] = b"<< /Type /Pages /Kids [%s] /Count %d >>" % (b" ".join(b"%d 0 R" % k for k in kids), len(kids))
    objs[1] = b"<< /Type /Catalog /Pages 2 0 R >>"
    out = bytearray(b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n")
    offs = {}
    for num in sorted(objs):
        offs[num] = len(out)
        out += b"%d 0 obj\n" % num + objs[num] + b"\nendobj\n"
    size = max(objs) + 1
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % size
    for i in range(1, size):
        out += (b"%010d 00000 n \n" % offs[i]) if i in offs else b"0000000000 65535 f \n"
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (size, xref)
    write(path, bytes(out))


def xlsx(path, rows=100_000):
    rng = random.Random(2)
    sheet = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
             '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>']
    head = ["id", "cliente", "concepto", "importe", "unidades"]
    sheet.append("<row>" + "".join('<c t="inlineStr"><is><t>%s</t></is></c>' % h for h in head) + "</row>")
    for i in range(1, rows + 1):
        sheet.append(
            '<row><c><v>%d</v></c><c t="inlineStr"><is><t>%s</t></is></c>'
            '<c t="inlineStr"><is><t>%s</t></is></c><c><v>%.2f</v></c><c><v>%d</v></c></row>'
            % (i, words(rng, 2), words(rng, 4), rng.uniform(1, 9999), rng.randint(1, 500))
        )
    sheet.append("</sheetData></worksheet>")
    files = {
        "[Content_Types].xml": '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
        '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>',
        "_rels/.rels": '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": '<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Ventas" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
        "xl/worksheets/sheet1.xml": "".join(sheet),
    }
    tmp = path + ".tmp"
    with zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED) as z:
        for name, text in files.items():
            info = zipfile.ZipInfo(name, date_time=(2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, text)
    os.replace(tmp, path)


def json_records(path, n=50_000):
    rng = random.Random(3)
    recs = [
        {"id": i, "nombre": words(rng, 2), "activo": i % 3 != 0, "precio": round(rng.uniform(1, 999), 2),
         "etiquetas": [rng.choice(VOCAB) for _ in range(3)], "direccion": {"calle": words(rng, 3), "cp": "%05d" % rng.randint(1000, 52999)}}
        for i in range(n)
    ]
    write(path, json.dumps(recs, ensure_ascii=False).encode())


def html(path, sections=1200):
    rng = random.Random(4)
    parts = ["<!DOCTYPE html><html><head><title>Manual</title><style>p{margin:0}</style></head><body>"]
    for s in range(1, sections + 1):
        parts.append("<h2>Sección %d</h2>" % s)
        for _ in range(12):
            parts.append("<p>%s</p>" % words(rng, 60))
        parts.append("<ul>" + "".join("<li>%s</li>" % words(rng, 8) for _ in range(5)) + "</ul>")
    parts.append("</body></html>")
    write(path, "".join(parts).encode())


def write(path, data):
    tmp = path + ".tmp"
    with open(tmp, "wb") as f:
        f.write(data)
    os.replace(tmp, path)


GENERATORS = [("big.pdf", pdf), ("big.xlsx", xlsx), ("big.json", json_records), ("big.html", html)]


def main():
    os.makedirs(OUT, exist_ok=True)
    stamp = os.path.join(OUT, ".version")
    version = "2"
    fresh = os.path.exists(stamp) and open(stamp).read() == version
    for name, gen in GENERATORS:
        path = os.path.join(OUT, name)
        if fresh and os.path.exists(path):
            continue
        print("generando %s" % name, file=sys.stderr)
        gen(path)
    with open(stamp, "w") as f:
        f.write(version)
    print(OUT)


if __name__ == "__main__":
    main()
