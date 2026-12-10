"""Generate valid layout fixtures with python3 -B tests/fixtures/r10_tables.py."""
from pdf_fixtures import HERE, text, write_pdf
from pathlib import Path


def emit(name, rows):
    stream = b''.join(text(x, 650 - row * 16, 10, value)
                      for row, cells in enumerate(rows) for x, value in cells)
    write_pdf(Path(HERE) / ('r10_' + name + '.pdf'), [stream])


emit('invoice', [list(zip([62, 190, 310, 445], cells)) for cells in [
    ['Item', 'Units', 'Price', 'Total'], ['Pen', '2', '3', '6'],
    ['Book', '1', '12', '12'], ['Paper', '4', '2', '8'], ['Clip', '6', '1', '6']]])
emit('numbers', [[(62, name), (300 - 5.56 * len(n), n)] for name, n in
                 [('Alpha', '1'), ('Beta', '1234'), ('Gamma', '12')]])
emit('prose', [[(45, 'The first continuous column of prose has many words.'),
                (320, 'Another continuous column of prose follows on this page.')]] * 4)
