# Grow loop step 2: first-token pool = leading pieces of the hits (longest piece that is a unit) + mission ids + short units.
import collections
units=[l.strip() for l in open('units.txt')][:4900]
uset=set(units)
pre=collections.Counter()
for l in open('hits.tsv'):
    n=l.split('\t')[0][:-4].split('_')
    for i in range(len(n)-1,0,-1):
        if '_'.join(n[:i]) in uset: pre['_'.join(n[:i])]+=1;break
short=[u for u in units if u.count('_')<=2]
mis=[l.strip() for l in open('grow_first.txt')]
f=list(dict.fromkeys([k for k,_ in pre.most_common()]+mis+short))
open('first_wide.txt','w').write('\n'.join(f)+'\n'); print(len(f),'first tokens')
