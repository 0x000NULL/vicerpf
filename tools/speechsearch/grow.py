# Grow loop: every hit's tokens move to the top of the ranking. cwd = work/. python -I grow.py hits.tsv
import sys, re, collections
hits = [l.split('\t')[0][:-4] for l in open(sys.argv[1]) if l.split('\t')[0].endswith('.awc')]
mis = [l.split('\t')[0] for l in open('committed.tsv') if 'missions.meta' in l.split('\t')[1]]
mset = set(mis)
firsts = collections.Counter(); rest = collections.Counter()
for n in hits:
    parts = n.split('_')
    for i in range(len(parts) - 1, 0, -1):          # the longest leading piece that is a mission id
        if '_'.join(parts[:i]) in mset:
            firsts['_'.join(parts[:i])] += 1
            for t in parts[i:]: rest[t] += 1
            break
    else:
        for t in parts: rest[t] += 1
base = [l.strip() for l in open('pool_ranked.txt')]
nums = [str(n) for n in range(0, 20)] + [f"{n:02d}" for n in range(0, 20)]
ranked = [t for t, _ in rest.most_common()]
seen = set(ranked)
out = ranked + [t for t in nums if t not in seen]
seen |= set(out)
out += [t for t in base if t not in seen]
open('grow_toks.txt', 'w').write('\n'.join(out) + '\n')
f = list(dict.fromkeys(list(firsts) + mis))
open('grow_first.txt', 'w').write('\n'.join(f) + '\n')
print(len(hits), 'hits', len(f), 'first tokens,', len(ranked), 'promoted words:', ranked[:40])
