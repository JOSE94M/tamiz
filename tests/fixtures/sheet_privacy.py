"""Regenera sheet_privacy.xlsx con un rango visible que empieza en B2."""
from pathlib import Path
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED


def row(n, values, attrs=""):
    cells = "".join(
        f'<c r="{col}{n}" t="inlineStr"><is><t>{value}</t></is></c>'
        for col, value in zip("BCDE", values)
    )
    return f'<row r="{n}"{attrs}>{cells}</row>'


sheet = (
    '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
    '<cols><col min="3" max="4" hidden="true"/></cols><sheetData>'
    + row(2, ["Nombre", "PrivadoC", "PrivadoD", "Precio"])
    + row(3, ["FilaPrivada", "X", "Y", "123456"], ' hidden="1"')
    + row(4, ["Visible", "SecretoC", "SecretoD", "789"], ' hidden="0"')
    + '</sheetData><autoFilter ref="B2:E4"/></worksheet>'
)

with ZipFile(Path(__file__).with_name("sheet_basic.xlsx")) as base, ZipFile(
    Path(__file__).with_suffix(".xlsx"), "w"
) as out:
    for name in base.namelist():
        data = sheet.encode() if name == "xl/worksheets/sheet1.xml" else base.read(name)
        # Las hojas ocultas de la plantilla no deben disparar ellas solas hidden_text.
        if name == "xl/workbook.xml":
            data = data.replace(b' state="hidden"', b'').replace(b' state="veryHidden"', b'')
        out.writestr(ZipInfo(name), data, compress_type=ZIP_DEFLATED)
