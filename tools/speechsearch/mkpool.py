# Builds the token pool from the allowed sources only. Run: python -I mkpool.py  (cwd = work/)
import re, math, collections
chunk = re.compile(r"[a-z0-9]+")
alpha = re.compile(r"[a-z]+")
src = {k: collections.Counter() for k in "CAPETF"}
def add(kind, text):
    for c in chunk.findall(text.lower()):
        if c.isdigit(): continue
        src[kind][c] += 1                      # chunk, digits kept ("p1", "t10", "mcs1")
        a = alpha.findall(c)
        if len(a) != 1 or a[0] != c:
            for x in a: src[kind][x] += 1      # split at digits too
# C/A/P: our committed names
for l in open('committed.txt', errors='ignore'):
    l = l.rstrip('\n')
    add('A' if '@' in l else 'C', l)
    if '/' in l: add('P', l.rsplit('/', 1)[0])
# E: executable strings (identifier-like runs only)
for l in open('exe_strings.txt', errors='ignore'):
    for m in re.findall(r"[A-Za-z0-9_@./\-]{3,64}", l): add('E', m)
# T: English text table words
for l in open('text_en.po', errors='ignore'):
    if l.startswith('msgid "'):
        for w in alpha.findall(l[7:].lower()): src['T'][w] += 1
# F: folder label pieces (targets file + the committed audio/sfx names)
for l in open('targets.tsv'):
    add('F', l.split('\t')[1])
for l in open('committed.txt'):
    if l.startswith('audio/'): add('F', l)
allk = set()
for c in src.values(): allk |= set(c)
rows = []
for t in allk:
    c = {k: src[k][t] for k in src}
    if len(t) > 24: continue
    s = 1.0*math.log1p(c['A']) + 1.0*math.log1p(c['C']) + 0.5*math.log1p(c['E']) + 0.3*math.log1p(c['T']) + 0.5*math.log1p(c['P']) + (8 if c['F'] else 0)
    rows.append((s, t, c))
rows.sort(key=lambda r: -r[0])
with open('pool.tsv', 'w') as f:
    for s, t, c in rows:
        f.write(f"{t}\t{s:.3f}\t" + "\t".join(f"{k}{c[k]}" for k in "CAPETF") + "\n")
print(len(rows)); print([r[1] for r in rows[:60]])
