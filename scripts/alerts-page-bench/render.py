# Rendu local de templates/alerts.html (comme Askama : blocs, include, if alerts_enabled).
import pathlib
import re
import sys

tdir = pathlib.Path(sys.argv[1])
out = pathlib.Path(sys.argv[2])
enabled = len(sys.argv) < 4 or sys.argv[3] != 'disabled'

base = (tdir / 'base.html').read_text(encoding='utf-8')
child = (tdir / 'alerts.html').read_text(encoding='utf-8')
inc = lambda m: (tdir / m.group(1)).read_text(encoding='utf-8')
child = re.sub(r'\{%\s*include\s+"([^"]+)"\s*%\}', inc, child)
for name in ['alerts_routing.js', 'alerts_editor.js']:
    t = (tdir / name).read_text(encoding='utf-8')
    for bad in ['{{', '{%', '{#']:
        assert bad not in t, f'{name}: séquence Askama {bad!r}'
if enabled:
    child = re.sub(r'\{%\s*if\s+!alerts_enabled\s*%\}.*?\{%\s*else\s*%\}(.*?)\{%\s*endif\s*%\}', r'\1', child, flags=re.S)
    child = re.sub(r'\{%\s*if\s+alerts_enabled\s*%\}(.*?)\{%\s*endif\s*%\}', r'\1', child, flags=re.S)
else:
    child = re.sub(r'\{%\s*if\s+!alerts_enabled\s*%\}(.*?)\{%\s*else\s*%\}.*?\{%\s*endif\s*%\}', r'\1', child, flags=re.S)
    child = re.sub(r'\{%\s*if\s+alerts_enabled\s*%\}(.*?)\{%\s*endif\s*%\}', '', child, flags=re.S)
blocks = dict(re.findall(r'\{%\s*block\s+(\w+)\s*%\}(.*?)\{%\s*endblock\s*%\}', child, flags=re.S))
html = re.sub(r'\{%\s*block\s+(\w+)\s*%\}(.*?)\{%\s*endblock\s*%\}', lambda m: blocks.get(m.group(1), m.group(2)), base, flags=re.S)
for bad in ['{%', '{{', '{#']:
    assert bad not in html, bad
out.write_text(html, encoding='utf-8')
print('rendu', out, len(html), 'octets', 'blocs', sorted(blocks))
