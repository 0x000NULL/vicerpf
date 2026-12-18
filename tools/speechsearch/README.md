# speechsearch

The search that names vicerpf's scripted speech files (`*.awc` in the speech banks of story000.rpf). The
names are not in the package as text, so this tool builds candidates from words the game holds and keeps
the ones whose name64 hash is an unnamed speech entry. Its results are in
`core/src/names_speech.tsv`, which `vicerpf names build` checks again by hash (rule `speech`).

## How it searches

The hash covers the whole file name with `.awc` (`air_beach_start_chase.awc`). A name is a first part,
then one to four words, then maybe `_` and a letter or a number:

- First parts: the mission ids of `common.rpf/data/missions.meta` and the cutscene names in vicerpf's
  own animation names, with their part numbers cut off.
- Words: the pieces of vicerpf's own names, the strings of the executable, the words of the English
  text tables and the folder labels of the speech banks. `mkpool.py` ranks them.
- After each round `grow.py` and `grow2.py` move the words of the names found to the top, and the
  next round goes wider.

The largest round tried 1.4e11 names. That is too slow for every `names build`, so the build only
checks the names this tool found.

## Run it

1. `cargo build --release` in this folder.
2. Make `targets.tsv` (`hash<TAB>folder`, one line per unnamed speech entry), `committed.txt` (a vicerpf
   name list), `exe_strings.txt`, and `text_en.po` (`vicerpf lang export <game> american -o text_en.po`).
3. `python -I mkpool.py` makes `pool.tsv`.
4. `target/release/speechsearch search targets.tsv --tokens pool.tsv --top 470 --ntok 1-2 --ext-only`.
   Add `--first FILE` for the first parts, `--num N`, `--letters` and `--tails` for the endings.
5. `target/release/speechsearch check targets.tsv names.txt` hashes a list of names against the targets.

Each name it prints has an entry with that hash. 11,567 of the 63,481 speech files are named so far.
