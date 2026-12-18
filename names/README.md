# vicerpf names

The entry names of GTA VI's archives (Xbox 1.0.2.1) that vicerpf finds on its own. The archives hold
only hashes of the names, so a name has to be found or made, then checked against the hash.

`vicerpf-names.tsv.gz` has 787,457 names, one a line: `name<TAB>how`, after one `#` header line. They
name 1,002,997 of the package's 1,255,039 entries (79.9%), with 0 joaat mismatches. The list is MIT
licensed (see `LICENSE`).

## How it was made

1. `vicerpf names build <game> --offline --names new.txt --with-source vicerpf-names.tsv.gz`, from an
   empty list.
2. The build reads the executable, the loose files and every entry of the package for strings. A
   string is kept when its hash is the name hash of an entry. Then `how` is that file's path, for
   example `common.rpf/data/missions.meta`.
3. Then it runs the rules below on the names it knows, again and again until a pass adds under 100.
   A made name is kept only when an entry of the package has its 64-bit hash. Then `how` is the rule.

Names come only from the game's own files and these rules. No other list was used for the names or the rules.

## Rules

| Rule | Names | What it does |
|---|---|---|
| join | 101,596 | the start of one known name joined to the end of another |
| lodchildren | 87,373 | a known drawable, map file, tile or terrain folder name, a LOD level and `children` with a number |
| data2 | 81,024 | a map file's parent and up to three words of its path and folder, with a counter or numbers near its own data, checked against the name hash the file holds |
| pattern | 30,926 | a naming pattern of the archives (`navmesh[%d][%d]`), its numbers filled in |
| series | 30,769 | a known name with one number run through 0 to 99,999 |
| number | 22,186 | a known name with one or two of its numbers changed |
| lodrange | 16,214 | a map file's parent, a word of its archive's path, its LOD level and place, and the range of its entities' LOD distances, checked against the name hash the file holds |
| speech | 11,567 | a scripted speech file name found by `tools/speechsearch` from the game's own words |
| affix | 9,996 | a known name inside a wrapping that known names show around other known names, numbers filled in |
| count | 9,043 | a known name with a number from 0 to 99 put after it |
| hairpart | 8,554 | a known hair or fur model without its `_full`, one to three part words and a LOD suffix |
| wrap | 6,640 | a known name inside a wrapping seen around other known names |
| sibling | 6,276 | a start and an end of names in the same archive, joined |
| swap | 4,831 | a map swap of a navmeshes_swaps manifest joined to a known grid cell |
| format | 3,781 | a printf format string found in a game file, its numbers filled in |
| start | 3,524 | the start of a known name, cut before a `_`, `/` or `@` |
| archive | 2,990 | the name of the entry's archive with a number |
| decimal | 2,669 | a number from 0 to 4,294,967,295 written in decimal |
| letter | 2,606 | a known name with one single letter changed (a to z) |
| scene | 1,413 | `scenario@` and the path of a known scenario clip dictionary, a body and build, and a scene suffix |
| data | 1,407 | a map file's parent, a word of its folder's names, a counter and numbers of its own data, checked against the name hash the file holds |
| scripted | 1,107 | a known `scripted@` dictionary cut at an `@`, its last part or a known leaf again, and a take or part number |
| search | 116 | a name a search ordered by our own names' statistics found, from the game's words and an English word list (SCOWL, fetched for the search, not shipped) |
| sformat | 3 | a format string of the executable with a `%s`, filled with a known name |

The other 340,846 names were found as text in a game file.

## Limits

The list is for 1.0.2.1. Most other versions share most names. Still unnamed: most scripted speech
(about 52,000 files), secondary motion, minimap bounds, gameshapes layouts and more. Their names are not
in the package as text and no rule here makes them yet.
