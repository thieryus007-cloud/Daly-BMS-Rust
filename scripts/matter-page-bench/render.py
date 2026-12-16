# Rendu local de templates/matter.html comme Askama (blocs de base.html).
# Refuse toute séquence Askama restée dans la page (JavaScript compris).
import pathlib
import re
import sys

tdir = pathlib.Path(sys.argv[1])
out = pathlib.Path(sys.argv[2])

base = (tdir / 'base.html').read_text(encoding='utf-8')
child = (tdir / 'matter.html').read_text(encoding='utf-8')
blocks = dict(re.findall(r'\{%\s*block\s+(\w+)\s*%\}(.*?)\{%\s*endblock\s*%\}', child, flags=re.S))
html = re.sub(r'\{%\s*block\s+(\w+)\s*%\}(.*?)\{%\s*endblock\s*%\}', lambda m: blocks.get(m.group(1), m.group(2)), base, flags=re.S)
for bad in ['{%', '{{', '{#']:
    assert bad not in html, f'séquence Askama {bad!r} restée dans la page'
out.write_text(html, encoding='utf-8')
print('rendu', out, len(html), 'octets', 'blocs', sorted(blocks))
