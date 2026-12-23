# vicerpf reference

The whole of what vicerpf does, beyond the [README](../README.md)'s first mod and command list.

## Names

The archives store two hashes of each name (MurmurHash3 and joaat), not the name. `names build` reads
the executable, the package's loose files and every entry's contents for strings that hash to an entry,
then tries the start of one known name joined to the end of another (`n07_w13_005` + `_slod_children3`),
the wrappings names put around other names (`clothsim_<model>_cloth001`, `<part>_lod2`) around every
known name, names that differ from known ones only in their numbers (`navmesh[12][40]`, `tw2_17`,
`tw5_14_instances_12`) or in one single letter (`int_con_2_gfa_e17` from `..._w17`), the parts of names
in one archive joined, and every 32-bit number in decimal (occlusion files are named so). It runs these
rules again until a pass adds under 100 names. The
list goes to `names.txt` in your local app data folder (`--names` or `VICERPF_NAMES` to choose; a
`--names` file that does not exist is an error, except for `names build`, which makes it); it is
built from your copy and never shipped. Entries without a name show as 16 hex digits plus their type's
extension.

Name lists from other projects can be merged in: `names build <dir> --add list.txt` keeps every string
in the file that names an entry (any layout: one per line, `name<TAB>note`, `0xHASH name`).
`--no-scan` skips reading the archives' contents. `names stats` also counts named entries whose joaat
column disagrees with the name, which should stay 0.

**Texture names.** A texture store keys each texture by the name64 of its name, but for most textures no file holds
the name. `vicerpf names textures <game>` does two things. It adds the real names the game builds from two words of
other names (`caddy_livery`, `freightcar_decal01`: every pair of known name words joined by `_`, kept when a store
holds its hash) to the name list: 480 on Xbox 1.0.2.1, 23 of them for the 11,166 vehicle textures. Then it labels
textures by where the game uses them and writes the labels to `texture-labels.tsv` beside the name list: a vehicle
sticker or livery by the vehicle (or category file) whose metadata names it, `jet/sticker_6`, counted in the order
of the records in vehicle_metadata's `_common/stickers.zmt` and `_common/liverys.zmt`; and a texture a vehicle model
names by that model, `jet_hi/texture`, with `(+N)` when N more owners use it. On 1.0.2.1 it labels 7,662 textures
(5,195 stickers, 2,466 by model) in about a minute. A label isn't the texture's name; the hash stays beside it. The
viewer shows `jet/sticker_6 de78289907531ad3`, and `convert` names the PNG `jet.sticker_6.de78289907531ad3.png`, which
`mod pack` reads back by its last 16 hex digits. The labels need the entries' names, so run `names build` first.

`names export <file>` writes your list in ViceViewerVI's layout (`name<TAB>source` lines, gzip when the file ends in
`.gz`): names only, nothing from the game, so you can share it with other tools. Without options it writes the names
no list under the `third_party` folder of the data folder has. `--all` writes every name with its source, and
`--missing-from <list>` writes only what yours adds to that list.

`names build` also downloads ViceViewerVI's public name list (MIT, `src/names.txt.gz` of
github.com/rpfexplorer/ViceViewerVI) and keeps the names in it that match an entry, in your own list
only; `--offline` skips it. That list gives its source for each name: 855,930 of its 887,445 come
from the Xbox file list of OpenVI-CE (github.com/OpenVI-CE-Team/GTA6-StringsDatabase), whose work most
known names are. On Xbox 1.0.2.1 (1,255,039 entries) `names build` names 95.5% of entries
with 0 joaat mismatches (`--offline`: 79.9%, from the package alone and the rules below). Still unnamed then:
scripted speech (30,644 files) and the text tables of the same conversations (652 names in 13
languages), whose names no file of the package holds as text: the scripts refer to them by hash.

**vicerpf's own list.** [names/vicerpf-names.tsv.gz](../names/vicerpf-names.tsv.gz) is the list `names build
--offline` makes from Xbox 1.0.2.1 alone, MIT licensed. Each line is `name<TAB>how`: the game file the
name was found in as text, or the rule that made it (`number`, `letter`, `join`, ... listed in
[names/README.md](../names/README.md)). Its rule is strict: names come only from the game's own files
and from rules checked against the game's own 64-bit hashes. Nothing in it comes from another
project's list. Scripted speech names come from `tools/speechsearch`, which builds them from the game's
own words; the build checks each one again by hash. To make it again:

```
vicerpf names build <game> --offline --names new.txt --with-source vicerpf-names.tsv.gz
```

Start from a list that does not exist yet (`new.txt` here), so every name gets its way. It takes
about 16 minutes and about 1 GB of memory, and names 1,002,997 of the 1,255,039 entries (79.9%, 0 joaat
mismatches).

**OpenVI-CE's database.** The fullest list of GTA VI file names is OpenVI-CE's GTA6-StringsDatabase
(https://github.com/OpenVI-CE-Team/GTA6-StringsDatabase, (c) OpenVI-CE, all rights reserved: read its
LICENSE and NOTICE, and credit OpenVI-CE wherever you use it). vicerpf does not ship or download it.
With your own clone merged into your own list,

```
vicerpf names build <game> --no-scan --offline --add GTA6\ArchiveItems\levels.txt --add ...   # every .txt, pack\ too
```

1.0.2.1 is named to 98.3% (1,233,107 of 1,255,039 entries, 0 joaat mismatches). That figure is their
work: of the 1,001,899 names in the resulting list, 10 are not in their database.

`names export names.txt.gz` writes the list in ViceViewerVI's layout (`name<TAB>source`, gzip) for other
tools. By default it writes only the names that no list under `third_party` in the data folder holds
(any `.txt` file at any depth there is read as a list: a third party's names, whose licence may reserve
all rights, are not passed on as vicerpf's); `--all` writes every name, each with its real source, the
file of the third-party list that holds it or `vicerpf names build`. `--missing-from <their list>` also
keeps only the names that list lacks (on 1.0.2.1: 76,803 of 963,159). The file holds names only, which
are strings from the game's files: whether to publish it is yours to decide.

`ls -l` columns: size, stored size, offset, storage (`E` encrypted, `Zn` a chunk table of n chunks, zlib or
stored), joaat column, trailer digest, path. The JSON listing adds `chunk_format` (2, 3 or 4),
`chunk_sizes`, `chunk_stored` (per chunk: stored, pad, codec) and `lead` (the zero bytes ahead of the
chunks: 16 for a resource).

## Browse

`vicerpf tui <game folder or archive>` is a terminal browser: folders and archives on the left (nested
archives open like folders), the selected entry on the right (text, or a hex dump), `/` to filter the
folder, Space to mark entries and `x` to extract them (to `out`, or `-o`), arrows or h/j/k/l to move,
`q` to quit. An archive or a folder below the game folder is extracted with its folder in front
(`out/pack/story000/...`), so `mod check` and `mod pack` take what it wrote.

## In the browser

`web/` is vicerpf for the browser: pick the game folder (and your names.txt) in a page and browse,
preview and extract without installing anything. A worker reads your files a range at a time and a
WebAssembly build of vicerpf-core decodes them; nothing is uploaded. See web/README.md.

## Desktop app

`vicerpf gui <game folder>` opens a window (the system WebView: WebView2 on Windows, WKWebView on macOS;
the web browser on Linux, or with `--browser`; `--work <folder>` says where staged changes are kept) for the whole package: archives as folders, the
texture stores beside them (`data/ttdb/**/*.ttpf`) at their places in the game folder, search by name or
(**Text**, with the full-text index of `vicerpf search`) by the text inside entries, each hit with the line
that matched, and a preview of each entry: texture dictionaries and stores as a grid of images (BC6H and the
float formats at an exposure an **Exposure** slider sets, -8 to +8 stops, tone mapped x / (1 + x)), sounds with
players, text tables as an editable list, PSIN data,
PSO resources (map files among them) and RBF0 layouts as XML in an editor (**Stage edits** stages the
`.xml`; values change, and items are added to an array or a map by copying an `<Item>` and raising
`n`, as for `mod pack`), models (`.zdr`, `.zdd`, `.zft`, a vehicle with its wheels) in a 3D view (WebGL2:
drag to turn, wheel to zoom; **Export glTF** gives the file `convert` writes), text, and hex. A store's texture is replaced as a dictionary's
(Replace... or a dropped PNG or DDS); a store itself is not extracted or replaced whole (its row has no
Extract, Replace... or drag). A resource (a model, a texture dictionary, ...) also gets **Extract with RSC8 header**: the
entry as a loose streamed resource, as `cat --loose` writes it (`/api/raw?p=...&loose=1`; `/api/info` gives its blocks'
exact sizes, the resource location's first two words and the 16-byte header under `resource`). Extract with the buttons or by dragging an entry out of the window (the page
puts a download address into the drag; checked in headless Chrome only as the drag's data and that the
address gives the entry's bytes, not that WebView2 or WKWebView hand it to the desktop, which may not take
it); replace by dropping a file on a texture's picture (PNG or DDS), on a sound (Ogg Opus, or WAV for a PCM
sound) or on an entry (the JSON of a text table, the edited XML of PSIN, PSO or RBF0 data, or the raw file). A PNG or a DDS dropped on a whole
entry, a file of the wrong kind on a texture or a sound, an image of another size than its texture (a
DDS also of another format), any file that `mod check` would refuse for a whole entry (a text file on a
texture dictionary, say), an XML, JSON or sound file that does not go back into its entry (taken back as
`mod pack` takes it: a stale `n`, an item it cannot copy, a value out of range, a line and its reason) and
any file on a store are refused when given, in one sentence that says what the entry takes. A whole file is also refused
while any edit of its entry is staged: an XML, a JSON, a sound, or a file for one part (a texture, one of several sounds).
A text table's JSON and a file for one part are refused while a whole file for the entry is staged. Remove the staged one
first. An XML, or the sound of an entry with one sound, is taken after a whole file: a build puts it into that file. That whole file can't be removed while an XML made after it is staged, because the XML holds
all its values: remove the XML first. An entry shown by its hash and a file put into the work folder by the entry's name (or
the other way round) are the same entry. The list of staged files and the open editor use the name that the window shows, for both.
If both names are in the work folder, each keeps its own line, and a build puts in the raw file first and then the edits.
The open editor loads again when you replace or remove its staged file; text you typed and did not stage stays, and a message
says that staging it puts back the version it was made from. An edit is refused when the whole file staged for its entry
changes while the edit is checked. A new label for a text table is refused when it is there already, also by its hash or in
other letter case.
Staged changes are listed in the Changes panel (the x removes one; they stay there
after a build, so a second build repeats them) until **Build and install** makes them a mod (its name, version, author and
description from the fields above it) and installs it with the mod manager (below); **Check** reads them
as `mod check` does first, and the toast says which folder it went into and that the mod loader there
is how the game gets it; a build that fails says why and installs nothing. Below the staged changes,
**Install a mod...** installs a mod you downloaded, from its `.zip` (`mod install`, below). You can pick more than one.
Dropping a `.zip` anywhere in the window does the same, also on an entry: a zip is a mod there, never a replacement.
They install one after another, and the panel keeps what happened to each: the mod's name, the warnings `mod install`
prints (`conflict: ...`, a file it left out), or why it was not installed. A failed install changes nothing. A mod for
another game version is a question with **Install it anyway** and **Cancel**, as `--force` is in a terminal. Any other
file dropped where nothing takes it is refused with a message, and the page stays open. Files dropped together with a
zip are not installed, and the panel names them. If you close the window while the installed mods change, it says so,
finishes the change and then closes. If the change hangs, the title says after 30 seconds that you can close the window
again to stop it. The next `vicerpf mod` command that changes the mods puts right what was left.
A zip it was still reading or had not started on is not installed. The panel then lists the
installed mods (`mod list`), each with up and down buttons (`mod order`) and an **Uninstall**
button (`mod uninstall`: the mod goes and the archives it went into are rebuilt from the others), and
**Redeploy all** (`mod redeploy`); **Live** keeps the staged changes in step with the running game (`mod
live` into the mods folder with the installed mods; turning it off gives them their own archives back).
If the game has an archive open that no installed mod uses any more, the panel names the file and says to close the
game and redeploy.
The **Tools** panel runs Verify, Verify deeply, Compare with another build (`diff`, the other build chosen
in the system's folder dialog on Windows, as the older one), Build name list, Build search index and Build
reference index. These, Check, Redeploy and Live are jobs: the window starts `vicerpf` again with
arguments it makes itself (this game folder, its work and mods folders, the executable and name list it
was started with; nothing the page sends but which job, and for diff a folder that must be a game folder),
shows each one's output as it comes and its end, and Stop ends one (Live by closing its input, so it
cleans up as Ctrl+C makes it do). It is served on 127.0.0.1 only. The page is served with
a token made at each start, every `/api/` request must carry it, and a request is refused (before its body
is read) when its Host is not this server's own address, its Origin is another page, or its body is longer
than the route takes (16 GB for a mod's zip, which goes to a temporary file as it arrives, not into memory); a path the page names (a staged file) must be relative and stay below the work
folder (no trailing dot or space, no device name such as `CON`, as for a mod's name); every reply forbids
framing the page (a page of another site cannot lay it under its own text and take the clicks). A program that fetches the page can read the token: this keeps out other web pages and blind
requests, not other programs of the same user. `--serve` only serves it, for any browser.
`--serve --stop-on-stdin-close` is for a program that starts the server: to end it, close its standard input. The server takes no
new change then, finishes the one it is making to the installed mods (for up to 15 minutes, then it stops it), removes its
temporary files and exits.

The window asks once which launcher you play with: VIctory, larp, darner or VODKA. It asks in the Changes panel, and
at the latest before Build and install, Live or the mod loader's buttons put anything into a mods folder. Those wait
until you pick. Until then the list under Installed mods is of VIctory's folder. If there are mods in it already, the
order buttons, Uninstall and Redeploy work on that folder. If there are none, and no archive is left from an earlier change, Redeploy does nothing. The pick is kept in `gui-launcher.txt` beside the name list, and Change under Installed mods
changes it. For VODKA it asks for the folder with `vodka.exe` in it, and uses `mods` beside that file, or `LARP_MODS_DIR` when that is set. On Windows it
asks with the system's folder dialog. On Linux and macOS you type the path. When the launcher's folder is gone at the
next start, the window asks again. It does not change while Redeploy or Live runs. If you change it in
another tab, a page that still shows the old folder does nothing there and loads the list again. With `--mods` or `--layer` it does
not ask and does not change. The other commands do not read the pick. With `--serve` nothing has to be picked first:
mods go into VIctory's folder until someone picks.

On Windows a double click on `vicerpf.exe` opens the same window, so a mod can be made without a
terminal. It opens the game folder the program is in (or under), else the one chosen last time, else it
asks for it once with the Windows folder dialog and remembers the answer (`gui-folder.txt` beside the
name list); a folder counts as the game folder when it holds `game_scarlett_master.exe` and at least one
`.rpf`, and Cancel closes the program. When there is no name list yet (the first start), it
builds one first, as `names build` does (several minutes; the console shows the progress), so entries
show by name; a build that fails is said, and the window opens with hashes for names. The console shows `reading the archives ...` and is hidden when
the window opens (under Windows Terminal, the default on Windows 11, it is minimized instead; closing
it closes the app). In the window a texture is replaced only by a PNG or a DDS (a DDS only of the
texture's own size and format; the message says what the texture is) and a sound only by an Ogg Opus
file (a PCM sound by a WAV file), checked when the file is given; a PNG and a DDS given for one texture
replace each other. A replaced texture shows its new picture (a DDS's level 0, where its format has a PNG
form), and its PNG button still saves the game's own. The Changes panel says so whenever the mod loader is not in the mods folder,
or is too old for an installed mod that adds a pack of its own (the game then stops at start), and
**Build and install** says it again: the game stops on a rebuilt archive without `vicerpf_mods.dll`.
When that file lies beside the running program (release zips up to 0.3.4), the warning's button **Copy the
mod loader here** copies it into the mods folder (making the folder) and the warning goes away. Otherwise the
warning has **Download the mod loader**, which downloads the loader release this vicerpf names from
[vicerpf-modloader](https://github.com/0x000NULL/vicerpf-modloader) and writes it only when its SHA-256 is the one
built into vicerpf, and **Choose vicerpf_mods.dll...**, which copies a file you choose (a file that is not the
loader is refused). `vicerpf mod loader [--mods <folder>]` does the same from a terminal: it asks before it
downloads (`--yes` doesn't ask), and `--from <file>` takes a loader you have. From 0.4.0 the release zips do not
carry the loader; it is built and released, with its proof of origin, in its own repository.

**Native app.** `vicerpf-app [<game folder>]` (app/, on egui) is a second window, still being built. The WebView
window above is the one in the release zips, and new features go there. The app starts `vicerpf gui <game folder>
--serve --stop-on-stdin-close` as its backend and calls the same local API, so vicerpf reads the package and the app only
draws. If you close the app while the installed mods change, vicerpf finishes that and then ends.

**First run.** Started with no folder, it asks for the game folder (**Browse…** picks it) and keeps it for the next
start (`app.json` in the vicerpf data folder). With no name list yet, it offers to build one in the background: from
the game's files only, or with ViceViewerVI's public list added, which is a download from GitHub and only happens
when that button is clicked. On Windows neither the app nor its backend opens a console window.

- **Browse**: the package as a tree and each entry's preview, as in the window above: texture dictionaries and
  stores as a grid (PNG, Replace…, an Exposure slider for HDR formats), text tables as an editable list (Add a
  label…, Stage edits), PSIN, PSO and RBF0 entries as XML in an editor (Stage edits, Back to the game's; the XML is
  the staged whole file's when there is one, as a build puts the edit into that file), models in
  3D (drag to turn, wheel to zoom, Export glTF; the picador in about 0.9 s), Hex, Extract, Extract with RSC8 header (a resource), Extract as XML or JSON,
  Replace… (or drop a file on the window), Used by, and a plugin's output.
- **Changes**: the staged files, the mod's name, version, author and description, Check, Build and install, Live,
  the installed mods with their load order and Uninstall, Redeploy all, and the mod loader (Download or Choose).
- **Tools**: search by name or by the text inside entries (a hit opens in Browse), and the jobs: verify, the name
  list, the search, reference and map indexes, compare with another build, each with its log and Stop. A job that failed says so, with its exit code.
- **Sound**: find a sound pack, see its name (a radio song's artist and title when `credits.tsv` in the vicerpf data
  folder lists it) or why it has none (594 of the 3,008 music packs are known only by their hash), each stream's
  waveform over its spectrogram, play one, or **Play the layers together**: a music pack's channels are its layers
  (the pause music's 8 stems, for one), started on one clock, each with a box that mutes it. The backend decodes
  (`/api/pcm`).
- **Map**: every entity of the game's map files, 2,628,003 in 157,050 map files of 1.0.2.1, each a point at its
  position, coloured by its file's layer (hd, lod, slod or other; each can be switched off). **2D** looks from above:
  drag to move, wheel to zoom, and a click on an entity shows its archetype, layer and position, highlights its point,
  and **Center on entity** recentres the active camera on it; **Open its map file** shows that file's XML. **Jump to map
  file** accepts a full archive path or filename fragment; choose a match to enable its layer, isolate that file's entities
  and fit the view to its bounds. **Show all** returns to the whole map. **Jump to coordinates** accepts game-world
  `X, Y` or `X, Y, Z`, separated by commas or spaces; omitted Z defaults to zero. It centres the 2D or 3D camera
  on that position, clears file isolation and enables all four layers. Pan or zoom to adjust the initial surrounding view.
  **3D**: drag to turn, right-drag to move, wheel to zoom. The points are drawn with
  wgpu from one buffer. Here (RTX 5060 Ti) the map opens 0.23 s after the backend is ready, and 100 frames of
  panning take 3.1 ms a frame on average (6 ms at most; `VICERPF_APP_MAPTIME=<file>` measures it). It reads
  `map.bin`, which **Build the map index** or `vicerpf map build <game folder>` writes once (1 min 43 s here, 69 MB).
  Models are not drawn, only their places. Under a clicked entity, **New place** and **Move here**, **Copy here**
  or **Delete** edit its map file: the edit goes into that file's XML in Changes (the one already there, else the
  file's own), and Changes builds it into a mod. A copy gets an ID of its own, keeps its model's name64
  (`_0xC8A7B90A`) and leaves out the extensions of the entity it copies. A move or a copy also grows the map
  file's two boxes to hold the entity (30 m around it, and its LOD distance for the box it streams in from), so
  the file's boxes stay true. An added entity is drawn in the game (the fifty-first launch, 2026-12-19); the
  copies tried before 2026-12-19 changed `_0xC8A7B90A` and were not drawn.
  A copy starts as the file's last entity without extensions and then takes the copied entity's values, so it
  can go into any file whose entities aren't all extended (until 2026-12-19 a file whose last entity had
  extensions was refused). Deleting an entity that has a low-detail version (a parent in a `_lod` file) is not enough on its own:
  the game then draws the low-detail version, placed by its instance matrix in the `_lod` and `_slod` files,
  not by its position. Move those matrices away too (their last column is the position). `vicerpf map export` <game folder> --out placements.csv` writes every
  entity of `map.bin` as a line: world x, y, z, the model's name and joaat, the layer and the map file (2,628,003
  lines in 5.6 s here; 119,786 models have no name in the list yet, so only their hash).
- **World**: one map tile (512 m square, 752 of them) at a time: its collision (the triangle meshes; spheres,
  capsules, boxes and cylinders are counted, not drawn), navmesh, lights (from the map's light files: position,
  colour, range), water (the sea, where the ground is below 0 m; not rivers or canals) and height map, each in 3D
  with Export glTF. `convert` writes collision (.zbn) and navmeshes (.znv) as glTF and height maps (.zhdat) as PNG.
  The formats are in FORMAT.md, "World data on a tile".
- **Languages**: the list at the top right: English, and machine-made German, Spanish, French, Japanese, Korean,
  Polish, Portuguese (Brazil), Russian, Turkish and Chinese (simplified and traditional), each marked
  "machine-made". The game's data (names, tables, XML) is never translated. A language is a JSON file:
  `{"name": "Deutsch", "machine": true, "texts": {"<English text>": "<translation>"}}`, where `{n}` and the like
  stay as they are. A file in `lang\` in the vicerpf data folder (`%LOCALAPPDATA%\vicerpf\lang\<code>.json`) adds
  a language, or takes the place of a built-in one of the same code, with no rebuild. The built-in files are in
  `src/lang`, and `gui::tests::every_language_translates_every_text` checks each has every text the app shows.

For checks, `VICERPF_APP_TAB` picks the first tab, `VICERPF_APP_OPEN` opens an entry, `VICERPF_APP_SOUND` a sound pack, and
`VICERPF_APP_MODS` gives the backend a scratch mods folder.

## Convert

```
vicerpf convert script.rpf -o out -r                       # PSIN entries to XML
vicerpf convert data.rpf/data/ui/ui_content.rpf -o out     # RBF0 entries (menu and HUD layouts) to XML
vicerpf convert data.rpf/data/lang/american_final.rpf -o out   # text tables to JSON
vicerpf convert textures.rpf -o out -r                      # texture dictionaries to PNG (--dds: DDS instead)
vicerpf convert data/ttdb/ui/platform.ttpf -o out           # a loose texture store to PNG
vicerpf convert data/ttdb/ui/ttdb_ui.ttpf/filter_story -o out   # one texture of a store (name or hash)
vicerpf convert textures.rpf/textures/ui/ui_pausemenu.rpf/pausemenu_textures.ztd/index_map -o out   # one texture of a dictionary (index_map.dds: as DDS)
vicerpf convert audio.rpf/sfx/core.ambience.bankloaded.rpf -o out   # AWC audio to Ogg Opus (WAV for PCM sounds)
vicerpf convert levels.rpf/levels/americas/vehicles/vehicles_cars_pickup.rpf/picador_hi.zft -o out   # a model to glTF
vicerpf convert pack/story000/story000_script.rpf -o out -r   # script programs to listings (.asm) and C-like text (.c)
vicerpf script pack/story000/story000_script.rpf/levels/americas/script/script_story000_master.rpf/native.zscript --function f_1bb42   # one function as C-like text
vicerpf convert shaders.rpf -o out -r                       # effect databases (.fxdb) to JSON
vicerpf convert packs.rpf/packs/base/models/metapeds_player.rpf -o out --join "<ped>_head*+hi.zdd" --join "<ped>_pants*+hi.zdd" --join packs.rpf/packs/base/models/metapeds_hand.rpf/<hands>+hi.zdd --skeleton packs.rpf/packs/base/models/metaped_fragments.rpf/<body>.zft   # a ped's parts as one glTF on its skeleton
```

Each entry goes to its own path under the output folder. That is its path in the game folder, so a mod can
take it as it is: the entries of `pack/story000/story000.rpf` go to `out/pack/story000/story000.rpf/...`, and
the textures of `data/ttdb/ui/platform.ttpf` to `out/data/ttdb/ui/platform.ttpf/...`. If the output folder
already ends with that folder (`-o mymod/pack/story000`), it isn't added again. An archive outside the game
folder goes straight under the output folder. `extract` of a whole archive writes to the same places.

What it writes depends on what the entry holds:

- A script program (`.zscript`) goes to a listing of its bytecode (`.asm`): each instruction at its code
  offset, labels where branches and switches go, calls by module and offset, and natives by name when
  `VICERPF_NATIVES` points at ViceHook's native table (`data/natives-<build>.json`), else by address.
  All 746 programs of the package list (32,703,447 instructions, in 16 s). The listing can't be turned
  back into a program yet. docs/FORMAT.md (Type 89) has the format.
- A script program also goes to C-like text (`.c`): each function with `if`/`else`, `while`, `switch`,
  `break` and `continue`, expressions in place of the stack code, natives by name, calls into other
  programs as `<program>.f_<offset>`, args, locals, statics and globals as `arg0`, `local_3`, `static_1c`,
  `global_7f0`, fields by their offset (`arg0.f_10`, through a pointer `p->f_8`). Each function starts with
  its code offset, so it lines up with the listing. `vicerpf script <entry>` writes one program to standard
  output, `--function f_<offset>` one function of it. It reads every program of the entry's archive (calls,
  types and vtables come from the others) and takes about 5 seconds for the story package. Of its 571,377
  functions, 563,631 come out as code (31,970 of them with a `goto` where the jumps don't nest) and 7,746 as
  their listing, with the reason: an instruction whose stack effect isn't known (mostly an element of an
  array of structs, `ldelem.n`, or a builtin method, `callbuiltin`). Types are `T<index>` (another program's
  `<program>.T<index>`), virtual calls `obj->T<index>_v<slot>(...)`, builtin methods `builtin<type>_m<method>(...)`
  (one that leaves the stack empty is a statement; else it returns one value, unless that would split an argument
  of several cells); names of functions, fields and types aren't known. A 32-bit constant reads as `joaat("name")`
  when it's the joaat hash of a name of your name list or a name-like string of the executable, as the number with
  its English text in a comment when it's a text label (`data/lang/american_final.rpf`), and as a float when its bits
  are a short float (`-1.0f` for -1082130432); else as the number. Over the story package that's 239,120 names and
  49,746 text labels. Names of your own for functions, statics and globals go in a file `VICERPF_SCRIPT_NAMES` points
  at, `program<TAB>token<TAB>name` a line (`native	f_1bb42	speech_request_defaults`, `#` for a comment): the text then
  uses them (`native.speech_request_defaults(t1)`), the function's line keeping its code offset.
- `convert`'s XML, the MCP server's `convert` and the viewer name hashes with the executable's strings and also every
  part and stem of your name list's names: in vehicle_metadata's `common_vehicle.zmt` that names 29,684 more members
  (264,683 in all) and 15,449 more values.

  A `native` line gives the handler, then its argument cells and its result cells (an entity is 2 cells, as
  ViceHook's table counts them; the argument counts match the table's for every named native of a program
  checked, 1,797 calls). Opcodes 33 to 42 push 0 to 9, 43 pushes -1, 44 pushes 1.0 and 45 its byte (the
  interpreter's cases), and the listing writes the value.
- An effect database (`.fxdb`, shaders.rpf) goes to JSON: each effect's techniques, its passes with
  the shader of each stage, and its parameters (samplers, textures and buffers with register and
  kind, constant buffers with register, size and variables), then every shader with its stage,
  inflated size and bindings. Texture, buffer and variable names are not in the file: the ones the
  executable's strings hash to are named, the rest show as 0x and the hash. Both files convert in
  under 5 s. docs/FORMAT.md (Effect databases) has the format.

- PSIN (compiled game data) goes to XML: its data, from the root the file names (its `LRSC` section;
  the root is not the first block in 1,457 of data.rpf's files), decoded with the schema each file
  carries: all 2,573 of data.rpf's files, among them 56 of an older, big-endian form (`PMAP` and
  `PSCH` sections), read through the member types the game gives them. Arrays and maps (the colour
  table's 1,010 colour records are a map) come out as their elements; some member types come out as
  hex (docs/FORMAT.md lists them). The binary-XML kind (script.rpf's 1,012 placement files) goes
  through forge9's parser. Names are those of the executable's strings whose joaat matches; most
  member names are not among them, so they show as `_0x` and their hash.
- PSO resources (`0DRP` at +0x10 of the entry: data.rpf's 1,286 resource `.zmt`, the vehicle metadata
  under packs.rpf, the map metadata of type 73 in levels.rpf and more) go to XML the same way: such a
  resource is what the game makes of a PSIN file, and it carries its schemas. Of the package's
  290,294 PSO resources, 30,511 are text tables, which go to JSON (next); the other 259,783 all
  convert (12,138 without a value shown as hex) and come back byte for byte. Their XML may also add
  items to an array or a map, such as an entity of a map file: copy the last `<Item>`, edit it
  (a new ID and position), and set the array's `n` to the number of items. Keep its `_0xC8A7B90A`:
  that is its archetype's name64 (bytes reversed), which the game finds the model by, so a copy with
  another value is not drawn. To take one out, add
  `delete="1"` to its `<Item>`. Of data.rpf's 5,321
  `.zmt` entries, 2,573 are PSIN and 1,286 resources; the 1,462 that start with `RBF0` convert as
  the next bullet says. Entries of types 64 to 115 are named with the extension the executable's second
  table gives them (`<name>.zmap.xml`), so a map file and a type file of one name (1,742 names in the
  package) are two files.
- RBF0 files go to XML, every element, attribute, value and text of the file (1,493 entries of the
  package, among them every one of the 1,168 menu and HUD layouts of `ui_content.rpf`, the credits and
  tuning files). Other `.zmt` entries are PSIN files or PSO resources, which convert as above. An attribute's value carries its kind when it is not a string (`int:12`,
  `float:0.5`, `bool:true`), and a node the file stores as one value is `<name value="int:5"/>`;
  docs/FORMAT.md ("RBF0") has the rest.
- Text tables (the `data/lang/*.rpf` archives: dialogue, UI) go to JSON, label hash -> text, UTF-8 for
  every language (american_final.rpf: 1,114 tables). The labels themselves are not stored.
- A whole language as one PO file, for translators (Poedit, Weblate): `vicerpf lang export <game>
  german --source american -o german.po` writes every text of `german_final.rpf`, one entry a label
  (msgctxt `<table>/0x<label hash>`, msgid the source language's text, msgstr German's). `vicerpf lang
  import <game> german.po -o mymod` writes the texts the file changes, one JSON a table as `convert`
  writes them, into a mod folder for `mod init` and `mod pack`; an empty msgstr is left as it is.
  All 13 languages go out and back with every text as it was and every one of their 1,114 tables
  rebuilt byte for byte (`every_language_comes_back_byte_for_byte`).
- Texture dictionaries (`.ztd`) go to a folder with one PNG per texture, in the form that keeps every
  stored bit: BC1/3/4/5/7, R8G8B8A8 (sRGB too) and B8G8R8A8 as 8-bit RGBA, 16-bit R (R16, R16_FLOAT's
  bits) as 16-bit grey, R8 (DXGI 61) and A8 (65, its alpha as the grey) as 8-bit grey, R8G8 (49) as
  8-bit RGB, R10G10B10A2 (24) as 16-bit RGBA, R16G16_FLOAT (34, its bits) as 16-bit RGB. BC2, BC6H
  (HDR) and the floats R16G16B16A16 (10) and R32 (41) have no PNG form here and go to DDS. `--dds` writes
  every texture as DDS instead of PNG. A DDS holds every level the texture has (its mip chain, DX10
  header, the texture's own DXGI format), so it holds all of the texture's stored pixels. BCn blocks are
  decoded by bcpack-rs; the 4 KiB Gfx10 detiling is ported from it. All 2,612 dictionaries of 1.0.2.1:
  6,561 textures convert, and the 57 arrays and cube maps (2 to 156 slices) as one DDS each with every
  slice and level (cube maps flagged as such), and 112 of the 120 volumes as 3D DDS: those of one level
  and 8-byte pixels (DXGI 10, the 17-cubed colour tables among them), whose 4 KiB tiles are 8 x 8 x 8 in
  3D Morton order (FORMAT.md). The other 8 (1-, 2- and 4-byte pixels, BC5, more than one level) are left
  out with a message and counted as not converted, not as failed (`convert` of textures.rpf ends with
  status 0), and the rest of their dictionary converts. Of the 132 textures in DXGI 10, 24, 34, 41, 49, 61 and 65, which
  builds before this one left out, 14 convert now and 118 are volumes.
- Loose RDS5 texture stores (`data/ttdb/**/*.ttpf`, BCPack- or zlib-compressed) go to a folder with one
  PNG per texture, named by the name list, else by its label (`names textures`) and its hash, else by the
  16 hex digits of the texture's hash (src/ttpf.rs;
  BCPack and BCn decoded by bcpack-rs); `<store>.ttpf/<texture>` converts one. Only each texture's own
  chunks are read. The levels a texture holds are counted as the game counts them (docs/FORMAT.md,
  "Texture stores"), here and for a model's textures alike; bcpack-rs counts otherwise for 254,029 of
  the 352,586 textures, and builds up to d0e58a3, which used its count, read level 0 of 48,824 of them
  from the wrong place (a 4 x 4 texture came out black). The pixel formats, BC2 and BC6H are read as
  in a dictionary, through src/texture.rs (PNG, or DDS where there is no PNG form; `--dds` as for a
  dictionary). Of the 357,115 textures of the 57 stores, 357,114 are read. 696 of the 697 arrays and
  cube maps come out as one DDS each, every slice with its levels (cube faces +X, -X, +Y, -Y, +Z, -Z),
  laid out by bcpack-rs, or by texture.rs for 12 of pixel formats bcpack-rs does not lay out
  (`every_array_and_cube_of_the_stores_exports`); a cube face read back through Pillow is a clean
  picture, but the order of the other faces is not checked in the game. Not read is an R16 array
  (FORMAT.md). The 1,146 pixel textures of 2 and 4 bytes in 64 KiB tiles and the 5
  of DXGI 11 read since 0.5.0: the tile patterns were found from the data, as the 4 KiB ones were. All 929 BC6H textures read, the 134 stored in BCPack chunks too, which failed before 0.5.0
  (bcpack-rs decodes BCPack BC6H since 95da8ca, a reconstruction adapted from HolyRoses' gta6x, MIT;
  `every_bc6h_texture_of_the_stores_reads`).
- AWC audio goes to Ogg Opus, one file per sound (a folder for packs) or music channel. GTA VI's AWC
  streams (codec 0x0B) hold Opus packets, which are copied as they are: no decoding, no re-encoding.
  Sounds of codec 0x00 (16-bit PCM: 19 sounds of three packs, vehicles.horns.awc among them) go to a mono
  WAV file of the same samples (`<pack>.awc.wav` for a pack of one sound, `NNN_hash.wav` in the pack's
  folder else). A sound of another codec is not converted: the message names the codec, and the other
  sounds of the pack are written. Codec 0x05 (1,818 sounds of 151 packs) is not decoded; codec 0x02 (227
  sounds of 43 packs, in core.system.rpf) is not PCM at all but an impulse response (a reverb) kept as
  blocks of frequencies, which has no WAV form here.
  core.ambience.bankloaded.rpf: 8,600 sounds in 12 s.
- Models (drawables `.zdr`, drawable dictionaries `.zdd`, fragments `.zft`) go to glTF binary (`.glb`),
  which Blender opens (File > Import > glTF 2.0): the highest level of detail of every drawable in the
  entry, every UV set it has (up to eight, `TEXCOORD_0` and on), and a material for each shader a primitive uses, with its diffuse texture and its
  normal map (BumpTex), taken from the texture stores beside the executable (`data/ttdb`) and embedded as PNG. Of
  the normal maps models name, 47,488 are BC1 and 1,937 BC7, which hold z in blue; the 1,818 BC5 ones hold x and
  y only, and get z = sqrt(1 - x^2 - y^2) for glTF. Green is as the game stores it (not checked against glTF's
  +Y). Specular maps are not written: their channels are not glTF's metallic and roughness. A texture the stores lack
  under the hash the model names is looked up in the game's duplicates tables
  (`ttdb/globalduplicates.ztdup` of textures.rpf and the packs), which give the hash it is stored
  under. A flags archive: 402 models
  in 5 s; a map archive: 1,514 in 200 s, no failures. Normals are written (the
  game's own, smooth where it is smooth); no lower levels of detail yet.
  Vehicle paint is not a texture: of the 115,309 materials of the 38,335 vehicle models, 94,641
  (82%) name no texture as their diffuse map, and the paint shaders hold no colour of their own
  (measured on five vehicles). The colour is in the vehicle's metadata, `<vehicle>/vehicleinfo.zmt`
  of packs.rpf's `packs/base/data/vehicles/vehicle_metadata.rpf`, whose recipes each carry one (307
  vehicles have recipes): a vehicle fragment (`picador.zft`, `picador_mid.zft`, `picador_hi.zft`)
  gets its first recipe's colour on the materials of its paint shader that name no texture, unless that
  colour is magenta (22 vehicles, what it stands for not known: those stay plain). The paint shader is
  the one of the body panels, told by its name hash 0x4AA38282 (its name is not known): 320 of the 324
  vehicle `_hi` fragments have it, and in them it holds 34.8 of the 35.9 million vertices of untextured
  shaders; in a picture of a vehicle with each shader's materials in a colour of its own, the body, the
  doors and the bonnet are its. Lamp panels, trim strips and every other untextured shader get no
  colour (white, glTF's default); a vehicle with that shader on no untextured material (4 of the 324: rhode,
  dzy, dzy80, dzy200) has every untextured material painted, lamps too (when its recipe has a colour; dzy80's has); a number
  plate has the body's shader and so the body's colour. Whether the game paints the body
  with exactly that colour, and reads its bytes as linear values, was not followed in the executable
  (docs/FORMAT.md, "A vehicle's colour and wheels"). 17,189 materials (15%) have their image; 319
  of these are 4 x 4 placeholders, not pictures, that the duplicates tables name. 2,617 named a texture
  the stores hold in DXGI 65 (alpha only, embedded as grey) or 29 (sRGB RGBA, a white 4 x 4), which
  builds before this one did not decode; those formats decode now (`picador_hi.zft` embeds 7 images,
  6 before), but the 115,309 materials were not counted again.
  A ped is several models, each its own entry (body, head, eyes, hair, each garment), and `convert`
  of the archive folder writes every one. A ped's textures are assigned by the game when it builds
  the ped, so a part converted by itself has only the images its own shaders name: about half of the
  heads come out untextured (cutscene archive: 135 of 246 head models have an image), and so do most
  clothes of the regular peds; `--join` (below) gives them stand-ins from the game's data.
  A vehicle fragment comes with its wheels: the rim and the tyre its first recipe names (models of
  `levels.rpf/levels/americas/vehicles/vehicles_wheels.rpf`, the same for every vehicle) are written
  into the vehicle's file at each wheel bone, at the size the game works out: the tyre's radius and
  width from the wheel's bound in the fragment and the recipe's size features, the rim's radius as
  the part of the tyre the recipe gives (picador: tyres of 0.3125 m, rims 0.7 of that). 260 of the 307
  vehicles with recipes get wheels, 2 to 18 each. The sizes and the scaling follow the game's code;
  which two bones of a tyre follow the rim, and when a right wheel's rim is mirrored (a tyre never
  is), are taken from the models, the metadata and a picture of the game, not from the code, and so
  is the order of a recipe's size features where two of them disagree (4 vehicles). The wheels come out white: their shaders
  name no diffuse texture, the rim's names a normal map and a packed material map (an atlas of bolts and
  treads) and none of its values looked like a colour, and what the game colours rims and tyres with was
  not found. They are not moved along the axle as some recipes ask, and come without
  calipers and brakes; a level-of-detail fragment gets the wheel models of its level when the name
  list has their names. Window glass (one shader) is marked to blend, so the panes show the alpha of
  their texture; the wipers' sweep on a windscreen, a mesh whose shader has no parameter, stays
  opaque. Bolt-on parts (bumpers, exhausts, spoilers) are models of their own, which the game
  attaches when it builds the vehicle; `convert` writes each by itself
  (docs/FORMAT.md, "A vehicle's colour and wheels").
  Vertex buffer
  dictionaries (`.zvert`: other vertices for a model's triangles, used by the static vehicle props)
  go to glTF points, as they hold no triangles.
- A model with a skeleton (vehicles, weapons, props) comes into Blender with an armature: a bone for
  each of the skeleton's, with its name, its parent and its place, and the parts of the mesh that
  follow bones are skinned to them (up to eight bones a vertex), so a door or a bonnet turns with its
  bone. Those parts are an object of their own (`..._skinned`) beside the rest of the mesh. A ped is
  split over entries: its skeleton is a fragment of its own (in `metaped_fragments.rpf`; the adult
  male body's converts to an armature of 560 bones), and its body parts name their bones by hash
  alone. A body part converted by itself therefore comes in with weights but with its bones at the
  origin, named by the hash (8 hex digits) where the executable's strings do not have the name.
- A whole ped in one file: `convert <archive> --join <pattern> --skeleton <entry>` writes every model
  of the archive whose name matches the pattern (`*` and `?`; give `--join` several times to pick a
  head, a shirt, trousers) into one `.glb`, named after the first entry the first pattern matched (the
  parts it took are printed), on the bones of the entry
  `--skeleton` names. In Blender that is one armature, with the skeleton's bones under their parents
  and in their places, and one object a part, each following the armature: a bone a part names is
  the skeleton's bone whose name has the same hash. A part does not say which skeleton is its ped's,
  so you name it: a fragment of `metaped_fragments.rpf`. The game's ped definitions say which
  (`packs/base/data/metapeds.zmt` in packs.rpf converts to XML: each of its 2,714 definitions holds
  the name hash of its fragment in the member `_0x93124EBD`; 1,491 name the adult male body's and
  906 the adult female body's). The male body fragments hold the same bones in the same places, the
  female, child and infant ones do not; on the wrong one the bones do not lie in the limbs (a male
  body's vertices are 0.09 from their bones on the male skeleton, 0.52 on the child's). Five parts
  of a cutscene ped (body, jacket, two heads, eyes): 1.5 s, a file of 1.9 MB, an armature of 604
  bones, and turning the upper arm bone turns the sleeve and the arm in it. Bones a part holds
  itself and the skeleton lacks are given in the frame of one of the skeleton's bones that the part
  does not name. The face rig (43 bones in the eyes and in one kind of head) has two top bones; the
  one the game's fragments hold, under their head bone, is hung on the head bone with its 17 bones,
  the eyeballs among them: turning the head turns the eyes with it (434 of 434 eye vertices). The
  others stay where the part puts them, at the top of the armature: the rig's other top bone with
  its 26 bones (60 of the 302 vertices of one kind of head follow them), and the garment bones of
  clothes. Such a part stands right but does not follow the body's bones when you pose them (the player's T-shirt,
  trousers and boots follow garment bones only); `convert` prints how many bones a file has that
  the skeleton lacks, the parts it took and the stand-ins it left out. A pattern `<archive>/<pattern>` (`/` or `\`) takes parts of another archive,
  and a pattern that matches no model is an error, so no part goes missing unsaid: a ped is spread
  over several (arms and hands, legs and feet, heads and garments each have archives of their own).
  Which parts make a ped is not listed in one place: the game's kits list, per slot, the parts a ped
  is picked from, and the game picks; you name the parts. How to pick them, for an ambient woman (run
  from the game folder; relative and absolute entry paths give the same file):
  - Part names read `<kind>_<body>_<number>_<style>...`: `fr1` is the adult female body and `mr1` the
    adult male one, whose skeletons are `ambient_femalebody.zft` and `ambient_malebody.zft` of
    `metaped_fragments.rpf` (a ped's definition names it: `metapeds.zmt`, above).
  - Face: `head_fr1_lat_035_m_full+hi.zdd` is the face (8,983 vertices, 18 cm wide);
    `head_fr1_lat_035_m_eyes_full+hi.zdd` is only the eye region (434 vertices, 8 cm wide) and carries
    the eyes. One pattern, `head_fr1_lat_035_m_*full+hi.zdd`, takes both. That face, like every head
    that is not a base head, comes out plain grey; for a textured face take
    `head_fr1_base_000_m_*full+hi.zdd` instead. A part of `metapeds_e.rpf`
    (`eyes_fr1_000+hi.zdd`) is a second pair of eyes on top of them.
  - Skin: `hand_fr1_000_nude_cull+hi.zdd` of `metapeds_hand.rpf` is the skin from the neck to the hands
    (torso and arms), not the hands alone; `feet_fr1_000_nude_cull+hi.zdd` of `metapeds_f.rpf` is the legs;
    `hand_fr1_000_tshirt_a02+hi.zdd` is the arms for a T-shirt. Skin has a texture where a kit lists
    the part (the base heads of most ambient peds, their arms and legs; the overweight male's `mo1` base
    head, hands and feet are plain too), else it is plain.
  - Clothes: tops in `metapeds_t.rpf`, trousers in `metapeds_p.rpf`, shoes in `metapeds_s.rpf`; hair in
    `metapeds_hair.rpf`, whose parts are stand-ins (below).

  ```
  m=packs.rpf/packs/base/models
  vicerpf convert $m/metapeds_head_fr.rpf -o out --join "head_fr1_lat_035_m_*full+hi.zdd" \
    --join $m/metapeds_t.rpf/tshirtcrewneck_fr1_001_slim_cc_un_short_full+hi.zdd \
    --join $m/metapeds_hand.rpf/hand_fr1_000_tshirt_a02+hi.zdd \
    --join $m/metapeds_p.rpf/pantsjeans_fr1_007_regular_mw_long_full+hi.zdd \
    --join $m/metapeds_s.rpf/shoessneakers_fr1_000_low_fh_full+hi.zdd \
    --skeleton $m/metaped_fragments.rpf/ambient_femalebody.zft
  ```

  `--clip <entry>` adds an animation clip (`.zcd` of anim.rpf) to each model it writes, as a glTF animation
  Blender and other tools play: every bone rotation and translation of the clip for a bone the model has, the
  game's z-up turned to glTF's y-up as the bones are. The root's and the mover's tracks are left out (they hold
  the clip's facing and root motion and would turn the skeleton away from its parts), so the ped animates in
  place. The format is in FORMAT.md, "Clips".

  ```
  vicerpf convert ... --skeleton $m/metaped_fragments.rpf/ambient_femalebody.zft \
    --clip anim.rpf/anim/ingame/gameplay/locomotion/clip_female_generic.rpf/gameplay@locomotion@female_generic@normal@standing@high_heel@var_01@walk@stance_neutral.zcd
  ```

  ![The ped above at rest, then at three frames of the walk, in Blender](images/clip-walk.png)

  The ped above at rest (left), then 1, 2 and 3 seconds into a high-heel walk, rendered in Blender 5.1 from the
  file `convert --clip` wrote: 135 channels, 19.4 s. The shoes tilt because the clip is for high heels and the
  sneakers aren't; the body shows through the shirt where it bends, since the game's cloth is not exported.
  A part whose shaders name no base colour the texture stores hold gets a stand-in from the game's
  data, not the image the game draws: the base colour the kits list for the part (the skin of arms,
  hands, legs and of the base head of ambient peds), else the base colour of its texture set. A
  part the kits list in several skin tones takes the one whose normal map it names, else the first
  in the file: the game picks the tone per ped, and how was not found, so one ped's head, hands and
  feet can come out in different tones. A part's textures are named after its texture set (the
  part's name without its last word), one name for each kind of map (docs/FORMAT.md, "Models"); the
  set's base colour is taken only when the part itself names a texture of the set. In the game
  clothes take their colours from a material system at run time (a material ID map and material
  textures), not from that image; the set's base colour is its own, so a shirt shows the colour of
  its set. Joined whole, the player's 110 high-detail parts have 99 objects with an image (7 before)
  and the 465 parts of one garment archive 414 (16 before); 1.3 s for the player in a T-shirt,
  jeans, boots, arms and hands. Not textured: a head whose shaders name no texture, that
  no kit lists and whose set has no `_ab` (the player's head, and nearly every cutscene ped's head
  that names no image of its own: no kit lists those), a child's head, hands and feet (no kit
  lists them either), and hair (the game draws it from strand data that vicerpf does not read, and the
  ped archives hold stand-ins: of the 553 models of `metapeds_hair.rpf`, 531 are one triangle 1.5 cm
  across and 7 a cube half a metre wide on the origin, which a ped would wear as a box at the pelvis;
  `metapeds_s.rpf` has one such cube too, an accessory; `--join` leaves such a cube out and names it,
  so a ped joined with a hair is bald unless the hair is a real model). `--join` leaves a watch out
  too, and names it: its model lies at the ped's feet, and where the game puts it on the wrist was not found.

`convert` prints how many entries it wrote, how many it did not convert (a form it has no converter for,
or one of the limits above that vicerpf does not read, array and volume textures and sounds of a codec it
does not decode, each counted with its reason: not a failure) and how many failed (an entry it should
have read), and exits with status 1 when at least one failed.

bcpack-rs (MIT OR Apache-2.0, https://github.com/Ahmet-Dedeler/bcpack-rs) by Ahmet Dedeler decodes
BCPack and BCn; forge9 (MIT) parses PSIN; see THIRD_PARTY_NOTICES.md.

**And back.** Edit what `convert` wrote and give it to `mod pack` (or `mod install`) in the same layout.
`-o` is the mod folder then, or its folder for that archive (`-o mymod/pack/story000`). The
original entry is the template, and an unedited file gives back the entry's own bytes. Extensions are
taken in any letter case (`.PNG` is `.png`). A JSON or XML file saved with a byte order mark (Notepad,
PowerShell) is taken; UTF-16 or another encoding is refused with the file and the sentence to save it as
UTF-8. A refusal names the file and says what to give instead.

- `<entry>.xml`: a PSIN file's or a PSO resource's values (numbers, vectors, names, enums), written
  in place; references can not change, and items may be added to arrays and maps (below). A PSIN
  file's checksum (CHKS) is
  recomputed; a resource has none. All 2,573 PSIN files of data.rpf come back byte for byte unedited
  (17,766 in the package), and so do all 259,783 PSO resources that are not text tables (converted
  and applied in memory). In every map
  of data.rpf the keys are in ascending order (some repeat a key; a few enum keys are in order only
  as signed numbers); an edited key is written as given and its order is not checked (whether the
  game needs it is not known). XML from earlier builds (its root element has no `block` attribute)
  started at the first block and showed maps as hex; it is still applied that way, so old mod folders
  give the same bytes as before. A `block` that is not the root's block is refused, and so is XML
  without `block` for an older-form file (earlier builds wrote its schema only, an empty `<psin>`
  element) or a resource. Earlier builds showed member type 48 as one number and 50 as two (they are
  two and three floats): such a value applies unedited, and is refused when edited. A value is taken
  by its place, so what is not a value is checked against the entry and refused with the member and
  line: a tag that is not the member's (its name, or `_0x` and its hash), a changed `type`, an
  element added or dropped. So is a number its member cannot hold: an integer or enum past its width
  (with the range), a float past ±3.4e38 (±65,504 for a 16-bit float), which would become infinity.
  Items may be added to an array or a map (copy an `<Item>`, raise `n`), anywhere in it (a sorted
  map's new key at its place); the old items stay in the file, unused. A new item is a copy of an
  item of the same shape (types and array sizes), with everything it points at copied too, so copy
  an existing `<Item>` whole. Mark it `<Item new="1">` when it goes anywhere but the end: then it
  goes in at that place, even when the items hold arrays of their own. An item put in before the
  end moves every item after it one place on, and nothing else is renumbered: a value elsewhere that
  points at those items by their index (a parent index, for example) must be changed by hand. A hash map takes a new
  pair the same way: `<Item new="1" key="...">`, anywhere among the others. The key can be a hash, a name or a number,
  as the others in the map are. A map that would be more than 7/8 full gets twice the room,
  and its pairs then come in another order. The game ran with a mount table of 59 pairs, three packs of your own. A first pair in an empty map (`n="0"`) and a changed key are refused. A new pair in the mount table (`appdata0.rpf/install.dat`) works in the game: it mounts a pack of your own, whose change set then
  runs. That needs mod loader v0.2.6 or newer: with an older one the game does not find the added archive, and stops at start if the pack is in the start-up set. New pairs in other hash maps have not been tried in the game. New array items were: the colour table
  (`aeedada88c420773.zmt`) with 8 colours added to its 1,010.
- `<entry>.xml` of an RBF0 file: the file is written again whole from the XML, so values, strings,
  text and attributes change, and elements can be added or removed. An attribute's string holds up to
  65,535 bytes (its length is a u16); an element's text any length (a u32, which the game's reader
  takes in pieces: docs/FORMAT.md, "RBF0"); an integer must be an integer, 4 bytes in a file without
  a version word; `<rbf version>` is 1 or absent, as in the game's files. What it does not take is
  refused with the element and line: text beside child elements outside `<rbf-text>`, a value of the
  wrong kind, elements nested more than 256 deep. All 1,493 come back byte for byte unedited.
- A file that names no entry is added under its path's name (`data.rpf/7586dd004de05e68.rpf/phone/app_x/flow/app_x.zmt`
  is name64 of `phone/app_x/flow/app_x`, type `zmt`); RBF0 XML (`<rbf>`, as `convert` writes it) is added
  as the RBF0 file it describes, named without `.xml`. Seen in game: a phone app's flow and screen
  added this way opened from the launcher. A name of 16 hex digits (`4f3db8e29dfc7de2.zmt.xml`) is
  taken as the hash it spells, as for a replacement; such an entry gets no 32-bit hash, which is not known.
  An added `.xml` must be UTF-8, as a replacement must; an `<rbf>` file that does not read is refused, not added as text.
- `<entry>.json`: a text table's texts by label. A label that is there twice, also as its hash, is refused. A changed text no longer than the old one goes over it;
  other changed texts go at the end of the last string page (a table keeps up to 1 MiB of text per page).
  When they do not fit there, every text of the table is written again into its own pages, the old texts
  nothing points at dropped and equal texts shared, and a new page is added only when those are full
  (issue #10). The game crashed on English `global` given 5 pages where it ships 3; repacked into its 3 pages,
  all 36,888 labels in Arabic letters (2.67 MiB) read back the same and show in the game (the fiftieth and
  fifty-second launches, 2026-12-19). Russian `global` ships 4 pages. A label the table does not have is added (by its name,
  which is hashed with joaat as the game's scripts hash it, or as `0x` and 8 hex digits), up to 7/8 of
  its map (`global`: 20,456 more); whether the game shows an added label has not been tried. A label left out of the
  JSON keeps its text; a label given twice takes the last text given.
- `<entry>.ztd/<texture>.png`: a texture, at its size. Every mip level is made from the image (box
  filter), encoded in the texture's own format (BC1-5, BC6H and BC7 by block_compression; BC6H from the
  PNG's samples as values 0 to 1, as a PNG holds no more range; RGBA/BGRA, 16-bit
  R from 16-bit grey, and the pixel formats from the PNG form `convert` writes, the exact inverse) and
  tiled the way the console reads it. BC1 has no half see-through pixels: one with alpha under 128 is
  see-through and loses its colour, and the rest are solid. Save the image without alpha when its alpha is something
  else, such as a height or a gloss mask. A line one pixel wide can go missing on the small mip levels. The levels made
  from a DDS with one level follow the same rule. Only what the image changes is encoded again: a block of 4x4
  (a pixel, in a pixel format) keeps its stored bytes when none of the level-0 pixels it is made from
  changed, so a painted square changes its own blocks and the mip blocks made from them, and the rest
  of the texture, the game's own mip levels included, stays as it was. A 16-bit PNG of an 8-bit
  texture's own pixels changes nothing. A texture name that differs from the dictionary's only in
  letter case is refused with the name to give.
- `<entry>.ztd/<texture>.dds`: a texture as DDS, taken without decoding when it has the texture's own
  size and format: its levels' bytes become the texture's. The DX10 header is taken, and the FourCC
  forms of the same formats (DXT1, DXT3, DXT5, ATI1/BC4U, BC4S, ATI2/BC5U, BC5S, and the D3DFMT numbers
  111 to 114 of R16F, G16R16F, A16B16G16R16F and R32F); a format's sRGB and UNORM forms count as one. A
  DDS with fewer levels than the texture: the missing ones are made from its last level by the box
  filter, where vicerpf decodes and encodes the format (not BC2, BC6H, DXGI 10 and 41: refused); levels
  past the texture's are left out. Another size or format, a cube map, a volume or an array is refused
  with what the texture is. A `.png` and a `.dds` for one texture in one folder are an error naming
  both. `convert --dds` of all 2,612 dictionaries and back gives each its own bytes (an ignored test);
  `mod pack` of 57 dictionaries of textures.rpf and data.rpf (387 DDS files, 92 of them BC6H) rebuilt
  each with the bytes `cat` gives of the game's.
- `<entry>.wav`, or `<entry>/<NNN_hash>.wav` for one sound of a pack, when `convert` wrote a WAV for it
  (a PCM sound): the WAV's samples replace the sound's, and the header's sample count and rate follow the
  file; a loop start the new length does not reach is cleared, and the sound's peak levels are measured
  again. The WAV must be mono and 16-bit PCM (its extensible form too); a WAV of another kind, a `.wav`
  for an Opus sound, an `.opus` for a PCM sound and any file for a sound of codec 0x02 or 0x05 are refused.
- `<store>.ttpf/<texture>.png` (a loose texture store, `data/ttdb/ui/ttdb_ui.ttpf/filter_story.png`):
  a store's texture, at its size, in the store's own format, every level the store holds made from the
  image as above. Its chunks are written again as zlib; every other texture keeps its stored bytes. An
  unedited PNG changes nothing: `ttdb_ui.ttpf` (845 MB) comes back byte for byte. `<store>.ttpf/<texture>.dds`
  is taken as a dictionary's DDS is; of the 2,547 store textures read through src/texture.rs (not
  bcpack-rs), each one's own DDS and PNG change nothing (an ignored test). A PNG for a texture the store
  does not have adds one under that name, in the form of a
  texture of the same size that vicerpf reads: of those, the ones of the first DXGI format found of BC7
  sRGB (99), BC7 (98), BC3 sRGB (78) and BC3 (77), else all, and of them the form (format, tile mode,
  levels) most have, then the first in the store. So one BC7 sRGB texture of that size gives the added
  one its sRGB form, even beside many BC7 ones. A PNG or DDS of another size than a texture the store has
  gives it that size the same way: it takes the form of a texture of the new size, the index entry of its
  hash is replaced, and its old chunks stay in the file unread (`a_texture_of_the_ui_store_takes_a_new_size`
  gives a 128 x 128 texture of `ttdb_ui.ttpf` 256 x 256 and reads the store back). A size the store has no readable texture of is refused,
  and in a store named `_<i>_<n>` (`ttdb_maps_3_7`) a texture whose hash & n is not i: the error names
  the store it belongs in. `mod pack` and `mod check` warn for each one added, naming the file and the hash,
  since a misspelt name adds a texture nothing reads. They also warn when a picture with half see-through
  pixels (more than 1 in 20) ends up as BC1, which has none, and name the next larger size at which the store
  has a BC7 or BC3 texture. `ttdb_props.ttpf` has only BC1 at 256 x 128, for example, and BC7 at 256 x 256.
  Stretch the picture to that size. A model still looks right, because its UVs stay the same. A phone or menu
  picture may come out in the wrong shape, that is not tested. Seen in game: three added to `ttdb_ui.ttpf`,
  drawn by name in a phone screen (each declared in its flow as a tiled texture resource).
- `<entry>.glb`, a model (`.zdr`, `.zdd`, `.zft`) as `convert` wrote it, edited. The moved vertices, normals
  and texture coordinates (every UV set the entry has) go back into the entry's own vertex data, the bounds and the meshlet radii
  follow, and nothing else changes: a glb you did not edit gives the entry's own bytes (checked on 6,780
  models). You can move, scale, sculpt and re-UV in Blender, on the mesh or on its object. Keep the faces:
  the same triangles in the same order, so no loop cuts, extrudes, deletes or merges. Blender may write
  vertices in another order or twice; that is taken. A different number of triangles, a mesh left out or
  added, another material, another skeleton or a moved bone is refused, and the message says what to do.
  Keep the number and the order of a mesh's UV maps, or only the first: a file with one of the others gone is refused.
  Not written: bone numbers and weights, tangents, colours, a UV set the entry does not have, a set that
  holds packed bits and no coordinates (`TEXCOORD_5` of the cars checked), the lower
  levels of detail and a fragment's collision, so a part with a normal map may light wrongly where you
  changed its UVs. A changed normal turns the tangent with it in a model that keeps both in one word (most props).
  A skinned mesh (one that follows bones) takes its vertices, not its object's matrix, as glTF says. A meshlet's radius grows by what its vertices moved; its centre and cone are not known,
  so a part pulled far out may be culled early at the screen's edge. Textures stay: use `<entry>.ztd/<texture>.png`.
  A vehicle's wheels in the same glb are other entries and are skipped.
  For a model with other faces (a cube, your own prop), `vicerpf fit <donor>.glb <model> -o <entry>.glb` makes
  that glb from a donor prop: `<model>` is a `.glb` or an `.obj`, and each of its triangles takes a triangle of
  the donor's largest mesh that shares no corner with another taken one; every other vertex goes to the middle
  of your model, where the triangles left over fold away. A corner with no normal (an OBJ without `vn`) gets its
  triangle's face normal. The donor needs at least as many free triangles as
  your model has (it says how many it can give). Copy the packed entry under a new name and give it an
  archetype to make a new prop (see `mod pack --loose` under Mods). Limits: the collision stays the donor's, far away
  the donor's lower levels of detail still show, and a model with hollows can show a folded triangle.
- `<entry>.glb`, an animation clip (`.zcd`): the glTF animation named after the clip (as `convert --clip`
  adds it to a ped's glb), edited. Each bone's rotation and translation channel sets that bone's track,
  sampled at the track's frames, and tracks with no channel keep their values. The clip keeps its bones,
  frames and length; a sequence whose values did not change keeps its bytes, so a glb you did not edit gives
  the clip's own bytes. A changed sequence is written again with static and 16-bit channels, at the end of
  the clip, so the clip grows (a female walk with one arm turned: 128 KiB to 320 KiB, a whole 64 KiB block, as
  the page map has no slot for a second). Bake cubic splines to linear keys first. A changed clip plays in the
  game (the twenty-ninth to thirty-third launches, below); a picture check of the pose is not done yet.
- A sound from any common file: `<NNN_hash>.wav` (PCM of 8 to 32 bits, or float, any rate and channels),
  `.ogg` (Ogg Vorbis), `.flac` or `.mp3` is decoded (lewton, claxon, puremp3), given the stream's channels
  (mono is the average) and rate (linear interpolation), and encoded as the stream holds it: Ogg Opus in
  20 ms frames by ropus (a pure-Rust port of libopus, so the pre-skip is libopus's 312) for an Opus stream,
  a 16-bit mono WAV for a PCM one. A 16-bit mono WAV at a PCM stream's own rate is taken as it is. The
  peak levels (tag 0x36) of a replaced Opus sound are measured again from the new sound, as for PCM, and
  so are its loudness records (tag 0xB2: a level for each 400 ms window, every 4,800 samples). In issue #14
  the old peaks cut words out of a dubbed scripted line: in a blind test under Darner, lines given the old peak
  list dropped exactly the syllables where it says 0, and lines given the old loudness records did not drop any.
  Measuring the peaks again (since 0.5.0) is the fix. The loudness records do not decide whether a line is heard,
  for scripted speech under Darner nor for Jason's ambient speech under larp, where a replaced line played at its
  own level with every record set to -100 dB (the sixty-second launch, below); they are written again anyway.
  `convert --wav` writes Opus sounds as 16-bit WAV at 48 kHz (pre-skip left out). On the real package the
  pause menu's music pack decodes, and a stream replaced from a 3 s WAV tone reads back 3.02 s long at the
  tone's loudness (`a_game_sound_is_replaced_from_a_wav`).
- A new sound in a pack: `<entry>/new_<name>.<ext>`, any of the sound files above. Only in a streamed pack:
  a pack the game loads whole (746 of the 5,125, listed in its audio metadata) must keep its size, so a mod that
  grows one, by a new sound or a longer one, is refused with that reason (FORMAT.md, AWC sounds). Its stream's id is the
  joaat of the name in 29 bits, as the pack's ids are, or the name itself when it is 8 hex digits
  (`new_0f59ec87.wav`). The new stream is a copy of the pack's first Opus sound (or PCM one, when it has
  no Opus sound) with the file's sound in it, and goes where its id sorts: all 71,676 packs of the
  package keep their streams in the order of their ids (4 have one id twice). The header's tables grow
  with it: its first tag in flag 0x10000's, and a 0 in flag 0x200000's (what those values are is not
  known; the music stream's is 0, and sounds replaced in the tenth launch kept theirs and played). An id
  the pack has is refused, and so is a pack with no Opus or PCM sound (the music packs, and banks of
  codec 0x02 or 0x05). On the real package two sounds added to a prop's pack of 117 read back as the
  tone, and the 117 keep theirs (`a_sound_is_added_to_a_game_bank`). The game finds a sound through the
  sound metadata, so a new one plays only once something there names it.
- `<entry>.opus`, or `<entry>/<NNN_hash>.opus` for one sound of a pack: Ogg Opus, mono or stereo as the
  sound was (`ffmpeg -i in.wav -c:a libopus -frame_duration 20 out.opus`). An AWC stream has no place
  for the Opus pre-skip and is read with libopus's 312 samples, so a file of another pre-skip (libopus's
  low-delay mode, or 2.5 ms frames: 120) is refused, as it would play 192 samples off. NNN picks the
  sound; the hash is the stream's id and must be it (builds up to d0e58a3 wrote another number for
  packs with flag 0x10000, which is taken too, so their folders still go back). The packets go
  into 2 KiB pages with a new seek table and sample count. Music streams (radio songs, score stems) take
  one file per channel and are laid out again block by block; a one-channel stream laid out from its
  own packets is byte for byte the stored one (all 243 music streams of a sample check out).
  A replaced sound's old bytes do not stay in the file: the file is laid out again as the game's own
  are (each tag's data after the one before, in the original's order and with its padding, nothing after
  the last), so replacing a sound or a music stream with one of the same size gives a file of the
  original's length.

Tested: a 36,888-label table, a BC3 dictionary of 45 textures and a 28-sound AWC come back byte for byte
unedited; edits read back as made (an ffmpeg-encoded sound decodes to the same PCM as the file given).
`vicerpf mod check` lists what would not go back before anything is written. Three packs with PCM sounds
(horns, whose other 155 sounds are Opus, and two more) converted and packed unedited gave their own
bytes; sounds of horns replaced by WAVs of 6,377 (the same), 5,000 and 30,000 samples read back as
given, the entry gaining exactly the change in the data and the padding of the game's own files, and a
music stream whose eight channels were replaced by Opus files of the same packets came back at its own
length, differing only inside the packets.

**Blender add-on.** `tools/blender/vicerpf_import.py` adds File > Import > GTA VI model (vicerpf) to Blender (4.2 or
newer; checked on 5.1). It runs vicerpf on your game folder to convert one model, a vehicle with its wheels and
paint, a prop or a ped part, with an animation clip if you give one, and imports the glTF. Install it with Edit >
Preferences > Add-ons > Install from Disk, then set vicerpf.exe (empty: the one on PATH) and the game folder in its
preferences. From Blender, File > Export gives FBX and OBJ of what came in; vicerpf itself writes glTF only.
`blender -b --factory-startup -P tools/blender/test_import.py -- <vicerpf.exe> <game folder> [model] [picture.png]`
imports a model with it headless and says what came in: picador_hi.zft gives 11 meshes, 147,531 vertices, 34
materials and 9 images.

## Plugins

A format vicerpf does not know can be added without changing it. Plugins are programs, and they run with
your rights: they are loaded only from `VICERPF_PLUGINS` or the `plugins` folder of vicerpf's data folder
(never from beside a name list a command is given), and a run that loads any says on stderr which and from
where. A JSON manifest in that folder names the entries it takes and two commands, in any
language. `convert` runs the first with the entry on stdin and writes its stdout to `<entry>.<ext>`;
`mod pack` runs the second with the edited file on stdin (and the original entry in the file named by
`VICERPF_ORIGINAL`) and stores its stdout. A plugin comes before the built-in converters.

In the window (`vicerpf gui`) an entry a plugin takes gets a tab named after the plugin, which shows its output: as
a picture when its extension is png, jpg, gif or svg, else as text. A plugin the window runs can read the rest of
the package itself: `VICERPF_GAME` is the game folder, `VICERPF_EXE` the game's executable and `VICERPF_BIN` this
vicerpf, so `"$VICERPF_BIN" cat "$VICERPF_GAME/audio.rpf/core.metadata.rpf/config/packlist_rel.txt"` gives another
entry and `"$VICERPF_BIN" whatis <hash>` a name. A plugin's output that is text also goes into `search build`'s
full-text index (in place of vicerpf's own reading of that entry) and into `refs build` (the names in it count as
the entry's).

```json
{ "name": "zdr-obj", "match": "*.zdr", "magic": "", "ext": "obj",
  "convert": ["python", "zdr2obj.py"], "back": ["python", "obj2zdr.py"] }
```

A Python file in the same folder is a plugin by itself (a hook). It names what it takes and makes in
module-level names (`MATCH`, `EXT`, optionally `MAGIC` as bytes; one of `MATCH` and `MAGIC` is needed, each a
literal) and defines `convert(name, data)` and, to go back, `back(name, original, data)`; both return bytes.
vicerpf reads the file to see that (Python's `ast` parses it; nothing in it runs) and runs it, with the
system's Python (`python`, else `python3`) through a runner it carries, only when it converts an entry, so it
needs no manifest. The extension has no dot in it (`obj`, not `lf.txt`):

```python
MATCH = "*.txt"   # the entries it takes (a glob on the name)
EXT = "rev"       # convert writes <entry>.rev
def convert(name, data):
    return data[::-1]
def back(name, original, data):   # mod pack: the edited <entry>.rev gives the entry
    return data[::-1]
```

What a hook prints, and anything it or a program it starts writes to standard output, goes to stderr; a hook
that raises fails its entry with the exception's message. A `.py` file without a top-level `convert`, or with
neither `MATCH` nor `MAGIC` as a literal, is left alone (it may be the helper of a command plugin, and its
top-level code never runs when the folder is looked at); one that does not parse is
skipped with a message and does not stop other commands. When a hook and a manifest both take an entry, the
one earlier by file name runs. Each call starts Python, so a hook adds about a quarter of a second to every
run and to every converted entry. A machine without Python says so once and keeps the built-in converters.

Programs built on vicerpf-core implement `vicerpf_core::plugin::Converter` instead, and vicerpf itself
calls all its plugins through that trait (the command plugins above are one implementation). What a plugin
cannot do: it is not shown in the window's preview, and it is not in the `search` and `refs` indexes (they
hold what the built-in converters read); it takes one entry and makes one file, with no access to the
archive, other entries or names (only `VICERPF_ENTRY` and the entry's bytes).

## Mount

```
vicerpf mount H:\GTA6\GTA6.Xbox.v1.0.2.1              # serves http://127.0.0.1:8090/ until Ctrl+C (--port for another)
net use V: http://127.0.0.1:8090/                     # Windows: the package as drive V:
```

The package becomes a read-only folder tree: every archive, nested ones included, is a folder, and
every entry is a file decoded when it is read, under its name. Any program can then open game files
directly (`dir V:\common.rpf\data`, an editor, a texture tool, ripgrep). It is a WebDAV share on
127.0.0.1, so no driver is needed: Windows maps it with `net use` (the WebClient service; files over
50 MB need its `FileSizeLimitInBytes` registry value raised), macOS Finder connects with Go > Connect
to Server, Linux with `gio mount dav://127.0.0.1:8090/` or davfs2. Startup reads every archive's table
(about 30 s for the whole package).

## Catalogs

`vicerpf catalog weapons <game folder>` lists the game's weapons from their metadata: each one's display name (as the
game shows it) and its base model, then the counts. With `--json`, an object a weapon:

```
vicerpf catalog weapons D:\GTA6
weapon_pistol_service  Duke 1922  w_pi_duke_01
...
112 weapons: 73 with a name (64 of them with a model), 39 without (not held by a player)
```

A weapon without a name is one no player holds (vehicle weapons, animals, kinds of damage), and says so. The
fields are in FORMAT.md, "Weapons".

`vicerpf catalog items <game folder>` lists every item the game gives a name to, from the 22 `idb_*` text tables of
data.rpf's `data/lang/american_final.rpf`: the kind (the table's name after idb_), the hash the game keys it by and
its name. 1.0.2.1 has 13,197: vehiclemod 4,955, clothing 3,207, shop_menu 1,396, cosmetic 1,039, vehicle 644,
weapon_mod 562, fee 484, weapon 362, weapon_decoration 219, consumable 97, commodity 47, phone_mod 45, document 31,
ammo 24, narration 23, tool 23, vehicle_weaponspec 12, valuable 10, container 9, bundle 6, core_item 1 and
currency 1. Props and interiors have no such table; they are catalogued from where their models are (below).

`vicerpf catalog export <game folder> -o <folder>` writes the things a mod or a menu picks from with keys that stay the
same in every build, as `<kind>.json` (a list of objects) and `<kind>.csv` for each kind. ViceHook's runtime catalogs
use the same form. Each entry is `kind`, `key` (the id the game takes for it, in lower-case hex: 8 digits for a joaat,
16 for a name64), `id` (its internal name where vicerpf knows it), `label` (the joaat of its text, 8 digits) and `name`
(that text in English, from the `idb_*` tables of `data/lang/american_final.rpf`); a part and a paint also have
`slot`, `models` and, for a step, `values`. Each kind comes from the file the game reads it from, so its count is the
game's. In 1.0.2.1 it writes 63,663 entries in 17 s:

- `weapon` (131), `clothing` (4,859) and `kit` (1,452): the items of those groups of the item database,
  story000.rpf's `data/itemdatabase/catalog_sp.rpf/catalog_sp.zmt` (an item is a `kEY`, its bytes low first, and a
  `Group`: E68A4A98, C2286F01 and B9B40A57). The key is the item key the scripts use, and also its text's label (a
  weapon's is the joaat of its WEAPONSPEC_ name: 63701876, "Duke 1922"). Most clothing and every kit have no text.
  The WEAPONSPEC_ names are not in the executable or the tables, so a weapon's id is empty.
- `vehicle` (327): each folder of packs.rpf's `vehicle_metadata.rpf` with a vehicleinfo, keyed by the name64 of its
  name (banshee: 4892be1f9e76de37, the key of the game's model table), its label the item key its metadata holds
  (member 0x73B59518, the key of its idb_vehicle entry).
- `ped` (2,715): each kit file of packs.rpf's `character_kits_streamed.rpf`, keyed by its entry's name64 (the
  model's: a_f_m_aa_corporate_formal_mixed_high_00 is 05fe32fb3876d61d), its id empty where the name list has no
  name for it (218). The game's model table has 2,714 peds.
- `part` (51,953) and `paint` (830): the records of the vehicle part catalogue, `common_vehicle` and
  `lights_and_vehicleinfo` of vehicle_metadata.rpf (52,783 between them, as the game holds), each a part id, its slot
  and its label (from data.rpf's `data/vehicles/common_vehicle` where these give none). A paint is a part whose slot
  is paint1_premix to paint5_premix. 33,855 parts have a label; it is not a key of the idb tables, so they have no
  name.
  `models` lists the vehicles whose `vehicleinfo` names the part (any `0x` value in it equal to the part id): 29,763
  parts are named by one model, 8,628 by several and 13,562 by none (wheels, tyres, paints, stickers and 25 parts
  named nowhere). So a part fits a car when the car is in `models` or `models` is empty. That is the data's answer;
  the game's own add routine checks neither.
  `values` is for the 356 step presets (rim size, wheel size, width, camber and the like): the record the step's
  member 0x61E1E572 names, with only the members that differ between the steps of its slot. Rim step 3459b82d is
  `{"3d37e0df": 0.7, "af61c6da": 0}`; wheel sizes are member 50a76e0e (-0.1 to 1.2), widths `width` (-0.18 to 1.0).
  The CSV has both as one field each, `banshee;deviant` and `3d37e0df=0.7;af61c6da=0`.
- `shopitem` (1,396): the entries of idb_shop_menu.

It needs no name list: the idb tables, the part catalogue and the vehicles' folders are found by their names' hashes
(the 327 folder names are built in, from vicerpf's own list), and a kit with no name in the list keeps its key with an
empty id. With an empty list the files are the same but for those ids.

Checked against what ViceHook read in the game (17 entries of weapon, clothing, kit, vehicle, ped and part, in
1.0.2.1 under larp): every key is in the export, with the same id, label and name where the game gave one.

`vicerpf catalog glb <game folder> <kind> <key> -o <file.glb>` writes the model of one entry of the export as one
glTF binary to make a thumbnail from. The kind is `vehicle`, `weapon`, `ped` or `clothing` and the key is the export's. It exits
0 with the file written, or non-zero with a one-line reason. The file holds only the highest level of detail (a ped or
a clothing item: the one its kit names), with no glass, skins or animation, and each material keeps only its base colour texture,
embedded as PNG at 512 pixels a side or less (the rest of a material keeps its colour factor). Only a person needs the
name list: some textures of their parts are found by the part's name. With an empty list the barstaff `301ae4367f491ee3`
has a texture on 11 of its 37 materials, not on all 37, and the command says so.

- A vehicle is its body, `<folder>_hi.zft` in one of the 45 vehicle archives of levels.rpf, with its rims and tyres
  at the wheels and its paint, as `convert` gives it. The banshee takes 3.5 s and comes to 7.8 MB.
- A weapon is put together from its parts. Its weaponinfo lists the parts and, for each slot (frame, barrel, grip,
  magazine, slide, sights), the options. An item can have a build of its own: the hammer's weaponinfo holds the
  wrenches and the mallet too. A slot takes its first option whose condition holds, with the tags of the default parts
  on. A slot whose first option is a shared attachment (a scope, a light, a muzzle device) stays empty, so a mount for
  a scope does too. Each part goes where its root bone `AAP_<x>` meets the bone `WAP_<x>` of a part already placed
  (the frame on the root's WAP_Frame, the barrel on the frame's WAP_Barrel). Melee and thrown weapons are props: a
  wrench, a gas can or a volleyball. In 1.0.2.1, 116 of the 131 weapons come out. The other 15 have no model: Unarmed,
  the Sticky Bomb and 13 items with no name. A gun's own textures mostly don't come through yet, so its parts have
  their colour factor; a prop's do.
- A ped is what its kit (`character_kits_streamed.rpf`) wears, put on the skeleton its definition in
  `packs/base/data/metapeds.zmt` names, as `convert --join` does it. An animal wears the first outfit of its kit: the
  tiger is its body, head, eyes, teeth and two fur layers, with their textures. A person wears the first outfit tagged as
  a character, and the head and the body that outfit names. A part names its drawable by name64, or the part it is a
  style of. The drawables are `.zdd` files of the 33 metapeds archives of packs.rpf. A person takes 3 to 6 s and comes
  to 2 to 4 MB. In 1.0.2.1, of every tenth ped of the export (272), 269 come out. The other 3 name drawables that are
  not in those archives, and exit non-zero. The two playable characters, `player_story000_00` and `_01`, are refused for
  the same reason. So is a ped with no body to draw: the kit of nine, `cs_tomas_kid` for one, holds only a hidden polygon
  of two triangles, and that of `m_rob_veh_m_03` only a mask.
- A person's picture is not how they look in the game. Most people of one sex have the same face, the base head,
  because the game shapes and colours a face when it builds the ped. Only the eyes are the ped's own. A few have a head of
  their own. Most have no hair or beard. The colours and the skin tone are stand-ins and can differ from one part to the next. Skin shows through
  clothes and shoes in places. A watch is left out, because its model lies at the ped's feet.
- A clothing item is one piece on its own, with nobody in it: for now, one that is a part of a playable character's
  kit (`player_story000_00` or `_01`): 269 of the export's 4,859, and one more whose drawable is not in the archives. The item's part names the part it is a style of,
  and that one lists its shapes, each with a drawable. The picture is of the shape named Base, or of the first one
  where there is no Base. Styles of one part share the drawable, so their pictures are the same: the game puts a
  style's own colours on with its material system, which this does not read. Any other item exits non-zero.

`vicerpf catalog peds <game folder>` lists the peds' base fragments, packs.rpf's
`packs/base/models/metaped_fragments.rpf` (a ped is one of them dressed with the parts its kits list), each with its
kind by the prefix of its name: 330 in 1.0.2.1, 122 mammals (crm_), 77 birds (crb_), 57 fish (crf_), 31 reptiles
(crr_), 22 human bodies (ambient_), 7 amphibians (cra_), 6 crustaceans (crc_), 6 animals of the older naming
(a_c_) and 2 insects or spiders (cri_). `--glb <folder>` converts each one there, for `tools/render_glb.py`.

`vicerpf catalog props <game folder>` lists every prop model, the `.zft` fragments and `.zdr` drawables of the
archives under levels.rpf's `levels/americas/props/<category>/`, each with its category (the folder), its archive and
its kind. 1.0.2.1 has 36,457 in 27 categories: commercial 5,793, signs 5,014, roadside 4,846, level_design 3,063,
furniture 2,972, batchslod 2,856 (whole groups of props in one low-detail model), interiors 2,116, lighting 1,939,
building 1,681, storage 1,071, industrial 952, doors 848, recreational 765, vehicles_static 660, garden 305,
electronics 295, destruction 257, motorsport 248, tools 223, vfx 152, statues 134, rural 131, vendor 46, structures
44, secmotion_hair 26, code 18 and animation 2. The `_metadata` archives beside them hold the archetypes, not models,
and are left out. `--glb <folder>` converts each prop there.

`vicerpf catalog interiors <game folder>` lists every interior, an archive under levels.rpf's
`levels/americas/interiors/<kind>/`, with its count of models: 91 in 1.0.2.1, 52 unique and 39 instanced (one
building used in several places). `--glb <folder>` writes all of an interior's models together as `<name>.glb`. Its
picture shows the interior's outer shell from the side, so it says what the place is shaped like, not what is in it.
The largest (dn_interiors, 2,318 models) take minutes and several GB each.

Pictures: `--glb <folder>` also writes each named weapon's base model (its `_hi` entry) there as `<id>.glb`, and
`tools/render_glb.py` renders every `.glb` of a folder to a PNG beside it with Blender (any recent version, no
add-ons): `blender -b --factory-startup -P tools/render_glb.py -- <folder> 384`. It looks along the model's
thinnest axis (a weapon side-on) and crops the picture to what is drawn. The 64 weapons with a model render; most
guns come out as dark grey shapes: the textures their models name are 4 x 4 (weapon_pistol_service's base colour is
a flat (63, 64, 63)), so the full-size ones are somewhere these models do not point to.

## Search and compare

```
vicerpf index H:\GTA6\GTA6.Xbox.v1.0.2.1            # once (2.4 s): find then reads the index
vicerpf find  H:\GTA6\GTA6.Xbox.v1.0.2.1 "*picador*"  # 0.7 s instead of 1.7 s
vicerpf grep  common.rpf VERSION_NUMBER -i           # entries whose decoded contents hold a string (not those over 64 MB: --max-mb)
vicerpf diff  old\common.rpf new\common.rpf          # or two game folders; --json for one object
vicerpf diff  old new --changelog changes.md --mods   # a Markdown changelog; installed mods it breaks
vicerpf diff  old new --things                      # vehicles, weapons, items, labels, natives added or removed
vicerpf refs-native H:\GTA6\GTA6.Xbox.v1.0.2.1 SET_PED_CONFIG_FLAG   # every script call of a native, with its arguments
vicerpf refs  H:\GTA6\GTA6.Xbox.v1.0.2.1 build        # once: what every entry mentions
vicerpf refs  H:\GTA6\GTA6.Xbox.v1.0.2.1 picador      # entries that mention it; for an entry path,
                                                    # also the entries it mentions, and for a
                                                    # model the textures its shaders name
vicerpf search H:\GTA6\GTA6.Xbox.v1.0.2.1 build       # once: the full-text index
vicerpf search H:\GTA6\GTA6.Xbox.v1.0.2.1 picador     # entries whose text holds the words, with the line
vicerpf hash  picador                                 # joaat and name64 of a text
vicerpf hash  joaat picador                           # only that hash, bare (also murmur, name64)
vicerpf whatis 0x59E0FBF3 --exe game_scarlett_master.exe   # names with that hash
vicerpf whatis -131971534                           # decimal, negative for a signed joaat
```

`refs build` reads every entry once, except those over 64 MB (resources: the virtual block, where references are)
and records each known name it finds: as text, as the joaat of a listed name (aligned u32), or as an entry's name64
(aligned u64). `refs <name>` then answers from a memory-mapped file. A 32-bit hash (`refs <game>
0x59E0FBF3`) is the joaat of the listed names that have it: it lists the entries that mention any of
them; a hash no listed name has is looked up in the full-text index below, when there is one (it finds
a label's hash in the tables that hold it). An entry's own list leaves joaat matches out (a u32 matches
one of a million names by chance about once in 4,000 values) and the text matches of names shorter than
6 characters (random bytes in a model spell `5c` and `69`, the names of sound packs) and of names that more
than 8 entries have (one word of a model found a `standing.zmt` in each of 52 folders: it does not say which
is meant) unless `--all`.
For a model (`.zdr`, `.zdd`, `.zft`) `refs` also lists the textures its shaders name, every map (the
diffuse, bump and specular maps and the rest of a shader's texture entries), each once with the maps
that name it, by hash (and name where the name list has one) and with where it is held: a texture store
(`data/ttdb/...ttpf` beside the executable) or a texture dictionary, found through the full-text index
below. The index records the archives and the name list it was built from, as the full-text index does,
and `refs` says when they have changed since.

`search build` reads every entry once (up to 64 MB; models, collision and vertex buffers are not read)
and builds a full-text index ([tantivy](https://github.com/quickwit-oss/tantivy)) of each entry's path
and decoded text: PSIN and RBF0 files as the XML `convert` writes, text tables as label and text, the names of a
texture dictionary's textures with their name64 (so a texture's hash finds its dictionary; a dictionary
whose textures do not all decode, 9 of the 2,612 in 1.0.2.1, is indexed by its path only), and entries
that are UTF-8 text. The other PSO resources (259,783 in 1.0.2.1: map files, vehicle metadata ...) are
indexed by their path only, and the summary says how many; `search <game> build --resources` indexes
their XML too. It is not the default: they decode to about 47 GiB, against the 1,074 MB index of the
rest. `search <game> <words>` lists the entries whose path or text holds all the words
(whole words, any case; `"two words"` in quotes is a phrase), each with the line that matched. Han, kana
and hangul are written without spaces, so there each character is a word and a run of them in the query
is a phrase. A hash is found with or without its `0x`. A query that begins with `-` (a word left out)
goes after `--`: `search <game> -- -word other`. Both indexes are kept in `index` beside the name list
(`--names` moves them with it). Neither is rebuilt by itself when an archive or the name list changes:
`refs` and `search` say so and answer from the index they have; an index built by an older vicerpf is
refused until `refs <game> build` or `search <game> build` is run again. `whatis` of a hash that no name has
looks in these full-text indexes: a label's hash answers with the table it is a label of and its text, a
PSIN field's hash with the files that write it (`whatis` takes no game folder: it reads the index of every
game folder built beside the name list, and does not say which one a path is from). Eight or sixteen digits of 0 to 9 can be hex or decimal:
both are looked up and each answer says which reading it is.

`find`'s package index (`index`) is kept beside the name list and used only while no archive (and not the name list) has
changed since it was built. `diff` matches entries by name and calls an entry changed when its trailer
digest or size differs, so it reads no file data; each side's keys come from its own executable.
Names are kept by hash, so the list made for one build names the same entries of the next; when a new
build adds entries the list does not name, `diff` and its changelog end by saying how many, and that
`names build <new folder>` adds the new build's names to the same list. `--mods` names each installed
mod that changes an entry the new build changed or removed, whole files and converted edits alike.

`diff <old> <new> --things` compares what two game folders hold instead of their entries, one line a change
(`+` added, `-` removed, `~` changed) and the counts of each kind after them; with `--json` one object a change,
`{"change", "kind", "key", "id", "name"}` (and `old_name` for a change), then the counts. A key is lower-case hex: 8
digits for a joaat, 16 for a name64 or a native's id. The kinds:

- `vehicle`: each folder of packs.rpf's `packs/base/data/vehicles/vehicle_metadata.rpf` (342 in 1.0.2.1), keyed by
  the name64 of its name.
- `weapon` (362), `clothing` (3,207) and `item` (9,628): the entries of the `idb_*` text tables of data.rpf's
  `data/lang/american_final.rpf`, keyed by the item key the table gives (a weapon's is the joaat of its
  WEAPONSPEC_ name: `WEAPONSPEC_PISTOL_SERVICE_DEFAULT` is 63701876, "Duke 1922"). An `item`'s id is its table
  (`vehicle`, `shop_menu`, `vehiclemod` ...).
- `label`: every text of those tables (323,915), keyed by its label's joaat and identified by its table. A text
  that differs is a change.
- `native`: each native handler of the executable (6,829 in 1.0.2.1), keyed by its id. Handlers are found by their
  shape, as ViceHook binds them: `cmp dword [rcx+10h], 0` (`[rdi+10h]` where the first argument is passed in rdi),
  then a `js` to a block that writes the id with `mov r64, imm64`; an id found at two places is left out. When one
  side's executable gives none, a warning says so and natives are not compared. In 1.0.2.1, 6,826 are at the address ViceHook's table
  gives (the other 3 are unnamed). VICERPF_NATIVES (ViceHook's `data/natives-<build>.json`) names them. A handler's
  address changes with every build, so only added and removed natives count.

Each side reads its own executable and file extensions, and the PS5 build's `packs_concat.rpf` and `data_concat.rpf`
stand for packs.rpf and data.rpf, so the Xbox build against the PS5 one works. Vehicles and the item tables are found
by their names' hashes where vicerpf knows them (the 22 idb tables and the 327 vehicles of 1.0.2.1), so it needs no
name list for them; a table it does not know and the list does not name is compared by its hash as labels only. The Xbox build against itself gives no change in 3 s.
The Xbox build (1.0.2.1) against the PS5 one, in 7 s: the same 342 vehicles, 362 weapons, 3,207 clothing items and
9,628 other items; 47 labels added (the PS5's own: the PS Store, the DualSense's adaptive triggers, the voice
languages), 1 removed and 37 changed; and 6,829 natives against 6,828, the one the PS5 lacks unnamed
(e977b07be268d581). The PS5's handlers take their first argument in rdi.

`refs-native <game> <native>` lists every call of a native in the game's script programs, a line a call: the
program, the code offset and the arguments in order (JSON with `--json`, then the count). The native is named as
VICERPF_NATIVES names it (NAME or NAMESPACE::NAME) or given by its id (`0x` and 16 hex digits, with no table). Its
handler is found in the executable as `diff --things` finds them, and a call is a `native` instruction with that
handler. Each argument is the instruction that pushed it as the listing writes it (a constant, a local or an
argument, a static, a string), a nested native call as `NAME(its arguments)`, or `?` (with its cells when more than
one) for a value the program computed some other way, after which nothing earlier is taken. In 1.0.2.1
`SET_PED_CONFIG_FLAG` has 22,829 calls in 594 programs, in 4.6 s; each is at a `native PED::SET_PED_CONFIG_FLAG 4 0`
line of the listing `convert` writes, every last argument that is one instruction is the line before the call, and
18,308 calls have all their arguments. The PS5 build's scripts are not tried.

## Scripting and AI agents

`--json` works with every command: lists come one JSON object per line (`ls`, `find`, `grep`,
`search`, `refs`, `verify` problems, `names stats`), summaries as one object (`info`, `verify`, `diff`, writes).

```
vicerpf --json ls common.rpf | jq -r 'select(.size > 100000) | .path'
```

`vicerpf mcp <game folder>` is a Model Context Protocol server on stdio, with `list`, `info`, `read`,
`find`, `convert` (PSIN and PSO resources as XML and text tables as JSON returned), `refs` and `hash`
tools, so an AI agent can browse the package; the paths it gives stay below the game folder. It writes
nothing unless started with `--out <folder>`: then `extract` is offered and `convert` takes an `out`
(textures and sounds written), both only below that folder, and the tools that write are marked
destructive. With `--out` it also offers `check` (a mod folder or zip below it, checked as `mod check` does, its
errors and warnings returned), `pack` (a mod folder packed as `mod pack` does, into `dest`) and `patch` (a copy of
`archive` with `entry` replaced by `file`, or added with `add`, written to `dest`). Their `mod`, `file` and `dest` are
paths below `--out`. Nothing is written in the game folder: `--out` may not be in it, and when `--out` is a folder above
it, a path that leads into the game folder is refused. The same goes for any folder with a game's executable and
common.rpf in it, and for a file that is there and has the name of a game's executable. For Claude Code:

```
claude mcp add vicerpf -- vicerpf mcp H:\GTA6\GTA6.Xbox.v1.0.2.1
```

## Writing

```
vicerpf replace common.rpf/data/version.txt version.txt -o mods/common.rpf
vicerpf add     common.rpf data/hello.txt hello.txt -o mods/common.rpf
vicerpf repack  common.rpf out/common.rpf -o mods/common.rpf      # every file under the folder
vicerpf replace data.rpf/data/credits/credits.rpf/scroll_final/writing.zmt writing.zmt -o mods/data.rpf
vicerpf delete  textures.rpf/textures/ui/ui_pausemenu.rpf/pausemenu_map.ztd -o mods/textures.rpf
vicerpf rename  common.rpf/data/hello.txt hi.txt -o mods/common.rpf
```

`delete` takes an entry out. `rename` gives one another name: it keeps its contents, its type and its other
columns. In a mod, a file named `<entry>.delete` (empty) takes the entry out, and `<entry>.rename`, holding the
new name, renames it (`textures.rpf/textures/ui/ui_pausemenu.rpf/pausemenu_map.ztd.delete`). An entry the game
doesn't have is refused.

A new name without a folder keeps the entry's folder: `data/hello.txt` renamed to `hi.txt` is `data/hi.txt`.
With a folder it is the entry's whole path in its archive (`other/hi.txt`), and `/hi.txt` puts it in no folder.
When the entry is named by its hash and vicerpf doesn't know its name, it doesn't know its folder either, so
give the whole path. Two entries of one type cannot take the same name.

An entry the archive doesn't have is added. A resource can be added from a plain file only where its type has no
physical block, as text tables don't: a new `.zldbmt` in a language archive takes the location of one of its tables, with its own
sizes. The game loads a table its language's `textdatabases.zmt` names, so add its name there too (an `<Item>` in
the list, `n` raised). A resource with a physical block (a model, a texture dictionary) is added from a loose resource
file, as `cat --loose` writes it, or a sized one (`VRES`), since those say where its virtual block ends.
A new resource is checked as a replacement is: `mod check` and `mod pack` (with `--loose` too) refuse one that doesn't
read as what its name says, that holds no model, texture or vertex buffer, or that is of another kind than the archive's
own ones of its type. An empty texture dictionary with a good header passes, since the game has some. A damaged file is
an error that names the file, or its entry's hash. Two things are not checked: a new clip (`.zcd`) is not read through, since vicerpf does
not decode every clip of the game yet, and a file under `stream/` has no archive to compare its kind with. A resource of
a type vicerpf does not read goes in unread.

`add`, `replace`, `repack` and MCP `patch` refuse a resource that does not read too, but not a model file in which they
find no model. They and mods also refuse a resource with a part across two of the game's memory blocks, since the game
crashes on it: a region of PSO data, a sequence of a clip, a texture of a dictionary, or the vertices or meshlets of a
model, at every level of detail. Skeletons, collision data and other parts of a model are not checked.

A model's archive also lists its textures (column 0x97C27D974803FFEC). The game makes the listed ones ready for the far
levels, and a model without the list draws blank from about 10 m. Thanks to GTSuya-Studio for finding that (#18, #19).
vicerpf writes the list for you, from the textures the model names, when you add a model or replace one with a model
that names other textures. `add --textures a,b` gives a list by hand. An added model from a pack of your own
draws in the game (below). One added to an archive of the game has not been seen to draw yet.

Collision (`.zbn`) can be added too. It is stored as a resource, also in an archive whose
`.zbn` files were all taken out. The game loads it by a box in the archive's own table, which vicerpf writes from the
file's outer shape, for an added file and for a replaced one. An archive whose table has no such box takes no `.zbn`:
use one that has some. When the box of a replaced file changes, `mod pack` rebuilds the archive instead of writing
it in place, and `mod live` asks you to restart the game. It goes in with or without its `RSC8` header. An
interior also has a `.zmt` of the same name, and the game finds the interior's collision by a list on that entry. When you add
the two, or replace one, vicerpf writes that list if the entry has none, and rebuilds the archive for it.
It holds the one name: a second, finer `.zbn`
(`hi@` and the name) is not put on it. An archive whose table has no place for the list takes no such pair: use one that
has interiors. Renaming the two leaves the list as it is, with the old name. Added collision has not been tried in the
game yet.

`repack` takes a file named by its hash (`0123456789abcdef.zmap`, as `extract` names an entry without a known
name) for the entry with that hash and that extension. Two entries may share a hash and differ in extension only.
A file with no extension is for the only entry of its hash, or for the one whose type has no extension when others
share the hash. When more than one entry fits, or two files are for
one entry, `repack` stops, names them and writes nothing. A hash with an extension the archive has no entry of is
a new entry.

`repack --only` makes a new archive: the folder's files are its only entries, laid out as the archive you
give is (its columns and storage). Give a standalone archive, such as one `extract` wrote, or the whole chain
is written:

```
vicerpf extract data.rpf -p data/lang/american_final.rpf -o x
vicerpf repack x/data.rpf/data/lang/american_final.rpf extra/ --only -o vicerpf_extra.rpf
```

When the archive you give is a standalone one, the new archive gets an id of its own (header +0x10), made from its file
name. Two archives the game mounts with one id may clash, so give each a different name. An archive inside another
keeps the id it had.

A new map (`.zmap`) gets its row in the archive's table from the file itself: its boxes, the interior it places, the map it
belongs to, and the type files (`.ztyp`) that describe what is in it. The game reads those before it opens the file. vicerpf
finds a type file by what the map uses, first among the files you add with it, then in the same archive. For one it can't find
there you get a warning and the row goes without it, so put yours in the same archive as the map. A map can place one interior, and it needs an archive whose
table has a place for interiors: use one that has some. A new map that names other maps (field 0x75D16ADF) is refused
there when vicerpf doesn't know the full name of one: add that map too, under its name. With `--like` these three things
(columns 0x5A9C2ED48D5E0959, 0xEA2E64902A50E4B8 and 0xEACDFB5A68C99445) still come from your file, and every other column comes from the entry you name.
The type files of that entry are added after yours, up to the 31 the game reads. A map you replace keeps the row it had, so
its boxes stay as they were.

The type file of a map must not have the tag `DLC_ITYP_REQUEST` (column 0x90456C0FBC4D5746). The game doesn't load a map
that names one with it, and vicerpf warns about that. A new `.ztyp` has no tag, unless you make it with `--like` from an
entry that has one. None of the game's own maps uses a type file with the tag. A house and a bridge added with these rows
were drawn in the game (LARP), and the player stood on them. With the tag on the type file the same map did not load.

`--like <entry>` is for new models: they take the other columns of that entry of the archive, such as a stock prop's.
The list of an interior's collision is not taken along, as it names the other interior's file.
`repack --like` stops when no added file is of that entry's type. `add` has it too, and in a mod folder a text file
`<new entry>.like` holding the stock entry's name does the same. It needs the new entry's own file beside it.

Each writes a new copy of the archive on disk (never the original; the folder of `-o` is made when it
does not exist), rebuilding nested archives on the way out, then reads the changed entries back to check them. The copy is written under a temporary name beside `-o` and
takes its name only when that check passed, so a command that stops leaves the file that was there as it was.
If another program holds the `-o` file open, the command can fail and the old file stays. A command that is killed can leave
the `<name>.<number>.partial` file, which is safe to delete.
Entries left alone keep their bytes as
stored, encryption included. New contents are stored unencrypted, in the storage form of the entry they
replace (docs/FORMAT.md, "Storage forms"): a resource as 16 zero bytes and chunks cut at its memory
blocks, an ordinary file as 64 KiB chunks, a sound or nested archive as it is. A replaced entry keeps
every column it had except the cipher, the chunk table and the trailer digest. The table of
contents is written in the clear: the executable carries only the decrypting half of its keys. The
archive's signature is kept but no longer matches its contents, so the game loads such an archive only
with its signature check off, which the mod loader does (below). A resource without a physical block may
change size; one with a physical block (pixels, vertices) keeps its length, because the whole file doesn't say
where its virtual block ends. A sized resource file says it, so both blocks may change length (a model written
anew): `VRES`, u32 1, u32 virtual block bytes, u32 physical block bytes, then the two blocks, each a multiple of 16
bytes. `mod pack`, `mod install` and `--loose` take one in place of the whole entry and write both sizes into the
resource's location. `mod pack` and `mod install` also take an `RSC8` file, as `cat --loose` writes it. The `VRES` format is VicePeds' (its importer writes it); thanks to VicePeds for it. Without it, a longer
whole file of a resource with a physical block works only with an edit (`.zmt.xml` and so on) on top of it. Alone it is
refused, and so is one shorter than the physical block.

`vicerpf texture encode --header grc.bin --stored old.bin image.png -o new.bin` makes the stored bytes of one Xbox
texture from a PNG, with no game folder and no archive, for a tool that writes a texture into the running game
(ViceHook's W27). `--header` is the texture object's bytes as they are in memory, at least 0x48 of them. It's read as a
dictionary's texture is: width at +0x38, height at +0x3A, format code at +0x3F, tile mode at +0x40, levels at +0x42,
and the stored size is the u32 at +0x08 times the u16 at +0x0C masked to 0xFFF. `--stored` is the texture's current
stored bytes, exactly that size. The image must be the texture's size, and every level is made from it, block
compression and tiling included, as `replace` writes them into an archive. What the image doesn't change keeps its
bytes, so an unchanged PNG gives back the stored bytes. Without `--stored` the texture starts from zeros. `-o -` writes
the bytes alone to standard output. A failure exits non-zero with one line on standard error. Only a single 2D
texture is written (kind 1, depth 1), and only the Xbox build. Checked on pausemenu_textures.ztd's index_brief
(64x64, format 77, tile mode 5): the unchanged PNG gave the stored 4,096 bytes back.

A texture of a store (`.ttpf`) is read by the game in chunks, each one DirectStorage request: the file offset, the
compressed size, zlib or BCPack, and the size it inflates to. `vicerpf texture chunks <store.ttpf> <key>` lists a
texture's chunks that way, with the levels each holds (`--json` for a tool), and `--offset N` instead of a key names
the texture and chunk a request at that file offset reads. `vicerpf texture encode --store <store.ttpf> --key <key>
image.png -o <folder>` writes each chunk's new bytes as they inflate, `<file offset>.bin`, and `chunks.json` with
the same fields, so a tool can answer the game's read of a chunk from memory. BCPack chunks are decoded on the way
(vicerpf writes stores as zlib, never BCPack, but these bytes are already inflated). Checked against six reads
ViceHook logged of `ttdb_vehicles_loose_1_1.ttpf` under larp: each offset found, with the same compressed and inflated
sizes, and with the texture's own image every chunk equal to the game's chunk inflated
(`ttpf::tests::a_stores_chunks_are_the_reads_the_game_makes`, VICERPF_GAME_DIR).

### A pack of your own

New props can go in a pack of your own, so no big archive of the game has to be built again. Two such packs drew their
prop in the game (LARP, with a test build of the mod loader). It needs mod loader v0.2.6 or newer. Older ones can't add an archive, so the pack isn't
mounted: the last row of the table says what happens then. The two ways below differ in when the pack is mounted and
in how the game is told to load the `.ztyp`.

1. Make the two inner archives with `repack --only --like`: one from a stock archive of props with your `.zdr`, one from
   a stock `_metadata.rpf` with your `.ztyp`. `--only` leaves the stock entries out. Give each file its real name.
2. Write `setup2.xml`, `content.xml` and `changesets/<name>.meta` after those of a stock pack. The change set names the
   two archives as `$(target)/data/<file>.rpf`, type `RPF_FILE`, and `setup2.xml` puts it in `GROUP_DEFAULT`.
3. Build the pack from a folder with those files in it: `repack <stock pack .rpf> <folder> --only -o <name>.rpf`.
4. Copy it to `rpf/pack/<name>/<name>.rpf` in the mods folder. `mod install` can't carry a whole new pack yet.
5. Add three pairs to the mount table (`appdata0.rpf/install.dat`): copy the three of a stock pack, give each a key of
   its own and change the fields FORMAT.md names under "Which archives the game mounts". Then add the keys to one
   install set.

Ship step 5 as a patch, `appdata0.rpf/install.dat.patch.json`, and not as a whole `install.dat.xml`. Two mods that each
give the whole file can't both win, but two patches can each add a pack:

```json
{
  "patches": [
    { "xpath": "/_0xD457AB07/_0xB0A4DA95", "add": "<Item new=\"1\" key=\"0x11111111\"><value type=\"_0x6D94E06E\">...</value></Item>" },
    { "xpath": "/_0xD457AB07/_0xB0A4DA95", "add": "<Item new=\"1\" key=\"0x22222222\"><value type=\"_0x80AA47E6\">...</value></Item>" },
    { "xpath": "/_0xD457AB07/_0xB0A4DA95", "add": "<Item new=\"1\" key=\"0x33333333\"><value type=\"_0x82E51B81\">...</value></Item>" },
    { "xpath": "/_0xD457AB07/_0xC897AF02/Item[@key='0xAEE74B7D']/value/_0xB0A4DA95/Item[text()='0x235F5E24']",
      "replace": "<Item>0x235F5E24</Item><Item>0x11111111</Item><Item>0x22222222</Item><Item>0x33333333</Item>" }
  ]
}
```

- Copy the three `<value>` parts from a stock pack in the XML `convert` writes for `install.dat`, then change the folder,
  the archive and the names.
- The last patch puts your keys right after `0x235F5E24`, a stock pack in the session start set.
- Pick three keys no other pack has, such as the joaat of `<your name>_folder`, `_archive` and `_pack`.
- Leave out `sha256`. With it, the second mod is refused, because the first one already changed the entry.

One pack added this way was in the game (LARP). Three such mods together were only installed and checked, not run.

| | At session start | At game start |
|---|---|---|
| Install set | `0xAEE74B7D`, where `core_restofworld` is | `0xC1FA30C2` |
| Group in the pack's pair | 0 | `GROUP_DEFAULT` |
| The `.ztyp` | made with `--like` from an entry that has the `DLC_ITYP_REQUEST` tag, such as `am_cvar.ztyp` in `am_cvar_metadata.rpf`. No line for it in a change set | a second change set in the group `INIT_LEVEL_WITH_MAP_UNLOADED_PRE`, with one line for the file: `$(target)/data/<name>.ityp`, type `DLC_ITYP_REQUEST` |
| A pack that can't be mounted | nothing happens, and the prop is missing | the game stops |

Start with the first one, it's how the game's own prop packs do it. A `.ztyp` with neither the tag nor the line doesn't
work for a prop that no map places: the game loads it and lets it go again before you can see the prop. A type file that a
map of yours uses is the other way round. It must not have the tag, and the map loads it. A `PERMANENT_ITYP_FILE` line in a pack of
your own does nothing. Both packs were in the game at the same time, so neither has been tried alone.

### A new ped

`vicerpf ped copy "C:\Games\GTA6" cs_ricardo_diaz my_ped -o my_peds` copies a ped of the game under a name of its own.
The game then has one more ped, `my_ped`, and no ped of its own changes. The new one has the donor's skeleton, so it
moves with the same animations, and the donor's outfits.

1. Pick a donor: a ped of the game with the right build and voice. One without outfits or kits of its own is refused.
2. Run the command. To add a second ped, run it again with the same `-o`. All the peds go in one pack, because the game
   keeps only the last table of outfits it reads.
3. Close the game and run `vicerpf ped install "C:\Games\GTA6" my_peds`. It puts the pack and the pictures in your mods
   folder. `--mods <folder>` names another one.
4. Spawn the ped by its name, with a trainer or a script.

`--install` on `ped copy` does steps 2 and 3 in one go. The install stops, and changes nothing, when the mods folder has
peds that the new folder lacks: the new pack would take their place. Make all your peds in one folder. It also stops when
`pack\q\q.rpf` in the mods folder is not the pack that came with the installed mod. Move that file away if you don't need
its peds. By hand it's two steps: copy the folder `my_peds\own\rpf` into your mods folder, then run
`vicerpf mod install "C:\Games\GTA6" my_peds\package`.

Without more options the ped looks like its donor. `--picture my_ped.png` gives it a picture of its own on the donor's
body: a PNG of 1024x1024, opaque. `--body DIR` with `--picture` gives it a body of its own too. DIR has the donor's
piece at its three levels of detail under the donor's file names, for cs_ricardo_diaz:
`cs_ricky_diaz_legacypedcs_mr1_000_fullbody_ws00_full.zdd`, `...+hi.zdd` and `...+lo.zdd`. For both options the donor
has to wear one piece for its whole body, or the command says so and writes nothing.

| In the folder | What it is |
|---|---|
| `own/rpf/pack/q/q.rpf` | the pack: a ped list, the game's table of outfits with yours added, the kits, and the pieces with their lists of assets |
| `package/` | a mod for `mod install`: the pictures, and a patch of `appdata0.rpf/install.dat` that mounts the pack |

- The mod gets the name of the `-o` folder: letters, digits, `-`, `_`, `.` and spaces.
- The names are 1 to 24 of `a` to `z`, `0` to `9` and `_`, and can't be those of a ped the game has.
- It needs mod loader v0.2.6 or newer. With an older one the game stops at start.
- The table of outfits is the whole one of your game's build. After a game update, make the peds again
  in a new folder: the command refuses a folder made from another build. Give the new folder the same name in another
  place, make all the peds in it without `--install`, then run `vicerpf ped install` once. It takes the place of the old one.
- Two mods that each bring a table of outfits don't add up: the game uses one of them. Put the peds in one folder.
- With `--body` the donor's bump and mask pictures make way for flat ones of the game, they are painted for its own body.
- All your peds are one pack. Mods with other packs fit next to it.
- To take the peds out, run `vicerpf mod uninstall` first, then delete `pack\q` from the mods folder.

## GTA V mods

`vicerpf gta5 ls <mod>` lists what is in a GTA V mod, with no game folder. It takes an `.oiv` package, a `.zip`,
an `.rpf` archive, a folder or a single file, and reads the archives and packages inside them too
(up to 16 archives and 4 packages in one another).
Each line has the file's path and its
kind. A resource (`.ydr`, `.yft`, `.ytd`, `.ybn`, `.ytyp`) shows its version and its virtual and physical bytes once
inflated. An `.oiv` file also shows where its `assembly.xml` puts it. Edits the package makes to the game's own XML or
text files are not listed. `--json` prints one object a line.

It doesn't read encrypted archives: those stop with an error. Take the files out with the tool you use for GTA V mods,
and give the folder they are in.

`vicerpf gta5 handling handling.meta --game <game folder> -o <mod folder>` converts every car of a GTA V handling.meta
that GTA VI has too. With `--to banshee` in place of `--game` it puts one car's handling on the GTA VI car you name.
Both write a patch of `data.rpf/data/vehiclehandling.zmt` into the mod folder.

Seen in game under larp (2026-12-22), on the banshee: the game has the file's top speed, mass, brake force, traction
bias, low-speed traction loss, steering lock and handbrake force. Seven values it doesn't change were read too, and
they stayed stock: speed cap, turn cap, upshift, gears, first gear, grip and wheel mass. The inertia, drive bias,
brake bias and three suspension values are converted too, but were not read back in the game. The banshee is the only
car that was looked at in the game. A whole file, and a guess, were only checked in the packed file.

```
vicerpf gta5 handling handling.meta --game <game folder> -o mymod
vicerpf mod check <game folder> mymod
vicerpf mod pack <game folder> mymod -o <mods>\loose\mymod --loose
```

A whole file, with `--game`:

- A car goes on the GTA VI car with the same name, in any case: `ADDER -> adder, 13 fields`.
- A car with no such match can go on one with a name that is alike: GTA VI's begins with the whole GTA V name of 7
  letters or more (`BUCCANEE -> buccaneer`), or only the number at the end differs (`COMET -> comet7`). The list calls it
  a guess. Only one GTA VI car may fit, counting the ones that are taken, and the masses must be within a factor of 2.
- GTA VI's file has its names as hashes. vicerpf knows the names of 1.0.2.1's vehicles, so you need no name list. A car
  it has no name for can't be a guess, but a same name still finds it, and `--pair` takes a hash too.
- If several cars could go on one, the one with no number gets it, else the lowest number.
- `--exact` leaves the guesses out.
- `--pair dominator2=dominator7` puts a GTA V car on the GTA VI car you name. Give it once for each pair. It goes before a
  same name and before a guess.
- Both cars have to be the same kind. A bike's values never go on a car, even with `--pair`. The kind comes from the
  file's sub-handling data, or from GTA VI's car of the same name if the file has no mark. If neither knows it, only
  `--pair` can put it on something other than a car, and the line says the file doesn't mark what it is.
- A GTA VI car can lack one of the records that hold the values. The list says which fields it goes without. If it has
  none of them, it takes its values from another car and is left out: police uses stanierg2's.
- A car that takes its values from one you change is changed too, so its name is in that line: `COMET -> stanierg2, 13
  fields, also changes police and 0x5B5B87E2, which use its values`. A car with its own values is not changed.
- The list ends with the cars that were left out and why. A bad number leaves out its own car only. So does a mass that
  is not above 0.
- An item with no name, or one that isn't a `CHandlingData`, is in that list too, so the counts add up to the file's items.
- If a name is in the handling.meta twice, the last one counts and the others are left out. With `--to` it is the first
  one.
- If no car can be converted, you get the list, then an error, and nothing is written.
- `--json` has `matched` (`from`, `to`, `guess`, `kind_unknown`, `also_changes`, `fields`, `left_out_records`) and
  `skipped` (`from`, `why`, `reason`, `candidates`). `why` is one of `no_match`, `several`, `taken`, `kind`, `mass`,
  `no_records`, `no_fields`, `bad_number`, `not_handling`, `no_name` and `twice`. `file` is `null` if nothing was written.
- The game folder is only read. The patch is tried on the game's file in memory before it is written.

One car, with `--to`:

- `--car NAME` picks the car when the file has more than one. Without it the command stops and lists the cars.
- GTA VI cars that take their values from the car you name change too. This way reads no game file, so it can't say which
  ones. `--game` names them.
- The GTA VI car needs its own handling records. If it takes one from another car, `mod pack` says the path finds
  nothing.

Both:

- `--loose` writes one file, `platform/data/vehiclehandling.zmt`. It rebuilds `data.rpf` in a work folder first and
  deletes it after, so keep about 500 MB free.
- The mod loader picks up loose files when the game starts, so restart the game after a change.
- The command stops if the mod folder already has that patch. Use a new folder.
- These fields carry over: `fMass`, `vecInertiaMultiplier`, `fDriveBiasFront`, `fBrakeForce`, `fBrakeBiasFront`,
  `fHandBrakeForce`, `fTractionBiasFront`, `fLowSpeedTractionLossMult`, `fSuspensionUpperLimit`,
  `fSuspensionLowerLimit` and `fSuspensionRaise`.
- `fSteeringLock` goes from degrees to radians, and `fInitialDriveMaxFlatVel` to m/s. The game's AI drivers aim for that
  speed. It does not cap the car.
- Every other field is listed with why it was left out, except `SubHandlingData`, which is skipped. The grip curve is one of them: GTA VI keeps it by tyre.

`vicerpf gta5 model bridge.ydr -o bridge.glb` turns a GTA V model into a `.glb`, with no game folder. The diffuse
textures and normal maps that are inside the `.ydr` come with it as PNGs. `--collision bridge-collision.glb` also writes
the collision that is inside it. It does not write over a file. Only tested offline.

- Static models only: a prop or a piece of a building. One that moves with bones stops with an error.
- Only the most detailed level is read. Each geometry keeps its shader's diffuse texture and normal map, the first set of
  texture coordinates and its normals. Vertex colours, tangents, the other sets and lights are left out, and listed when
  the model has them.
- Every other texture inside is listed with why it was left out: a specular map, one in a format that isn't converted, or
  one of more pixels than 8192 x 8192. `vicerpf gta5 textures` takes the same `.ydr` and converts the specular maps too.
- A diffuse texture or normal map that is not in the `.ydr` is listed by name. A `.ytd` of the mod or of GTA V has it.
- It counts the geometries whose shader names no diffuse texture. They have no picture in the `.glb`.
- The collision's triangles are split by material, and the command lists how many each material number of GTA V has.
  Boxes, spheres, capsules and cylinders are counted, not converted. `vicerpf gta5 collision` (below) converts them all.
- It reads the `.ydr` of GTA V Legacy (resource version 165). One from GTA V Enhanced stops with an error.

`vicerpf gta5 car car.yft -o car.glb` turns a GTA V car into a `.glb`, with no game folder: the body on its bones, each
wheel at its place, and every level of detail. `--hi car_hi.yft` adds the car's more detailed model as one more level.
It does not write over a file. Only tested offline.

- Each level is a mesh of its own: `body_high_skinned`, `body_med_skinned`, `body_low_skinned`, `body_vlow_skinned` and
  `body_hi_skinned`, and `wheel_lf_high_skinned` and so on for the wheels. A part with no bones has no `_skinned` at the
  end. They all sit on top of each other, so hide the ones you don't need.
- Only the high level of the `_hi.yft` is taken, and its other levels are listed. If it has no high level, nothing of it is
  taken, and a line says so. A wheel or bone of it that the car doesn't have is listed too.
- The bones keep their names, parents and places. Each vertex follows the bones it follows in the `.yft`.
- Most cars only have the left front wheel's model. A right wheel with no model gets a copy of the left one on its own
  axle, turned half around. If that one has no model either, it gets the left rear one, then the left front one. The left
  wheels get those two in the same order.
- It lists the doors in the order of their GTA V numbers, and the extras. What a `.glb` has no place for is in its
  `extras`, under `vicerpf`: a bone's tag, a mesh's level, and a material's shader and all of its texture names.
- Diffuse textures and normal maps inside the `.yft` come with it as PNGs. Every other texture inside is listed with why it
  was left out, up to 1000 of them. If a wheel has another picture with the same name as one of the body's, both are kept.
- Most cars have their textures in a `.ytd`, so those are listed by name.
- The PNGs take up to 1 GB. The textures after that are listed.
- `vicerpf gta5 textures` takes the `.yft` too, and converts the textures of the body and the wheels. A `.ztd` has one
  texture of each name, so a second one with other pixels is listed and left out. If the textures of a wheel are damaged,
  they are listed and left out, and the others are written. The same goes for a wheel's textures over the limits below.
  For the body both stop it with an error.
- Vertex colours, the other sets of texture coordinates, tangents, damaged parts, collision, lights and how the windows
  break are left out, and listed when the car has them. If the file has data in a place that is empty in every car we
  looked at, one line says that it isn't read.
- A car of more than 3,145,728 vertices or 3,495,253 triangles, with all its levels and wheels, stops with an error.
- It reads the `.yft` of GTA V Legacy (resource version 162). One from GTA V Enhanced stops with an error.

`vicerpf gta5 body car.yft --game <game folder> --donor banshee -o <mod folder>/<archive folder>` puts a GTA V car's body
on a stock GTA VI car, the donor. It writes the donor's three files, `_hi`, `_mid` and the far one, and does not write over
a file. `--hi car_hi.yft` adds the car's more detailed model.

- `<archive folder>` is the donor's own archive in `levels.rpf/levels/americas/vehicles`, so that `mod check` and `mod
  pack` find the files. For the banshee it is `levels.rpf/levels/americas/vehicles/vehicles_cars_sport.rpf`. The zion2's is
  `vehicles_cars_convertible.rpf`, the boxville's `vehicles_vans.rpf` and the double's `vehicles_motorbikes.rpf`. In another
  folder, like `stream`, `mod check` gives errors.
- A body in place of the stock car has not been tried in the game yet. The bodies driven there were on new cars, next
  to the stock ones.
- `mod pack` writes the whole 76 GB `levels.rpf` again for it. With `--loose` it writes only the three files, but the car
  may be black that way. A converted prop was.
- The donor is `banshee`, `zion2` or `boxville`. Without `--donor` a car goes on the banshee or the zion2, whichever has
  the closer wheelbase. Neither has rear doors, so the rear doors of a four-door car stay shut. The command names the
  doors that stay shut, on any donor. The three cars tried in the game were on the banshee. None on the zion2 has been
  tried yet.
- The boxville is for vans, and you have to ask for it with `--donor boxville`. One van made this way has been driven in
  the game with a test loader. When a car's wheelbase is closer to the boxville's, the command says so.
- `--donor stanier` still works, but it isn't right yet. On a test car in the game the windows couldn't be
  seen. The wheels move more in a crash than the stock car's. How its trim and rims look has not been checked yet.
- The lights of a converted car haven't been tested.
- A motorbike goes on the `double`. It has to have two wheels, on the bones `wheel_lf` and `wheel_lr`. The handlebars and
  fork follow the donor's steering, and the swingarm follows the donor's. The parts the shop sells for the double are in
  other files, and this command does not change them. The collision and the rider's place stay the double's too, and the
  handlebars and swingarm can sit a few cm off. All of the bike's extras show at once, and its badges and decals are
  missing. One bike made this way has been driven in the game. It stood on its nose the first time it was spawned, and
  that is not fixed yet.
- `--name` gives the files a new name, for a car added next to the donor. That car needs metadata of its own, and this
  command does not write it.
- The car is sized by its wheelbase. The donor's wheels then go where the car has its own, with the radius and width of the
  car's own. The size comes from the wheels' collision in the `.yft`. A wheel without one gets the size of the other wheel
  on its axle, or keeps the donor's. This is the size of the tyre. The size of the rim comes from the donor's metadata
  and wheel parts, and a wheel part can set the tyre's size too.
- The wheels move in the donor's crash cage too. Without that they jump to the donor's places at the first hit. When the
  cage ends before a wheel's new place, it says how far the wheel can jump at most.
- This works on all four car donors. The bones of the suspension that belongs to one wheel move with it, and so
  does their collision. The donor's visible suspension is folded away with its body. An axle that two wheels share, like both
  of the boxville's and the stanier's at the back, stays where the donor has it. The banshee's and the stanier's moved
  wheels have been driven in the game. The zion2's and the boxville's have not been tried yet.
- A bike's wheels are not moved. When a car's can't be moved they stay where the donor has them too. It says why, and
  how far off each one is. It always says how far off each hinge is.
- The paint, trim, glass and lamps go into geometries of the donor that have the same job. The donor's other geometries
  are folded away. Its materials and the look of its wheels stay. So do its bones and collision, except those that move
  with the wheels and the number plates.
- The number plates are the game's own. The game hangs them on two of the donor's bones, `plate_r` and `plate_f`, so these
  go where the car has its own plates. The small box each plate has in the collision goes with it, and so do the lamps of
  the rear one. At an end where the car has no plate, it goes straight in or out until it is on the body. A plate keeps
  the size and the lean it has on the donor. It hangs on the same part as on the donor, so a rear plate on a car's boot
  stays behind when the boot opens. A bike has a rear one only. When the plates can't be moved, it says why. This has not
  been tried in the game yet.
- All paint counts as one plain panel, so the car has one colour. It was even on the three cars driven in the game. The
  donor's zones for stripes and other markings don't fit another body. A second colour the car had in GTA V is lost.
- The trim, the glass and the lamps each take one spot of the donor's textures, so they have no pictures of their own.
  For glass and lamps it is the spot that covers the most of the donor's. Badges, decals and dials are left out.
- Some cars draw their windows with a trim material in the lower levels. Those panes go to the glass too.
- Parts under a wheel's bone, like a brake caliper, are left out too. It counts them as wheels.
- GTA V picks which extra parts (`extra_1` and so on) a car has. Here all of them are always there, and it names them.
- A level whose paint is missing or can't be written, for example with more than 65,000 triangles or vertices, is left
  out, and the next one is used. It says which.
- A car with only one level uses it in every file where it fits.
- `--json` gives the same: the fit, every geometry written, what is left out and what will look wrong.

`vicerpf gta5 prop bridge.ydr --game <game folder> --into levels.rpf/<path>/<prop>.zdr -o <mod folder>` puts the shape
of a static GTA V model in the place of a GTA VI prop. Every copy of that prop on the map gets the new shape. Tried in
game under larp (2026-12-23) with an earlier build, packed without `--loose`: a footbridge and a garage door were drawn
in the right shape, with the textures of the props they replaced. Some GTA V models have normals that point against
their triangles, and came out black from the front. The command turns such normals. Packed with `--loose` (2026-12-22,
also an earlier build) the shape was right but all black. The likely reason is that the game takes a model's texture
list from its row in the archive, and a loose model has no row.

- The prop keeps its own textures, collision and draw distance. So the new shape shows the prop's texture, and you walk
  into the old shape. Pick a prop of about the same size: its file with the box, the radius and the draw distance stays
  as it is, so a big shape on a small prop can disappear while part of it is still in view. A phone box, for example,
  has a draw distance of 60 m, which is short for a footbridge.
- Pick a prop that stands still. A prop that moves by itself, like a fan, moves the new shape too.
- Where the normals of a part point against its triangles on more than three quarters of its area, it turns the ones that
  do and prints how many.
- The parts of the `.ydr` become one mesh. The prop needs to have one part too: one with more stops with an error. So
  does a prop without a first set of texture coordinates.
- All of the prop's levels get the same full shape.
- The new shape is solid or see-through as the prop's own material is. So a pane of glass needs a glass prop of about its
  size. This command keeps the glass prop's own texture, and on a glass prop it is only tested offline. What we tried in
  game is the material of
  `levels.rpf/levels/americas/props/vfx/vfx_damage_models.rpf/vfx_dm_debris_glass_01.zdr` (broken glass, under 1 m) in
  new props in a pack, with the colour textures of GTA V mods and their alpha. A door's and a window's panes were
  see-through from both sides under larp (2026-12-23), a bit pale.
- The most it takes is 65,536 vertices and 65,535 triangles, within 127 m of the model's origin on each axis.
- The first set of texture coordinates goes into the prop's first set. The other sets and the vertex colours are the
  prop's, from its closest vertex. Where the prop has a tangent stream, its second set gets the coordinates too.
- Triangles without an area are left out. The command lists them, and also the diffuse textures, normal maps, collision,
  lights, vertex colours and other texture coordinates it left out. It does not list other textures (such as specular
  maps), bones or the lower levels of the `.ydr`. Those are left out too.
- Pack it with `vicerpf mod pack <game folder> mymod -o <folder>`. For a prop in `levels.rpf` that writes the whole 76 GB
  archive again. With `--loose` it writes only `stream/<prop>.zdr`, which the mod loader reads, but expect the prop to be
  black that way.

`vicerpf gta5 addon-ped <ped mod> --game <game folder> -o my_peds` turns a GTA V add-on ped into one more ped of
GTA VI. It gets its own name, body and picture, and it walks with the game's own animations. No ped of the game changes.
Seen in game under larp (2026-12-23): two ped mods stood and walked under their own names. After that, 28 peds of one
mod with many peds were spawned by name in one game, and all 28 were drawn whole. Dark clothes had light patches on some,
and some had white patches where a badge or a name tag lies on the clothes. Both were fixed. On the same day 30 peds from
three mods were spawned in one game and drawn whole. The patches were gone on the others, but one dark vest
still has light spots over its front. We don't know why yet.

```
vicerpf gta5 addon-ped "C:\Downloads\my ped.zip" --game "C:\Games\GTA6" -o my_peds
```

1. Run the command on the mod as you downloaded it: a `.zip`, an `.oiv`, a `dlc.rpf`, or a folder with any of them in it.
   It also takes the ped's `.ydd` with the `.ytd` and `.yft` of the same name next to it. Unpack a `.rar` or a `.7z` first.
   The ped keeps its name from the mod, or give another one with `--name`.
2. For a second ped, run it again with the same `-o`. If a mod has more than one ped, the command lists them.
   `--pick <name>` takes one, and `--all` takes every ped of the mod, up to 1,000. The ones it can't make are listed with the reason,
   and the exit code is 1 then. The others are in the folder. A ped that was in the folder before is left as it is.
   To make those again, give a new folder with `-o`.
3. Close the game and run `vicerpf ped install "C:\Games\GTA6" my_peds`, as for `ped copy` above. `--install` on
   `addon-ped` does it in one go.
4. Spawn the ped by its name, with a trainer or a script.

- `--to` names the game's ped it is built on. It gives the skeleton, the walk and the voice, so pick a woman for a woman.
  If you don't say, a ped with a woman's name in the mod (`a_f_`, `g_f_`, `s_f_`, `u_f_` or `mp_f_`) is built on
  `a_f_y_aa_genpop_casual_mixed_mid_00`, and any other on `cs_ricardo_diaz`. The command prints which one. The body itself always goes in the clothes of `cs_ricardo_diaz`, because no
  other ped of the game wears a single piece. Seen in game under larp (2026-12-23) on one
  other ped too, a woman of the game.
- Many peds have a choice of hair and clothes. The ped wears the lowest number of each, or the ones you name:
  `--wear uppr_003_u --wear hair_002_u`. The list of what was left out has the names. Run it again with another
  `--name` for a second look of the same ped.
- The command lists what will look wrong and what it left out. The limits are those of `gta5 ped`, below, and the
  folder it writes and its limits are those of `ped copy`, in "A new ped" above.
- A ped is one `.ydd` with its textures in one `.ytd`, or a folder with a `.ydd` for each piece of clothing and a `.ytd`
  for each texture. The second kind was tested with files made for it, not with a real mod yet.
- The bones come from the ped's `.yft`. Without one the command uses those in the `.ydd`, which can be in another order,
  and says so: the ped can look wrong then. `--yft` names the file.
- Files ending in `_p` have the ped's hats and glasses, which are left out. The command names the ones it finds in
  the mod. A mod with only those changes a ped of GTA V, and there is no body in it to take. A mod with only hair for a
  ped is the same.
- A model can name a texture the mod has under another ending, `hair_diff_000_a_uni` for `hair_diff_000_a_whi`. It takes
  the first one it finds for that piece and number. If a piece of clothing or hair has no texture in the mod, it takes
  the next one of its kind that has one, unless you asked for it with `--wear`.
- It reads the files of GTA V Legacy. If the mod has a version for Enhanced and one for Legacy, it takes the Legacy one.

`vicerpf gta5 addon-map <mod folder> --game <game folder> --name my_place --at x,y,z -o <folder>` turns a GTA V map mod
into one more place in GTA VI. Its models get names of their own, so no model of the game changes. A garage the
command made was tried in the game: the player stood on its floor, and it came and went by distance (2026-12-23). A house
and a bridge made in the same steps by hand did the same.

```
vicerpf gta5 addon-map "C:\Mods\my place" --game "C:\Games\GTA6" --name my_place --at=-2436,-5771,3.2 -o my_place
```

1. Take the mod's `.ymap`, `.ytyp`, `.ydr`, `.ytd` and `.ybn` files out of its `.rpf` into one folder. Folders inside it
   are read too.
2. Pick a spot with room for it, and run the command. `--at` is where it goes, and `--turn` turns it, in degrees. The
   point of the GTA V map that lands there is the middle of the map at its lowest height, or the one you give with
   `--from`.
3. Close the game and copy the folder `my_place\own\rpf` into your mods folder. If that has a `pack\v` from another map,
   stop: the new one would take its place.
4. Run `vicerpf mod install "C:\Games\GTA6" my_place\package`.

- It needs mod loader v0.2.6 or newer. With an older one the game stops at start.
- The command prints the box the map fills in GTA VI, and all that it left out.
- Every part of a model with a picture of its own becomes one prop. Glass, decals, leaves, railings and other parts
  that are see-through or have holes are left out, because a prop's picture is solid. A solid part whose
  picture isn't in the mod is plain grey, and the command names those pictures.
- Models that are GTA V's own are left out. Many maps are built from those, so a mod can lose most of itself. Models in a
  `.ydd` or a `.yft` are not converted yet.
- To have those too, export them from your own GTA V into the mod's folder, with a tool such as OpenIV, and run the
  command again. It lists the ones it misses by the joaat of their names, and `--json` has the whole list. If the maps
  place nothing else, it stops with an error that names them all. CodeWalker shows the names when you open the `.ymap`.
  Take each one's `.ytd` along, because it has the pictures.
- A mod that changes a building of GTA V often has the model but not the map, because GTA V's own map places it. The
  command names the models that no map of the mod places. Export the `.ymap` that has them into the folder as well.
- An interior comes as its models and its collision, not as rooms. It has no lights of its own, so it is dark, also by
  day. `--lamp x,y,z` hangs one of the game's ceiling lamps in it, and you can give it more than once. The point is one of
  GTA VI, at the ceiling, and a lamp lights about 5 m around it. In a game run with such lamps, put in by hand, some rooms
  stayed dark until the player had gone 400 m away and come back.
- Many mods bring changed copies of GTA V's own maps, with the ground of a whole block. Leave those out with
  `--skip <folder or file>`, as in `--skip vanilla`. The command names collision that reaches far past the models.
- A map can have up to 4,096 collision files and 512 MB of collision, with a copy for each place an interior stands. With
  more, the command stops and writes nothing.
- Trees and grass of the game stay where they are, also inside a house. Pick a clear spot.
- One map can be in the game at a time. Lights, doors that open, sounds and water are left out.

`vicerpf gta5 ped ped.ydd --donor part.zdd --skeleton body.zft -o <mod folder>/stream/part.zdd` puts a GTA V ped's body in
a part of a stock GTA VI ped, the donor. It moves the body onto the donor's bones, so it walks with the game's own
animations. Seen in game under larp (2026-12-22): one ped mod in the place of a stock ped that is a single part. It stood
and walked with no stretched limbs.

- Write the donor's part and the skeleton to files with `vicerpf cat --loose` first. A file from `vicerpf extract` doesn't
  say how long its blocks are, so a part from there stops with an error.
- A part has up to three files, `<name>.zdd`, `<name>+hi.zdd` and `<name>+lo.zdd`. Run the command once for each. All
  three get the same mesh.
- `--empty other.zdd` writes another part of the donor with nothing in it, next to `-o` under its own name. Use it for a
  donor that wears more than one part. This is only tested offline.
- The bones come from the `.yft` next to the `.ydd`, or the one given with `--yft`. They are matched by name. A `.ydd`
  with bones of its own only uses those when there is no `.yft`. It says how many of them were used and how tall the ped is.
- It takes the lowest number of each part, for example `uppr_000_u`, and lists the others as left out. A part of one or
  two triangles is a placeholder in GTA V, for a ped that wears nothing there, so all of that kind is left out.
- The body gets one picture, because the donor's part has one. It lists the textures the body needs, and says so when
  there is more than one, because the others will look wrong without `--picture`.
- `--picture face.png` puts up to 16 of the ped's textures next to each other in one PNG of 1024 x 1024, and moves the
  body onto it. Put the PNG in your mod in the place of the donor's colour picture. The textures come from the `.ytd` of
  the same name next to the `.ydd`, or the one given with `--ytd`. Seen in game under larp (2026-12-23) on two peds.
- A texture that isn't in the `.ytd` or can't be read is grey in the picture, and the command says which. Textures
  inside the `.ydd` aren't read. The picture is solid. A badge or a tattoo that lies on the rest (`ped_decal`) gets the
  colour of the clothes or skin under it where it is see-through, one colour for each picture. Other see-through places,
  for example the ends of hair, come out in the colour their texture has there.
- Run it with the same `--picture` choice for all three files of a part, each with a PNG of its own name. The three PNGs
  are the same, so you need one of them.
- The donor's pictures for bumps and shine stay, so folds and shine are the donor's and not the mod's.
- Seen in game and not fixed yet: hair is solid, so a fringe can cover the eyes. The logo on a cap can have a black or
  white panel around it, or not show. A shirt can poke through the jacket over it. The hands can have another skin colour
  than the head. With `addon-ped`, `--wear` picks other hair or clothes.
- Cloth, props, expressions and the ped's own voice and behaviour are left out.
- A body of more than 65,535 triangles or 2,047 meshlets stops with an error.
- It reads the files of GTA V Legacy: a `.ydd` of resource version 165 and a `.yft` of 162.
- It does not write over a file. `--json` gives the same as the text.

`vicerpf gta5 collision garage.ybn -o <name>.zbn` turns GTA V collision into a GTA VI collision file, with no game
folder. It also takes a `.ydr` with collision inside. The file it writes is a sized resource file (above). It does not
write over a file. Seen in game under larp (2026-12-22): the player stood in a house and on a footbridge with collision
from a `.ybn`. The other ways in are only tested offline.

- Triangles, boxes, spheres, capsules, cylinders and discs carry over in place, with each part's own position and
  rotation. A disc becomes a flat cylinder.
- The rooms of an interior carry over.
- Each GTA V material number gets the GTA VI material we picked for it, and the command lists them. A number it doesn't
  know gets `DEFAULT` and is marked.
- What a part is (ground, stairs, a river) goes by its GTA V flags, and what it meets goes by what it is. Flags with no
  match are listed with what was written. So is a part that meets something else than its kind does in GTA V. One that
  meets everything is not listed.
- A GTA V material can say more than its number and room, for example that you can shoot through it. That is not carried
  over yet. The command counts the shapes it was on.
- A triangle with no area is left out and counted. So is a sloping box or cylinder that is too thin for its own
  length, for example 1 cm over 4 km. One that lies along an axis keeps its sides.
- `--from x,y,z --at x,y,z` moves the whole file: the first point lands on the second. `--turn` turns it about that
  point, in degrees, anticlockwise seen from above. Give a `.ybn` of the map the spot `gta5 place` prints, so both land
  in one place. The collision inside a `.ydr` is around the model's own zero point, so there `--from` has to be 0,0,0,
  and with `--into` it takes no spot at all.
- `--into prop.zdr -o new.zdr` puts the collision inside a GTA VI model instead, which is where a placed prop has it.
  Get the `.zdr` with `vicerpf cat --loose`, or give a sized resource file. The same kind of file comes out. The model
  itself doesn't change, and collision it already had isn't used anymore. The prop's `.ztyp` also has to say it has
  collision: the one `gta5 place` writes does.
- A mesh of more than 16,000 shapes is split.
- It reads its own file back before it writes it, and stops if a corner moved by more than half a step. A step is the
  size of the mesh over 65,534: 1.5 mm for one of 100 m.
- It reads files of GTA V Legacy: a `.ybn` of resource version 43, a `.ydr` of 165. A `.ybn` can hold up to 64 MB once
  inflated. Converting takes about 6 to 18 times that size in memory.

`vicerpf gta5 map place.ymap place.ytyp` shows what a GTA V map mod places, with no game folder. It only reads.
`vicerpf gta5 place` (below) writes GTA VI placement files.

- For a `.ymap` it lists each model placed and how many times. Things a map file can hold besides models (parked cars,
  grass, occluders, lights) are counted by kind. Counting grass and lights is not tested yet.
- For a `.ytyp` it lists each model with its kind of file, its texture dictionary and the distance you see it from. An
  interior also shows how many things, rooms, portals and entity sets it has.
- `--json` prints one object per file, with everything it read: positions, rotations, scales, flags, LOD parents, boxes, rooms with their boxes
  and portals with their corners.
- GTA V stores names as numbers. The command knows a name when a file next to the one you give it has that name, and
  shows the number when not.
- A rotation is shown as the file stores it. For a model in a `.ymap` that is the inverse of how it stands.
- It reads GTA V's compiled files (resource version 2), up to 64 MB once inflated. It does not read XML ones.

`vicerpf gta5 place place.ymap place.ytyp --game <game> --name <name> --at x,y,z -o <folder>` writes GTA VI placement
files: `<name>.ztyp` with the kinds of model, and `<name>.zmap` with where each one stands. An interior also gets a room
file (`.zmt`) and a `.zmap` of its own. Give it all the `.ymap` and `.ytyp` files of the map at once. Seen in
game under larp (2026-12-22): a house and a footbridge stood where it put them.

- `--at` is where the map goes in GTA VI. `--from` is the point of the GTA V map that lands there. Without it that's the
  middle of the map, at its lowest height. `--turn` turns the map about that point, in degrees, anticlockwise seen from
  above.
- It prints the spot it used as `--from`, `--at` and `--turn`. Give `gta5 collision` the same three for the map's `.ybn`
  files. The collision inside a `.ydr` goes in the model's `.zdr` with `--into`, without a spot.
- It needs the game folder because the new files start from small ones of the game. It writes nothing there, and
  stops if `-o` is in it.
- Pick a `--name` the game doesn't have. The command doesn't check that.
- Positions, rotations, scales and LOD distances carry over. The boxes that say when the map loads are worked out anew.
- A model needs its name, not only its number. So keep the `.ydr` files next to the `.ymap`: names come from the files
  there.
- Each `.ymap` gets its own `.zmap`, and one with more than 1,500 models is split. With more than one they are
  `<name>_1.zmap`, `<name>_2.zmap` and so on.
- A model or a placed thing with a number past 1,000,000 is left out and counted.
- Not done yet, and counted in the output: models that aren't in one of the `.ytyp` files (GTA V's own
  props), `.yft` models, far LOD models, models that only show at some hours, parked cars, occluders, grass, far lights,
  and extras on models such as lights and ladders.
- GTA V's flags on models and placed things don't carry over. It counts how many had some.
- It doesn't convert the models, textures or collision. `gta5 model`, `gta5 textures` and `gta5 collision` do that.

An interior in the `.ytyp` comes along with its rooms, portals, entity sets and the things in it. No game run has tried
one yet.

- The files are `<interior>.zmt`, which says where each room is, and `<name>_interior_<interior>_milo_.zmap` for each
  place it stands. All placed interiors are counted together, and from the second on the number comes first:
  `<name>_2_interior_<interior>_milo_.zmap`. The interior itself is in `<name>.ztyp`.
- It keeps the name it has in GTA V, so make sure GTA VI has no interior of that name. If its name isn't known, it's
  `<name>_interior_1` and so on, and the output says so.
- Its collision is a file of its own. Make it with `gta5 collision` without `--from` and `--at`, name it
  `<interior>.zbn` and add it to the same archive as the `.zmt`. vicerpf then writes the list the game finds it by.
- A room is the box GTA V gives it. A room that isn't a box, such as an L, reaches further than its walls. A room with no
  box gets the whole interior's, and the output says so.
- Every room gets the same light, one of the game's own settings. GTA V's names for them mean nothing in GTA VI.
- Of a portal's flags only 2, 8 and 64 carry over, and mirrors and a portal's own sound setting don't. Neither do a
  portal's opacity (`opacity`), a room's flags and exterior visibility depth (`exteriorVisibiltyDepth`), and places with
  their own light and colour. It counts these.
- A placed interior's group and floor are always 0, and its scale is always 1. It counts the ones with another scale. A
  room keeps its floor.
- A placed interior's `MLOInstflags` is not read. The new one has the value of the game's file it starts from.
- A thing in no room and no portal goes with the outside, and it counts them.
- It has no sound settings and no far model yet. The game's own interiors nearly all have both.
- Left out, with the reason: an interior with no room besides the outside, with more than 31 rooms, with a portal that
  doesn't have four corners, and with a number past 1,000,000. Also one with more than 10,000 things, rooms, portals and
  sets, or more than 4,000 in one list, such as the things of one set. In all interiors together it takes 50,000 of
  those. It takes 1,000 interiors, and places 1,000.
- A portal that leads to a room that isn't there stops the command, and nothing is written. `gta5 map` stops on it too.

`vicerpf gta5 textures car.ytd -o <mod folder>/data.rpf/<path>/<name>.ztd` turns a GTA V texture dictionary into a
GTA VI one, with no game folder. The file it writes is a sized resource file (above), so `mod pack` puts it in place
of the whole entry. Seen in game under larp (2026-12-22) with an earlier build: DXT1, DXT5 and A8R8G8B8 textures, on a
car's instrument cluster. DXT3 and BC7 are only tested offline. We only tried it on `.ytd` files we made ourselves, not
on one from GTA V.

- DXT1, DXT3, DXT5, BC7 and A8R8G8B8 textures carry over with their names, sizes and pixels. Nothing is compressed
  again.
- A8R8G8B8 mip levels carry over down to 1 x 1. DXT and BC7 ones stop at the last level with both sides at least 4
  pixels, because GTA V stores the smaller ones as less than a whole block. The rest are dropped and counted, and so are
  levels past the end of the file.
- The mip levels of a texture whose size isn't a power of two aren't proven, uncompressed ones included. We have no GTA V
  file that shows how it stores them.
- A texture in another format is listed with why it was left out. So is a second texture of the same name, and one whose
  name isn't UTF-8 text.
- A `.ytd` that holds more than 512 MB once inflated stops with an error, and so does one whose textures would take more
  than 512 MB of pixels in the `.ztd`. Split the textures over several dictionaries.
- Two textures of a `.ytd` can use the same pixels, and each gets its own copy. When such copies add up to more than 64 MB
  it stops with an error. Save the `.ytd` again so that each texture has its own pixels.
- The game asks for a texture by name. The new dictionary replaces the whole old one, so it needs every texture name
  the old one had.
- A GTA VI car's body textures are not in a dictionary. They are in the texture stores (`.ttpf`): use `--map`, below.
- It also takes a `.ydr`, for the textures inside that model.
- It reads the `.ytd` of GTA V Legacy (resource version 13). One from GTA V Enhanced stops with an error.
- The dictionary is laid out for the Xbox build only.

`vicerpf gta5 textures car.ytd --map names.txt --game <game folder> -o <mod folder>` puts the textures into GTA VI's
texture stores instead. You say which texture replaces which in `names.txt`, one a line: the GTA V name, a comma, then
the GTA VI name or its 16 hex digits. Lines that start with `#` are skipped.

```
# GTA V name, GTA VI texture
adder_body, e2a94fec5fcbceb5
adder_livery, my_new_livery
```

`vicerpf refs <game folder> <path of the model>` lists the textures a GTA VI car uses. Each texture is written as
`<mod folder>/<store>.ttpf/<16 hex digits>.png`, in the store the game keeps it in. Run `mod check` next: it reports a
texture its store can't take. Tried in game under larp (2026-12-22) with an earlier build and one picture on two
vehicles: on the bulldozer's wire mesh its colour and its holes both showed.

- On a part with layers of paint and dirt, only some of your picture may show. On the wastelander's bed the holes showed,
  but the colour did not.
- At the game's own size a texture keeps the store's format, mostly BC7. So the picture is compressed again and loses a
  little quality, and its mip levels are made from the largest one. BC1 has no half-transparent pixels, and BC5 keeps only
  red and green.
- At another size it takes the format of another texture of that size, BC7 sRGB first. That suits a colour texture. A
  normal or specular map would most likely look wrong, so give those the game's own size. The command says which
  textures have another size.
- A few textures are in two stores. The PNG is written for each of them. If `mod check` says one of the two stores can't
  take the size, delete that PNG.
- Many cars share textures. A changed one shows on every car that uses it.
- A name the game doesn't have becomes a new texture, in `ttdb_vehicles_loose_0_1.ttpf` or `_1_1` by its hash. Nothing
  shows it until a model or a sticker asks for it.
- The new size may differ from the old one, but the store needs another texture of that size.
- The `.ytd` can hold up to 512 MB, listed or not. Split a larger one first.
- `mod pack` writes the whole store again, and the vehicle stores are 195 to 890 MB. To use
  two mods that change one store, put both in with `mod install`.
- DXT3 textures and ones of more pixels than 8192 x 8192 are left out. Normal and specular maps go in as they are, but
  GTA VI may use their channels differently.

`vicerpf gta5 addon <folder> --to banshee` turns a GTA V add-on car into a mod that adds it to GTA VI.
Three add-on cars and a van made with `gta5 addon` alone have been driven in the game with a test loader. The cars were on
the `banshee`, the van on the `boxville`. The new car needs mod loader v0.2.6 or newer.

The new car is a copy of the game's car that `--to` names. It gets the add-on's values, handling and body. The game's
own car stays as it is.

```
vicerpf gta5 addon <car folder> --to banshee --name mycar --shown "My Car" --game <game folder> -o mymod
vicerpf mod install <game folder> mymod
```

- `<car folder>` is the add-on as you downloaded it, unpacked. Its `vehicles.meta`, `handling.meta`, `<model>.yft` and
  `<model>_hi.yft` can be anywhere in it. `<model>` is the add-on's own model name. If it has only a `dlc.rpf`, take the
  files out with OpenIV first.
- `--to` is the game's car to build on: `banshee` for a car, `boxville` for a van or `double` for a motorbike. `stanier`
  still works, but it isn't right yet (see `gta5 body`). With `--body` it can be any car without a folding
  roof. Pick the one closest in size then, with the same doors.
- The body is made the same way as `gta5 body` above makes it, from `<model>.yft` and `<model>_hi.yft`. The stock car's
  wheels go to the add-on's places and sizes too. That has not been tried in the game on the boxville yet. The double's
  wheels stay where they are. Without a `<model>_hi.yft` it uses the one there is. The command says what will look
  wrong. It stops when there is no `<model>.yft`, and when two of them have the same name. It also stops at a `.yft`
  from GTA V Enhanced.
- `--body <models>` takes models you converted yourself instead: a folder with `mycar.zft`, `mycar_mid.zft` and
  `mycar_hi.zft`. All three can have the add-on's model name or the stock car's too. The command stops when one is
  missing or broken, and it says which files it took.
- `--car` picks the car when the folder has more than one. Without it the command stops and lists them.
- `--name` is the new car's name, 1 to 15 of `a-z`, `0-9` and `_`. Without it the car keeps its model name.
- `--shown` is the name players see, in English only. Without it they see the new car's name.
- `--colour C81E1E` is the body colour as RRGGBB. Without it the car has the stock car's.
- `--mods <folder>` says which mods folder to look in for a mod that already has the name.
- `-o` is a new folder or an empty one. The command never writes over a file.

These carry over:

- from `vehicles.meta`: the class, plate, wheel type, swankness, buoyancy, most flags, and the numbers and switches the
  game has a known field for. The command lists every field it leaves out.
- from `handling.meta`: the same fields as `gta5 handling` above. Without a `handling.meta` the car drives like the
  stock one, and the command says so. The car that `--to` names needs all its own handling records. Some lack one, such
  as `trailersmall`. `mod check` and `mod install` then say a patch finds nothing in the entry, and nothing is installed.

These don't:

- its own collision, tuning parts, sound and textures. The new car has the stock car's.
- its liveries. The new car has none, and none of the stock car's wraps either.
- on a motorbike, the `double`'s shop parts that have a model, such as mudguards and exhausts. They are made for its own
  body, so the shop doesn't offer them for the new bike.
- on a motorbike, how it leans, wheelies and stoppies (`SubHandlingData`). Those stay the `double`'s.
- its make. If the stock car has another make, the new car has none.
- flags that go with the stock car's parts, such as the ones for extras and liveries.

A `.meta` file that is broken or over 4 MB is skipped, and the command names it. It stops when the car itself can't be
read, when two files give the same car different values, and when the add-on is not a car or a
motorbike. It also stops when a motorbike is given a car to build on, or a car the `double`.

## New cars

`vicerpf car copy` writes a mod that adds one of the game's cars again under a new name. Every stock car stays as it is.
The new car needs mod loader v0.2.6 or newer. Copies of a car, a bike
and a truck have been in the game with a test loader, without a crash. A copy of the banshee came out black there and
didn't take paint. `mod install` rebuilds `packs.rpf` and `data.rpf` for it, which needs about 6 GB of free disk.

```
vicerpf car copy banshee vrcar1 --game <game folder> -o mycar --shown "My Car"
vicerpf mod install <game folder> mycar
```

- The first name is a stock car's model name. The second is the new car's: 1 to 15 of `a-z`, `0-9` and `_`.
- `--shown` is the name players see. Without it they see the new car's name. It goes into the English
  text table only, so a game in another language doesn't show it.
- The new car has the same model, sound and parts as the stock one, but for the parts that go with a wrap. It has one
  kit and one layout of it. It gets a car record, a kit, a layout, class items, handling and a shown name of its own.
- It has none of the stock car's wraps. 86 of the 327 cars wear one as they spawn, so their copy can have a different
  colour. The game drops their pictures with the car they came with, and it crashed when two cars had pictures of the
  same name.
- The mod folder has the new car's data files (up to six), its lines in three lists of `vehiclecontent.zmt`, its handling
  records and its label. If the stock car is on the list of light files or the priority list, the new car goes on it
  too. Its three models go in `stream/`.
- The command stops when the game or an installed mod already has the name, or when the folder of `-o` holds
  something. `--mods <folder>` says which mods folder to look in.
- It also stops for a stock car it can't copy, such as one with no kit, or one whose record or body names a wrap. The
  message says why. Pick another one then.
- Game version 1.0.2.1 has room for 350 cars, which is 23 more than it has. `mod install` counts them in the list it would write,
  whichever way the mods change it, and refuses the mod that goes past 350.
- `mod install` rebuilds `packs.rpf` (4.8 GB) and `data.rpf` (481 MB). It doesn't rebuild `levels.rpf`.
- To change how the car drives, edit the values in the mod's `vehiclehandling.zmt.patch.json` and install it again.

## Mods

`vicerpf mod pack <game folder> <mod folder> -o <mods>\rpf` rebuilds every archive that the mod's
loose files go into (laid out like the package: `common.rpf\data\version.txt`, nested archives
included), each once. The mod loader ([vicerpf-modloader](https://github.com/0x000NULL/vicerpf-modloader)) is a mod (`vicerpf_mods.dll`) for every Xbox layer (VIctory and its
forks, darner, larp and its forks) that makes the game open those rebuilt archives in place of its own, so the
install is never changed; see its README. Which layers it was run under, and when: ViceHook's
[docs/COMPAT.md](https://github.com/0x000NULL/vicehook/blob/main/docs/COMPAT.md).

`vicerpf mod pack <game folder> <mod folder> -o <folder> --loose` writes the mod as loose files instead, which the mod
loader 0.2.0 and newer reads in place of the game's with no archive rebuilt in place: `common/data/version.txt` for a
file of common.rpf (`platform/` for data.rpf, `audio/` for audio.rpf, and a pack's own mount, such as `story000/` for
story000.rpf and story000_script.rpf), the whole changed archive for a file inside a nested one
(`platform/data/credits/credits.rpf`, or `story000/data/itemdatabase/catalog_sp.rpf`: 6.8 MB, not the 20 GB story000.rpf),
and `g/<path>` for a texture store or an archive with no mount. The packs' mounts are the ones the mod loader's log shows
the game asking for (`mount story000: is ...`), since their names follow no rule: story000_bvh4.rpf is `story000_bvh`,
core_bvh4.rpf `bvhpack` and core_licenses_data.rpf `core_licenses`. A nested archive is copied out of the game's
archive and rebuilt on its own, so the top archive is not rebuilt for it: the item database's catalog_sp.rpf packs in
8 s with about 20 MB of work space, where rebuilding story000.rpf took 38 s and 20 GB. A file of the top archive itself
still rebuilds the top archive in the work folder. Not working in the game: an archive the game mounts through a content changeset, served loose.
Those include `packs/base/data/weapons/weapon_metadata.rpf` (ccs_core_weapon) and the language archives such as
`american_final.rpf`, both read through `platform:`. Four larp launches crashed at start after the loader served one,
the game's own unchanged weapon_metadata.rpf among them. A trace showed the game reads such an archive's header and table
of contents from the loose file and then never reads its entries from anywhere, so its files never load. An archive
the game's own code opens, as the item database opens story000.rpf's catalog_sp.rpf, loads loose. So a change to a
changeset archive ships in a rebuilt top archive: pack it without `--loose` (a rebuilt data.rpf is about 481 MB, a
rebuilt packs.rpf 4.8 GB). `--loose` warns when it writes an archive under `platform/`. A
streamed resource (a model, a texture dictionary, a `.ztyp`) isn't read through a mount, so it goes to
`stream/<its file name>` instead: the entry under a 16-byte header, as the game reads a loose resource (FORMAT.md, "Loose
resources"); the mod loader reads these from 0.2.1 on. It is made from the game's own entry, or from the mod's
whole file for it with the edits that come after that file, so no archive is rebuilt
for it, not even a 76 GB levels.rpf. A
new model that sits directly in a mounted archive goes to `stream/` too. A loose file has no texture list and no other
columns of an archive. A
file the mod already has under `stream/` is copied when it is a loose resource and its contents read. `mod check` does
not look at `stream/`. A `.zbn` that covers another
area than the game's own is refused: its box is in the archive's table, so pack it without `--loose`. One already under
`stream/` is copied with a warning, because `mod pack` does not know which entry it is for. A new `.zbn` directly in a top
archive with a mount is refused too. Anywhere else its whole archive goes out, with the box. `vicerpf cat --loose <entry>`
writes one from an entry of the game, which is how a mod adds a model under a new name
(`cat --loose ...\mint_sign_biohazard_01a.zdr > stream\vh_sign.zdr`, plus its archetype in a `.ztyp`). The folder is
the `data/` of a ViceHook mod package with loose files, and goes into `mods\loose\<mod>\` as it is.

`mod install` puts a mod's `stream/` files in `<mods>\loose\<mod>\stream\`, and `mod uninstall` takes them out again.
It refuses a file name another installed mod already has, and a `loose\<mod>\stream` folder it did not make itself.
It keeps a list of the files it put there and never deletes or replaces any other, in `stream` or next to it. If a new version of
the mod has a file with the name of one of yours, it isn't installed until you move yours away. A file under a name on
that list is the mod's, so don't edit it there. On most disks it is the same file as the one vicerpf keeps for the mod, so
an edit changes both, and an uninstall removes both. Else the next `mod` command puts the mod's own back. To change it,
change it in the mod's folder and install the mod again. After an uninstall the
game still reads the files you left in `stream`. `mod pack`
without `--loose` leaves them out and says so.

In the game so far (Xbox Series 1.0.2.1 under VIctory): on 2026-12-01 a rebuilt archive with one changed
ordinary file (`data\version.txt`) loaded. On 2026-12-02 two launches crashed on resources written by the
old writer (up to 0.2.1, which stored them as files); a later launch that day ran for about 13 minutes on a rebuilt data.rpf,
audio.rpf (28.5 GB) and textures.rpf, made by two installed mods and one `mod live` pack, with ViceHook
loaded as well, and was closed normally. VIctory's request log (`--set VICTORY_DSTORAGE_LOG=<file>`)
shows 813,549 DirectStorage requests, none failed. The archives were written by the writer as it is now
but for one thing: a label that two mods changed still had the losing text in the table, with nothing
pointing at it (a later edit of a label now replaces an earlier one). What that run showed, and what it
did not:

- Text table (JSON): the game read the rebuilt `global` of american_final.rpf (one zlib chunk, 1,435,717
  stored bytes for 3,932,160), and a scan of the emulator process's memory found the mods' edited texts
  in the decompressed string page. No edited label was seen on screen.
- PSIN (XML): the game read the rebuilt `main_colortable.zmt` whole, and the scan found its edited
  bytes in memory.
- Textures (PNG): the game read three rebuilt texture dictionaries stored in uncompressed chunks by
  `mod live`, their pixels unchanged until the live edit.
- Live edit: the PNGs of two pause menu dictionaries were painted while the game ran, and `mod live`
  wrote both into the open archive. When the menu was opened again the game read pausemenu_textures.ztd
  again (its three chunk requests, 74 seconds after the first read and 27 seconds after the edit) and
  drew the painted icons of the menu's first page, without a restart. The other one,
  pausemenu_map.ztd, was read once, after the edit, and the map screen still showed its filter icons
  unpainted: the game draws those icons from a texture store, `data\ttdb\ui\ttdb_ui.ttpf`, not from that
  dictionary (Texture stores, below).
- Two mods: both were installed together, the install named the text table both change and said that
  the later mod wins where they change the same label, and the scan found the texts of both. Which text
  the shared label has in the game was not read back there (the rebuilt table decodes to the later
  mod's). After `mod uninstall` of both, and with the `mod live` pack's archive and the loader taken out
  by hand, the mods folder listed as before (names and sizes).
- Not shown: the replaced sound and the replaced loading spinner texture, which the game did not ask
  for in that session (its requests fell in 383 other sound packs of the rebuilt audio.rpf, 324 of them
  read whole, none failed); and a texture
  stored in zlib chunks by `mod pack`, since the textures drawn were `mod live`'s.

A fourth launch that day (16:52 to 17:05) ran on a data.rpf, audio.rpf and textures.rpf rebuilt by
`mod install` of two mods (labels of the text table, one of them changed by both; the colour table; two
pause menu dictionaries, 110 textures stored in zlib chunks; one sound). The screen was locked, so no key
reached the game and it stayed on its start screen until it was closed: 9,767 DirectStorage requests,
none failed. On that screen the game had read the rebuilt `global` (one zlib chunk, 1,435,708 stored
bytes for 3,932,160) and the rebuilt colour table whole. A scan of the process found the label texts of
both mods in the string page, with the later mod's text for the label both change and not the earlier
mod's, and the edited colours inside the game's own colour table, between its other groups and not behind
the file's header: the PSIN file was parsed, not only read. The textures and the sound were not asked for
on that screen, and no edited label was on screen. `mod uninstall` of both mods then removed everything
vicerpf had put into the mods folder: its listing (names, sizes, times) was the one taken before.

A fifth launch (2026-12-02 23:01 to 23:12) ran on a data.rpf, audio.rpf and textures.rpf (459 MB,
27,221 MB and 184 MB) rebuilt by `mod install` of two mods (three and two labels of the text table as
JSON, one label changed by both; the colour table as XML; 110 PNGs of two pause menu dictionaries; one
sound as Ogg Opus): 132,873 DirectStorage requests, none failed. What it showed:

- Text table (JSON), on screen: the pause menu showed two edited labels, among them the label both mods
  change, with the later mod's text.
- Textures (PNG), on screen: every icon of the pause menu carried the square painted into its PNG, from
  the pack `mod install` made (zlib chunks; the dictionary's three chunks were requested when the menu
  opened).
- PSIN (XML): the game read the rebuilt colour table whole (37,888 of 37,888 stored bytes), and a scan of
  the process found its four edited values in memory.
- The map's filter icons stayed unpainted there too: the game draws them from the store (above), and
  `mod` takes a store's textures since then (Texture stores, below).
- `mod uninstall` of both mods left the mods folder as it was (the same names, sizes and times).
- Not shown in the game: a replaced sound (the sound chosen is in one of the 4 of the 231 packs of
  `sfx/core.resident.rpf` that the game does not read at start), a texture made from a DDS, an edit of a
  texture store, an edit of an RBF0 layout, and a mod made in the desktop window (all but the layout
  shown in the sixth launch, below).

A sixth launch (2026-12-11 08:32 to 08:45) ran VIctory from a home of its own (`VICTORY_HOME`: its own
mods folder, a copy of a test save) with the mod loader from the v0.3.0 release zip, on a data.rpf,
levels.rpf (76 GB), textures.rpf, audio.rpf and `data\ttdb\ui\ttdb_ui.ttpf` rebuilt by `mod install` of six
mods: 23 labels of the text table (JSON); two pause menu icons as DDS; 60 textures of the texture store
(PNG); the pause menu's music, its 8 channels replaced by tones (Ogg Opus); a map file
(`ss_07_hd_11_104_154.zmap` of suburbs_south's `ss_metadata.rpf`) with four entities added, copies 25 m
above originals with IDs of their own; and a mod made through the desktop window's server (two icons
staged as PNGs and built with its Build, driven over its HTTP API rather than by hand): 443,973
DirectStorage requests, none failed, and no error in VIctory's log. What it showed:

- Map file (XML, items added), on screen: a copy of a portable cabin stood on the elevated metro track,
  25 m above the original, which stood on the ground below it. The game read the map file from the rebuilt
  map metadata archive (one request of its 11,820 stored bytes, 2,434 requests in that archive). The copy
  of a building (`ss_07_boatyard`, whose entity has a low-detail parent) was not seen; the camera could not
  be turned towards it, so whether it was drawn is not known.
- Texture store (PNG), on screen: every filter icon of the map screen carried the square painted into its
  PNG (2,384 requests on the rebuilt store).
- DDS, on screen: the pause menu's map icon was the DDS given.
- The window's mod, on screen: the pause menu's settings icon was the PNG staged in the window's server.
  Its icon and the DDS one are in the same dictionary: the two mods' edits merged.
- Text table (JSON), on screen: the labels of the pause menu and of the map screen's tabs.
- Sound: the game read the replaced music stream while the pause menu was open (33 requests, 16.8 MB of
  its 64.3 MB) and logged no decoder error; the tones were not heard, as VIctory's sound recorder
  (`VICTORY_AUDIO_CAPTURE`) is only in a build with its `diagnostics` feature.
- `mod uninstall` of all six left the mods folder as it was (the same names, sizes and times).
- Not shown in the game: an edit of an RBF0 layout.

A seventh launch (2026-12-16, VIctory-NVIDIA 14:46 to 14:50, larp 15:01 to 15:08) ran each layer from a home of its own
with a copy of a test save, the mod loader from the v0.3.4 release zip, and `data\ttdb\ui\ttdb_ui.ttpf` rebuilt by
`mod install` of one mod that adds two textures the store does not have (`index_help` and `index_photomode`, 128 x
128 PNGs painted green). What it showed:

- Under both layers the loader served the rebuilt store, the game read its new head (the table and the index with
  the two added textures in hash order), went into the world and opened the pause menu. Under VIctory the game made
  164 DirectStorage requests on the rebuilt store, none failed: its other textures still read through the rewritten
  index.
- Not shown: an added texture on screen. The pause menu draws those two icons from its dictionary
  (`pausemenu_textures.ztd`) and never asks the store for them, so the green ones did not appear and no request fell
  in the added bytes. A UI asks a store for a texture its flow declares as a tiled texture resource; the textures
  added that way to a phone screen drew in the game, as the change's author reported (Texture stores, below).
- The loader's logs, the request log and the pictures are in `H:\GTA6\layers\results\vicerpf-p9-victory-20261216-144642`
  and `vicerpf-p9-larp-20261216-150153`.

An eighth launch (2026-12-16, VIctory-NVIDIA 16:28 to 16:32, larp 16:32 to 16:38) did the same as a player of 0.4.0
would: `vicerpf mod loader --yes` put the loader into an empty mods folder from its own release (vicerpf-modloader
v0.1.0, SHA-256 `0d09b392...0310ea69`, checked by vicerpf), and `mod install` took the same mod as a zip. The store it
built is byte for byte the seventh launch's. Under both layers that loader served the store and the game read it
(VIctory: 164 DirectStorage requests, none failed). Logs in `H:\GTA6\layers\results\vicerpf-p9-victory-20261216-162856`
and `vicerpf-p9-larp-20261216-163232`.

A ninth launch (2026-12-16, VIctory-NVIDIA 17:50, 18:08, 18:53 and 19:19, larp 18:13 and 19:25) ran one mod: five
filter icons of `ttdb_ui.ttpf` given as 256 x 256 PNGs (the store's are 128 x 128), `vr_added_tile`, a 512 x 1024
texture the store does not have, named in place of `TILE_LRG_P_WEAPONS` by the map screen's layout and its flow
(`map_scripted/screens` and `map_scripted/flow/map_scripted_main.zmt`, edited as XML), and the pause menu's labels
in `global` "translated" through `lang export` and `lang import` of a PO file. What it showed:

- Resized textures, on screen: the map screen's filter column drew the 256 x 256 icons, under VIctory with their
  frame and the corner the 128 x 128 ones cannot hold.
- An added texture, on screen: the Progress tab's Weapons tile was the added texture's yellow and black stripes,
  under VIctory and under larp.
- PO file, on screen: the pause menu and the map's tab showed the translated labels ("[PO] Karte", "[PO] Spiel",
  ...) under both layers.
- Under VIctory, 195 DirectStorage requests on the rebuilt store, none failed. The logs and pictures are in
  `H:\GTA6\layers\results\vicerpf-p9-victory-20261216-175031`, `-180843`, `-185321` and `-191959`, and
  `vicerpf-p9-larp-20261216-181329` and `-192509`.

A tenth launch (2026-12-16, VIctory-NVIDIA 20:03 without mods and 20:06 with one, larp 20:11) checked sounds from
WAV. The mod put a 44.1 kHz WAV in place of each of the 8 stems of the pause music (pack `02d70d891ec849a9` in
`sfx/core.streams.rpf`). Each WAV is a steady tone at its own pitch (571 Hz to 2714 Hz), at the same RMS as the stem
it replaces. `mod install` turned them into Opus at 48 kHz. VIctory's diagnostics build recorded what the game played
in both of its runs. What it showed:

- The tones play: 55 seconds of the pause menu hold all of them, in the game's own mix.
- At the right loudness: the gain the game gave each tone, applied to the original stems, predicts the music in
  the run without mods within 3% from 10 s to 35 s into the pause (0.00126 against 0.00123, 0.00408 against
  0.00403). Before that the game fades the music in, and after it fades it out. The game sets each stem's level
  itself (from about 0.08 for the first stem to 0.01 for the last), so a stem's own loudness is kept and the game's
  mix is left as it was.
- Under larp the loader served the rebuilt `audio.rpf` (561 opens, none failed), and the game reached the world.
  larp does not record its sound.
- The recordings, tone measurements and logs are in `H:\GTA6\layers\results\vicerpf-p9-victory-20261216-200320`
  (without mods), `-200631` (with the mod) and `vicerpf-p9-larp-20261216-201102`.

An eleventh launch (2026-12-16 and 17, VIctory-NVIDIA's diagnostics build 20:56 to 21:10, larp LARPTIMES) rechecked
the seventh to tenth launches the stricter way: every check a test, against a control run, twice. Four mods
went in together: the ninth launch's (five filter icons of `ttdb_ui.ttpf` at 256 x 256, `vr_added_tile` and
`vr_added_arrow` added to the store and named by the map screen's layout and flow, the pause menu's labels
translated through a PO file), two patch mods that each add an item to the Brief tab's index list
(`map_scripted_main.zmt.patch.json`, on top of the first mod's whole XML of that file), and the tenth
launch's tones. The control runs had the same loader, ViceHook and steps, and no vicerpf mod. How it ran:

- The menus were walked by state, not by a timer. After each key, a picture of the window (PrintWindow) is
  read for the state it should lead to: the pause list, then the Map, Brief and Progress tabs (the pink
  label in the header). The next key waits for that state, and a key is sent again (up to 3 times) when
  the state doesn't come within 15 s. Under VIctory the keys go through its keys file; under larp, as pad
  presses through ViceHook's control pipe (`pad`, ViceHook main at 7f1000d, built for this).
- Three pictures of each state were checked by `check.py` (in the launch folder), each against a line:
  the share of the icons' magenta and green in the Map tab's filter column; the share of near-black there
  (the selected filter's icon is drawn as a black silhouette, a whole square for the mod's opaque icon);
  the share of the added tile's yellow on the Progress tab; the width of the header's second label ("[PO]
  KARTE" against "MAP"); and the rows of text under the Brief tab's four. A check passes when every
  picture of the mod run is past its line and no picture of the control run is.
- The game's reads: `mod reads --dstorage` mapped VIctory's DirectStorage requests onto the rebuilt store's
  textures and the loader's reads onto the rebuilt archives' entries. A check needs a read of the bytes a
  mod changed.
- The sound: from the mod run's recording, the gain the game gave each tone; those gains on the original
  stems predict the control run's music, which must hold that prediction at 1 +- 10% times in each 5 s
  from 10 s to 35 s after the music starts (`sound_check.py`).

Under VIctory, both pairs (control and mod at 20:56 and 20:59, then 21:03 and 21:06) passed everything:

- Resized textures, on screen: icons 0.0162 against 0.0000 (line 0.002), selected icon 0.0388 against 0.0013
  (line 0.01). The game read the new bytes of `filter_story` and `filter_vehicles`.
- An added texture, on screen: the tile's yellow 0.1064 against 0.0001 (line 0.03). The game read
  `vr_added_tile` and `vr_added_arrow`, both added.
- PO file, on screen: the label 0.0605 of the window's width against 0.0216 (line 0.045). The game read the
  rebuilt `global` of american_final.rpf.
- Patch mods, on screen: two rows ("Weapons", then "Vehicles") under the game's four, against none. The game
  read the rebuilt `map_scripted_main.zmt`.
- Sound from a WAV, at the right loudness: the control held the predicted music at 1.069 to 1.082 times in
  the first pair and 1.075 to 1.088 in the second. The game read the rebuilt pack.

Changes to checks, with the reason: the selected-icon line (0.01) was set from the first control run
(0.0013) and the ninth launch (about 0.038) before the mod runs. The rows check counted a row's one-pixel
divider as a row (3 for 2 items) and now counts only bands as tall as text. The sound check first compared
each window's RMS and failed the window where the tabs change, whose own sounds (0.0137 against 0.0012 of
music) are in the recording; it now takes the level of the predicted music in the recording, which other
sounds don't move.

Under larp (started with LARP_SAFE_MODE=0 and LARP_CONTROLS=pad), a first series at 01:30 to 01:55 on the
17th:

- The first control run never reached the pause menu: 5 tries, and larp read none of the presses. The other
  three runs walked every state.
- On screen, mod against control: selected icon 0.0377 against 0.0000, the tile's yellow 0.1052 against
  0.0001, the label 0.0599 against 0.0214, two rows against none. Each past its line.
- The icons check reads 0 in both runs. Under larp the Map tab's filter column shows only its first two
  rows, in the control run as in the mod run: the map behind it has not loaded, and the rows the check
  measures (the unselected icons) are not drawn. The resized `filter_story` is drawn: the selected row is
  the mod's whole black square where the control has the book. So V1 stands on the selected-icon check
  under larp, and the icons check is left out there, not given another line.
- The read maps said the mod runs read none of the changed entries, which the screen contradicts. The
  loader logged reads made through ReadFile, and larp's DirectStorage reads with NtReadFile, which ReadFile
  is built on. vicerpf-modloader 8a88cd2 hooks NtReadFile instead (its harness checks a read of each kind is
  logged once), and the larp series was run again with it:

Second larp series, with vicerpf-modloader 8a88cd2 (04:05 to 04:48 on the 17th; run one at a time after the
first try's queue was stopped by the session's low-memory reaper during mod-1 at 04:15, which also ended larp:
its log runs normally to the stop, with no error): all four runs walked every state. On screen, both pairs: selected
icon 0.0377 against 0.0000, tile 0.1052 against 0.0001, label 0.0599 against 0.0214, two rows against none.
The reads still showed none of the changed entries: the loader logged 612 reads of the rebuilt data.rpf, the
same as before. larp's DirectStorage reads through a handle of its own for each read, made with ReOpenFile from
the one the title opened, and the loader knew only the title's. vicerpf-modloader 771d501 hooks ReOpenFile and
counts a reopened handle as its file's (its harness checks a read through one is logged), and a third series
runs with it:

Third larp series, with vicerpf-modloader 771d501 (05:55 to 06:19 on the 17th, one run at a time): all four
runs walked every state on the first key. On screen, both pairs: selected icon 0.0377 against 0.0000, tile
0.1052 against 0.0001, label 0.0599 against 0.0214, two rows against none. This time the read maps show what the
screen shows, in both mod runs: larp read the replaced `filter_story` (2 requests in its new chunk) and the added
`vr_added_tile` and `vr_added_arrow` (1 request each) of the rebuilt `ttdb_ui.ttpf`, both `map_scripted_main.zmt`
and `global` of the rebuilt data.rpf, and the tone pack of the rebuilt audio.rpf. The control runs had no vicerpf
mod. So P9, V1 (by the selected icon) and V2 pass under larp too, twice, with the new bytes read.

Change to the picture taking, before the second larp series: run.ps1 took the window from the process's
MainWindowHandle, which can be ViceHook's overlay while the overlay shows anything (vh-improve found this in its
own runs). It now takes the largest visible window of the process that is not of class ViceHookOverlay. The
first series' pictures show the game's menus, so they were not affected.

The pictures, read maps (`reads.txt`) and loader logs are in `H:\GTA6\layers\results\vicerpf-v27-<run>-<layer>-<time>`:
VIctory `control-1-victory-20261216-205615`, `mod-1-victory-20261216-205948`, `control-2-victory-20261216-210354`
and `mod-2-victory-20261216-210625`; larp's third series `control-1-larp-20261217-055540`, `mod-1-larp-20261217-060215`,
`control-2-larp-20261217-060836` and `mod-2-larp-20261217-061348`.

A twelfth launch (2026-12-17, VIctory-NVIDIA's diagnostics build 09:33 to 10:02, larp 10:01 to 10:12) checked
other tools' packages, a sound added to a pack, and ragetools' or_loader.dll beside vicerpf's loader. The mods,
installed in this order: the store textures of the eleventh launch (vicerpf), the map screen's layout and flow as
an LML `install.xml` package, the pause menu's labels as a ragetools `openrage-mod/1` package (`archive_patches`,
the rebuilt `global.zldbmt`), the two patch mods, and a tone added as a new sound
(`new_vicerpf_test_tone.wav`) to a sound pack. Control runs had the same loader and steps and no mod. `mod install`
took both packages as vicerpf mods, and the patch mods went on top of the LML package's whole file.

- Under VIctory both pairs (09:33 and 09:41, then 09:45 and 09:48) passed every picture check: selected icon
  0.0390 against 0.0014, the tile's yellow 0.1063 against 0.0002, the label 0.0606 against 0.0216 (the
  openrage-mod/1 package), two rows against none (the LML package's layout with both patches on it). The game read
  the changed `map_scripted_main.zmt` (flow and screens), `global.zldbmt` and the store's changed textures.
- The added sound was not shown to load: the game did not read its pack in any mod run. The first mod run had
  it in `hud.awc` of `core.resident.rpf`, which that run did not read at all (`mod reads --all`); the run
  was made again with it in `vehicle.speed.wind.awc` instead, which an earlier run read when unchanged, and
  the game read 229 other banks of `core.resident.rpf` but not that one. Why is not known yet.
- Under larp the pause menu never opened in two tries of the first control run: larp read the pad (13 XInput
  reads a press) and the game was in the world, drawn in the window's top-left corner. The larp half was stopped
  there, to be run again.
- or_loader.dll (ragetools' v0.2.0 release, its SHA-256 checked) in VIctory's mods folder beside
  vicerpf_mods.dll, with one mod of its own in the game folder's `mods` (made for the run and removed after),
  and vicerpf's mods without the labels package: the game started each time and vicerpf's loader logged
  or_loader beside it. In the first run (09:52) or_loader's mod held only the labels inside
  `american_final.rpf`, which or_loader does not serve (it serves files the game opens by path), so the label
  stayed English. Changed after that failure, with the reason: its mod also got `common:/data/version.txt`
  with the version marked `-orloader`, a file the game opens by path. In the next two runs (09:56, 09:58)
  or_loader served it (`SERVE common:/data/version.txt`, 337 bytes read) and vicerpf's checks passed (selected
  icon 0.0390, tile 0.1063, two rows, each against the control runs): both loaders' mods loaded.
- Results: `H:\GTA6\layers\results\vicerpf-v27-v12-<control or mod>-<n>-victory-20261217-*`,
  `vicerpf-v27-v7-mod-<n>-victory-20261217-*` (with `oml.log`), and the two larp runs
  `vicerpf-v27-v12-control-1-larp-20261217-100152` and `-100716`.

The thirteenth to fifteenth launches (2026-12-17, VIctory-NVIDIA's diagnostics build and larp, each run a fresh
start from a copy of the 2026-12-13 save, larp with `LARP_SAFE_MODE=0`, the mod loader built at vicerpf-modloader
771d501) checked a write in place, a text table added and one deleted, and a sound added to a bank. Control runs
had the same loader and steps and no mod.

- Labels written in place (17 pause menu texts as W strings of the same length, so `data.rpf` keeps its size
  and its signature): in all four runs (VIctory 12:28 and 14:31, larp 15:00 and 16:25) the loader logged
  `signature check left on`, the game read the changed `global.zldbmt`, and the map tab read WWW. The tab's
  label measured 0.0244 under VIctory and 0.0243 under larp, against 0.0216 for MAP in the control runs.
- A text table added (`vicerpf_test.zldbmt` in `american_final.rpf`, the same W labels, named in
  `textdatabases.zmt`; `global` not changed): in all four runs (VIctory 14:41 and 14:44, larp 16:13 and 16:20)
  the game read `textdatabases.zmt` and then the new table, and the map tab read WWW, the same measures as
  above. So the game took the label from the added table.
- A text table deleted (`global.zldbmt` taken out of `american_final.rpf`): under VIctory (12:46 and 14:46) the
  pause list kept its icons and lost its text (no bright pixels where the rows' text is, against 0.0377 in the
  control run), and the walk stopped there. Under larp the same held in three runs (18:00 here, and 18:03 and
  18:09 on a second PC with the same layer and save copies): no text against 0.0397 and 0.0290 in its controls.
- A sound added to a bank. A bank the audio metadata lists (`core.metadata.rpf/85428c98e5b4a8a6`) is loaded
  whole at the size the metadata gives. With its records changed to the new size, the game read the changed
  table and then hung while loading (12:31, stopped after 10 minutes); with them unchanged, it skipped the bank.
  So vicerpf refuses a size change to a listed bank. A streamed bank is not listed: `draw_bridge.awc` of
  `core.script.rpf`, with a tick added as a new sound, was read in all four runs (VIctory 15:52 and 15:55,
  larp 15:59 and 16:05), and every run walked the menus to the end. An earlier pair used `10a.awc` of
  `core.dispatch.dispatch_central.rpf`, which neither run read: the dispatch banks are picked per run. Whether
  the added sound plays was not checked: the game plays a sound only where its sound metadata names it.
- An extra archive named in the language change set (`data/lang/vicerpf_extra.rpf`) was not opened (12:43),
  while the changed change set was read: that change set most likely mounts only the archive of the language
  the game is set to.
- Changed after failures, with the reason. `state.py`, which reads the menu state from the window's picture,
  never saw larp's pause menu (the twelfth launch, and the fourteenth's larp control-1 and V5 run): larp draws
  the game inside a black border (2,917 x 1,641 in a 3,712 x 2,051 window), and the checks' boxes were placed
  on the whole window. Both scripts now crop to what the game drew. Two checks were added: the map tab's label
  width (WWW against MAP) and the pause rows' text.
- The twelfth launch's larp half (other tools' packages and the two patch mods, as above): in the fifteenth
  launch (16:43 and 16:50) and on the second PC (17:50 and 17:56) larp read the changed screens, flow and
  `global` and passed the same picture checks as VIctory: selected icon 0.0383 against 0.0000, the tile's yellow
  0.1056 to 0.1068 against 0.0002, the label 0.0595 to 0.0607 against 0.0206 to 0.0216, two rows against none.
  The first of those runs stopped before the Brief tab, so its tile and rows were not seen.
- From the 17th run on, larp opens a 1280 x 720 window (`LARP_RESOLUTION`), as the other launches do; before,
  it took its default size. The checks measure the drawn part, so they read the same at both sizes.
- Results: `H:\GTA6\layers\results\vicerpf-v27-v13-*`, `vicerpf-v27-v14-*`, `vicerpf-v27-v15-*` and
  `vicerpf-v27-v17-*`, and the second PC's `vicerpf-v27-h-*` (its `runner\results\rpf-v6v9-larp-0dca051`).

The sixteenth to twenty-sixth launches (2026-12-17 and 18, VIctory-NVIDIA's diagnostics build and larp, each run
a fresh start from a copy of the 2026-12-13 save, larp with `LARP_SAFE_MODE=0` and VIctory's save copied into its
data folder, so both start in the Keys facing the billboard `prefab_am_billboard_l_10a`) checked a model replaced
from glTF (V10) and map edits (V11). The check is the spawn picture: the grey steel of the billboard's frame above
and below its red sign, against control runs with no mod (VIctory 0.2671 above and 0.2944 below; larp 0.3871 and
0.4192 below).

- A model from glTF (the billboards l_10a, l_11a and l_12a exported, their mesh nodes scaled 1.5 in the .glb, back
  with the same triangles): the game read all three changed models in every run. The frame is drawn half as big
  again, so its catwalk sits above the sign. The steel above the sign under VIctory: 0.6542 and 0.6447 (19:30 and
  19:35). The steel below it: VIctory 0.1158 and 0.1293, larp 0.1717 and 0.1680 (23:55 and 03:59).
- Deleting an entity: the billboard deleted from its map file (`ky_40_hd_8_60_90`). The game then draws its
  low-detail version, which its `_lod` and `_slod` files place by an instance matrix, not by the entity's position:
  with only the positions moved away (22:49, 22:54) the frame was still there. With the matrices moved 500 m down
  too, the frame was gone. The steel below the sign: VIctory 0.0824 and 0.0484 (00:30, 00:35), larp 0.0337 and
  0.0510 (00:41, 03:52).
- Moving an entity: the billboard moved 8 m up in its own file. Under VIctory the frame shows above the sign
  (0.4785 and 0.4922, 02:39 and 03:04) and is gone below it (0.0978 and 0.0975). Under larp it is gone below the
  sign in both runs (0.1577 and 0.1541, 03:21 and 03:37). Above the sign, against the two delete runs (0.0926 and
  0.0611): 0.2545 in the second run, a pass, and 0.1744 in the first, a fail. That run's camera sat lower, and the
  top of the window cuts the raised catwalk (`shot-031-63s.png`). A move of 30 m up (19:18, 19:24) took the frame
  out of the picture altogether.
- Adding an entity: not drawn in these launches (the cause, found on 2026-12-19, is in the thirty-sixth to
  fifty-first launches below). Copies of the billboard were not drawn in a neighbouring file
  (`ky_40_hd_5_60_90`, 22:49 to 02:33, with and without its boxes grown), nor in `ky_40_hd_1_25_37`, whose boxes
  hold the view (03:11, 03:16, 03:30, 03:45), nor with a LOD distance of 200 of its own (04:27, 04:33). The game
  read the changed file every time. The game does take a map file that got smaller (23:40, a prop of the
  same file deleted along with a move).
- Changed after failures, with the reason. larp's spawn view fell between pictures taken every 10 s, so its runs
  take one every 2 s (`-ShotEvery 2`). The spawn picture is the first one before the menu walk, as a menu picture
  (red police lights) was taken for it once, and from 2026-12-18 only after the game is in the world (`world.txt`
  in each result folder): larp's loading screen also has a red sign and sky, and was taken once. The check
  `bblow` (the steel below the sign alone) was added after `bbup` failed under larp: larp's camera sees the bigger
  frame from another side, where the raised catwalk falls outside the box above the sign. Runs that stopped
  before the menu walk are read too. A copy into a file whose last entity has extensions is refused, so the copy
  tests used other files.
- Results: `H:\GTA6\layers\results\vicerpf-v27-v16-*` to `vicerpf-v27-v26-*`. The checks are
  `H:\GTA6\research-scratch\launch9\check.py` (bbup, bblow, bbgone).

A release check for 0.5.0 (2026-12-18, larp 05:08 and 05:16, `LARP_SAFE_MODE=0`) did the same as a player of 0.5.0
would: `vicerpf mod loader --yes` put vicerpf-modloader v0.2.0 into an empty mods folder from its own release
(SHA-256 `6e7fdf77...1c8a008f`, checked by vicerpf), and `mod install` took V10's billboards as a zip made by
`mod zip`. Both runs read all three changed models, and the steel below the billboard's sign was 0.2028 and 0.1201
against 0.3871 and 0.4192 with no mod. Logs in `H:\GTA6\layers\results\vicerpf-v27-v28-rel050-1-larp-20261218-050859`
and `vicerpf-v27-v28-rel050-2-larp-20261218-051636`.

A release check for 0.6.0 (2026-12-18, larp 14:34 and 15:00, `LARP_SAFE_MODE=0`) did the same with the 0.6.0 build:
`vicerpf mod loader --yes` put vicerpf-modloader v0.2.1 into an empty mods folder (SHA-256 `342c9e71...7485c58bb`,
checked by vicerpf), and `mod install` took V10's billboards zip. Both runs read all three changed models, and the steel
below the billboard's sign was 0.1576 and 0.1918 against 0.3871 and 0.4192 with no mod. The second run waited for
commit headroom: it stayed at 43.5 GiB after the first run, and the launch script asked for 44, so that run alone was
let start at 43 (`run.ps1 -MinCommit`; the game needs about 40, and other sessions' boots ran at 42 to 43 that hour).
Its menu walk stopped at the second tab, after the spawn picture this check reads. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v34-rel060-1-larp-20261218-143423` and `vicerpf-v27-v34-rel060-2-larp-20261218-150054`.

A release check for 0.7.0 (2026-12-19, larp 05:11 and 05:21, `LARP_SAFE_MODE=0`) did the same with the 0.7.0 build:
`vicerpf mod loader --yes` put vicerpf-modloader v0.2.2 into an empty mods folder (SHA-256 `2726fcc2...7b0229473`,
checked by vicerpf), and `mod install` took V10's billboards zip. Both runs read all three changed models, finished the
menu walk, and the steel below the billboard's sign was 0.1857 and 0.1953 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v35-rel070-1-larp-20261219-051137` and `vicerpf-v27-v35-rel070-2-larp-20261219-052106`.

A release check for 0.8.0 (2026-12-19, larp 20:14 and 20:21, `LARP_SAFE_MODE=0`, ViceHook 0.25.0) did the same with the
0.8.0 build: `vicerpf mod loader --yes` put vicerpf-modloader v0.2.2 into an empty mods folder (SHA-256 `2726fcc2...7b0229473`,
checked by vicerpf), and `mod install` took V10's billboards zip. Both runs read all three changed models, and the steel
below the billboard's sign was 0.1429 and 0.1288 against 0.3871 and 0.4192 with no mod. The first run's menu walk stopped
when ViceHook's pipe did not answer at 151 s, after the spawn picture this check reads. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v63-rel080-1-larp-20261219-201405` and `vicerpf-v27-v63-rel080-2-larp-20261219-202056`.

A release check for 0.8.1 (2026-12-20, larp 01:40 and 01:48, ViceHook 0.25.0) did the same with the 0.8.1 build:
`vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.2 into an empty mods folder (SHA-256 `2726fcc2...7b0229473`, the
file both runs used), and `mod install` took V10's billboards zip. Both runs read all three changed models, and the steel
below the billboard's sign was 0.1333 and 0.1524 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v64-rel081-1-larp-20261220-014042` and `vicerpf-v27-v64-rel081-2-larp-20261220-014831`.

A release check for 0.8.2 (2026-12-20, larp 02:32 and 02:40, ViceHook 0.25.0) did the same with the 0.8.2 build:
`vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.2 (SHA-256 `2726fcc2...7b0229473`, the file both runs used), and
`mod install` took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's sign
was 0.1423 and 0.1235 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v65-rel082-1-larp-20261220-023226` and `vicerpf-v27-v65-rel082-2-larp-20261220-024007`.

A release check for 0.8.3 (2026-12-20, larp 06:41 and 06:52, ViceHook 0.25.0) did the same with the 0.8.3 build (the
code of edfbad2): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.2 (SHA-256 `2726fcc2...7b0229473`, the file
both runs used), and `mod install` took V10's billboards zip. Both runs read all three changed models, and the steel
below the billboard's sign was 0.1292 and 0.1315 against 0.3871 and 0.4192 with no mod. A first try at 06:34 was cut
off 174 s in when the machine ran low on memory, and was run again. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v69-rel083-1-larp-20261220-064113` and `vicerpf-v27-v69-rel083-2-larp-20261220-065201`.

A release check for 0.8.4 (2026-12-20, larp 12:21 and 12:30, ViceHook 0.25.0) did the same with the 0.8.4 build (the
code of 5523ce2): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.2 (SHA-256 `2726fcc2...7b0229473`), and
`mod install` took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's
sign was 0.1552 and 0.1920 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v72-rel084-1-larp-20261220-122126` and `vicerpf-v27-v72-rel084-2-larp-20261220-123005`.

A release check for 0.8.5 (2026-12-20, larp 14:06 and 14:14, ViceHook 0.25.0) did the same with the 0.8.5 build (the
code of e889b9e): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.4 (SHA-256 `e4d6ed85...0d7bd7c5`), and
`mod install` took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's
sign was 0.1828 and 0.1896 against 0.3871 and 0.4192 with no mod. A first try at 13:59 was cut off when the session
running it restarted, and was run again from the start. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v75-rel085-1-larp-20261220-140638` and `vicerpf-v27-v75-rel085-2-larp-20261220-141421`.

A release check for 0.9.0 (2026-12-20, larp 20:31 and 20:38, ViceHook 0.25.0) did the same with the 0.9.0 build (the
code of d5253de): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.4 (SHA-256 `e4d6ed85...0d7bd7c5`), and
`mod install` took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's
sign was 0.2038 and 0.1561 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v76-rel090-1-larp-20261220-203120` and `vicerpf-v27-v76-rel090-2-larp-20261220-203850`.

A release check for 0.9.1 (2026-12-20, larp 21:15 and 21:22, ViceHook 0.25.0) did the same with the 0.9.1 build (the
code of 014b17a): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.4 (SHA-256 `e4d6ed85...0d7bd7c5`), and
`mod install` took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's
sign was 0.1148 and 0.1542 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v77-rel091-1-larp-20261220-211502` and `vicerpf-v27-v77-rel091-2-larp-20261220-212229`.

A release check for 0.9.2 (2026-12-20, larp 22:22 and 22:30, ViceHook 0.25.0) did the same with the 0.9.2 build (the
code of d12c9f8): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.4 (SHA-256 `e4d6ed85...0d7bd7c5`), and
`mod install` took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's
sign was 0.1367 and 0.1262 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v78-rel092-1-larp-20261220-222223` and `vicerpf-v27-v78-rel092-2-larp-20261220-223002`.

A release check for 0.9.3 (2026-12-20, larp 23:11 and 23:20, ViceHook 0.25.0) did the same with the 0.9.3 build (the
code of 22bb8aa): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.4 (SHA-256 `e4d6ed85...0d7bd7c5`), and
`mod install` took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's
sign was 0.1446 and 0.1467 against 0.3871 and 0.4192 with no mod. A first try at 23:02 read the three models too, but
the menu walk never reached the pause menu (five START presses, no state seen), so it took no pictures and the game
was stopped; it was run again, unchanged. Logs in `H:\GTA6\layers\results\vicerpf-v27-v79-rel093-2-larp-20261220-231143`
and `vicerpf-v27-v79-rel093-1-larp-20261220-232008` (the first try: `vicerpf-v27-v79-rel093-1-larp-20261220-230208`).

A release check for 0.9.4 (2026-12-20, larp 23:50 and 23:57, ViceHook 0.25.0) did the same with the 0.9.4 build (the
code of 21ad3d6): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.4 (SHA-256 `e4d6ed85...0d7bd7c5`), and
`mod install` took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's
sign was 0.1379 and 0.1632 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v80-rel094-1-larp-20261220-235008` and `vicerpf-v27-v80-rel094-2-larp-20261220-235720`.

A release check for 0.9.5 (2026-12-21, larp 09:51 and 09:59, ViceHook 0.25.0) did the same with the 0.9.5 build (the
code of ae4726f): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.4 (SHA-256 `e4d6ed85...`), and `mod install`
took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's sign was 0.1205
and 0.1454 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v82-rel095-1-larp-20261221-095149` and `vicerpf-v27-v82-rel095-2-larp-20261221-095913`.

A release check for 0.9.6 (2026-12-21, larp 10:49 and 10:57, ViceHook 0.25.0) did the same with the 0.9.6 build (the
code of 852b450, the icon): `vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.4 (SHA-256 `e4d6ed85...`), and
`mod install` took V10's billboards zip. Both runs read all three changed models, and the steel below the billboard's
sign was 0.1247 and 0.1675 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v83-rel096-1-larp-20261221-104913` and `vicerpf-v27-v83-rel096-2-larp-20261221-105708`.

A release check for 0.9.7 (2026-12-21, larp 16:31 and 16:39, ViceHook 0.25.0) did the same with the code of d0c1bff:
`vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.5 (SHA-256 `345c13d1...`), and `mod install` took V10's
billboards zip. Both runs read all three changed models with no exceptions, and the steel below the billboard's sign was
0.1988 and 0.1937 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v94-rel097-1-larp-20261221-163126` and `vicerpf-v27-v94-rel097-2-larp-20261221-163913`.

A release check for 0.9.8 (2026-12-21, larp 20:41 and 20:48, ViceHook 0.25.0) did the same with the code of 7fe1173:
`vicerpf mod loader --yes` fetched vicerpf-modloader v0.2.5 (SHA-256 `345c13d1...`), and `mod install` took V10's
billboards zip. Both runs read all three changed models with no exceptions, and the steel below the billboard's sign was
0.1412 and 0.1261 against 0.3871 and 0.4192 with no mod. Logs in
`H:\GTA6\layers\results\vicerpf-v27-v96-rel098-1-larp-20261221-204115` and `vicerpf-v27-v96-rel098-2-larp-20261221-204856`.

A release check for 0.9.9 (2026-12-22, larp 07:42 and 07:50, ViceHook 0.25.0 and vicerpf-modloader v0.2.5) did the same
with the code of 21e50ad: `mod install` took V10's billboards zip. Both runs read all three changed models with no
exceptions, and the steel below the billboard's sign was 0.1306 and 0.1221 against 0.3871 and 0.4192 with no mod. Before
the first launch, `mod install` refused a package with a path outside its folder. Logs in the runner's results
`v96r1-b43b749` and `v96r2-b43b749`.

A launch on 2026-12-20 (larp 13:44, V43) installed V10's three billboards as sized resource files (`VRES`) with each
block 4 KiB larger than the game's, from a zip. The game read all three and drew them: the steel below the sign was
0.1274 against 0.3871 with no mod. Logs in `H:\GTA6\layers\results\vicerpf-v27-v74-v43vres-larp-20261220-134419`.

A launch on 2026-12-20 (larp 12:06, run by the ViceHook tests) checked items copied into a PSIN table (V40). The mod copies
the Easter Egg (0xB77A8708) in both of story000's `catalog_sp.zmt` tables as 0xC00C2F64. Its catalog file was packed loose
by 0.8.3 at first, which put the copy's records 8 bytes past the last whole record of a block of 24-byte records. The
game steps through such a block one record at a time. So when the weapon wheel moved onto the copy (11:45), the game
read the copy's array reference with its capacity written over it, 0x2700100010, and stopped at the image's +0x1A87E61.
With the catalog packed by 5523ce2, which keeps every block a whole number of records, the copy was given after the
session started and the wheel moved onto it ("2 / 2"). The wheel showed "EASTER EGG", "IN HAND" and the egg's icon,
the next move went back to "1 / 2", and the game closed cleanly with no unhandled exception. Logs and the two
pictures are in `H:\GTA6\layers\results\live-boot-20261220-120642`.

The thirty-sixth to fifty-first launches (2026-12-19, larp with `LARP_SAFE_MODE=0`, one run each, the same save
and spawn picture) found why an added entity was not drawn, and drew one (V11).

- `_0xC8A7B90A` of an entity is not an ID: it is the name64 of its model, its bytes reversed. The billboard's is
  `2f7f4175c20531f1`, and name64 of `prefab_am_billboard_l_10a` is 0xF13105C275417F2F. The same bytes are in
  `ky_40_generic.ztyp` and in other files' billboards of that model. Map copy gave copies a new value there, so each
  copy named a model that does not exist.
- How it was found. 13:44: the billboard deleted (its LOD versions moved away as in the delete runs) and a copy added
  back at its place in its own file, `ky_40_hd_8_60_90`: not drawn (steel below the sign 0.0742). 15:09: the
  billboard kept in its own slot, with the copy's two new values and no extension: not drawn (0.0852), so adding
  an item was not the cause. 15:28: its own slot, its extension kept, only the two values new: not drawn
  (0.0459). The game read the changed files in every run.
- 16:21 (the fifty-first launch): the billboard deleted and a copy added back at its place with a new `ID` and its
  `_0xC8A7B90A` kept, built by vicerpf 25baedf: the frame is drawn. Steel below the sign 0.3566, against 0.0742
  and 0.0697 in two runs with it deleted (check `bbback`, line 0.2242 and 0.2197) and 0.3871 and 0.4192 with no mod.
  The game read all three changed files (`ky_40_hd_8_60_90`, `ky_40_lod_18_556_705`, `ky_40_slod1_23_1553_2197`).
- Changed after failures, with the reason. Nine runs (09:49 to 13:24) tried to look at copies placed beside the
  billboard with a script camera or with the player moved; the camera natives did not turn the camera, so those
  gave no answer and the check went back to the spawn picture. The 13:57 run took only black window pictures and
  was run again at 15:09. The check `bbback` was added: `bblow`'s measure, with a delete run as the control.
- Results: `H:\GTA6\layers\results\vicerpf-v27-v36-*` to `vicerpf-v27-v51-*` (but v50, a text table check). The
  checks are `H:\GTA6\research-scratch\launch9\check.py` (bblow, bbgone, bbback).

The fiftieth and fifty-second launches (2026-12-19, larp with `LARP_SAFE_MODE=0`, one run each) checked a text table
past 1 MiB (V34, issue #10): English `global` with all 36,888 labels in Arabic letters, 2.67 MiB of text, put in
with `mod install`.

- 15:35, the table with 5 string pages (the 3 it ships with and 2 new ones, as vicerpf wrote it then): the game
  read it and stopped 8 s in, an access violation reading the bytes of a text ("hy burst") as a pointer. Russian
  `global` ships with 4 pages; whether the game takes 4 where a table shipped 3 is not tried.
- 16:29, the same table repacked into its own 3 pages (1,048,576, 1,048,576 and 521,550 bytes): the game read it,
  reached the world and walked the menus. The tab labels show the font's box for each Arabic letter, which it does
  not have. The check `boxes`: the selected tab label's text pixels as a share of the box they span, 0.5000 to
  0.5417, against 0.3343 to 0.3681 with no mod (line 0.4681, two control runs).
- Changed after failures, with the reason. The map tab's label in the mod (0x63341436, "[AR] KHARITA") is not the
  one the tab shows (0x00CF48B7 and 0x8860E613, "Map"), so the `label` check had nothing to measure; `boxes` was
  added, and its line (the control's highest plus 0.1) was set after its first measure, which put the boxes at 0.50
  to 0.54 and the letters at 0.33 to 0.37.
- Results: `H:\GTA6\layers\results\vicerpf-v27-v50-v34-1-larp-20261219-153551` and
  `vicerpf-v27-v52-v34-2-larp-20261219-162949`; mod `H:\GTA6\research-scratch\v34\vr-v34-arabic`.

The sixty-second launch (2026-12-19, larp with `LARP_SAFE_MODE=0` and ViceHook 0.25.0, two runs) checked the loudness
records of replaced Opus sounds (V35, issue #14). Every line of Jason's ambient speech
(`story000.speech.player.rpf/jason_ai_main_*.awc`, 13,867 lines, all with tag 0xB2) was a steady 1,500 Hz tone of its
own length, and a plugin had him speak eight times through `PLAY_PED_AMBIENT_SPEECH_NATIVE`. A second plugin measured
the game's own sound where it leaves the game (its spatial audio objects), every half second.

- 19:50, the records vicerpf writes from the tones: each line played as the tone about 0.8 s after the call, for 1 to
  1.5 s at -20 to -30 dB (22 readings).
- 19:59, the same tones with every record set to -100 dB (a local build): the same, 23 readings at the same levels.
- So a replaced line plays at its own level, and does so even where its records say silence: for this speech the
  game does not use the records to decide whether a line is heard, and the rewrite neither helps nor hurts there.
  Scripted mission speech, the issue's case, was tried later by its reporter under Darner (issue #14,
  2026-12-20): the old peak list (0x36) cut the predicted syllables, and the old loudness records cut none.
- The speech request the native takes, as the game's scripts build it (`native.zscript` f_1bb42 sets the defaults,
  `discoverables.zscript` calls it for Jason): the native reads it from the pointer it is given plus 8; from there
  +08 the context hash, +0C the voice hash (joaat "jason"), +10 an i32 (1), +14 0xA7D938A5, +18 0, +1C 1, +20 2, +24
  the ped (16 bytes), +34 2, +38 2, +3C to +3F 1, 1, 1, 0, +40 1.
- Changed after failures, with the reason. Runs from 16:45 to 19:06 gave no answer: the pause menu's music pack and
  `hud.awc` turned out to have no loudness records; the launch kit's ViceHook (a 0.13.0 dev build) let pad presses
  go unread; another session's build starved one run; and a player speech bank picked from the reads was other
  people's speech. The check was then moved to Jason's own lines with a control run.
- Results: `H:\GTA6\layers\results\vicerpf-v27-v62-v35t1-new-larp-20261219-195036` and
  `vicerpf-v27-v62-v35t1-quiet-larp-20261219-195910`; mod `H:\GTA6\research-scratch\v35\vr-v35-jasontones`, the plugins in
  `H:\GTA6\research-scratch\v35\meter` and `v35\speech`.

The twenty-ninth to thirty-third launches (2026-12-18, larp with `LARP_SAFE_MODE=0`, one run each) played a clip
from glTF (V12). A ViceMenu Lua script (`H:\GTA6\research-scratch\launch9\v12lua\scripts\v12clip\main.lua`)
waits 15 s in the world, plays the female high-heel walk's `move` clip on the player through
PLAY_ENTITY_SCRIPTED_ANIM with the block ViceMenu's Animations page fills, and logs every 250 ms whether the clip
plays, its time and the left hand's place in the player's frame (bone tag joaat("skel_l_hand")). The changed clip
is the walk's glTF from `convert --clip` with the left upper arm turned about its own x, put back as
`<clip>.zcd.glb`.

- 07:04 (control, the stock clip): it played in all 80 samples.
- 07:09 (the arm turned 0.6 rad): the game read the changed clip and stopped at an assert as it loaded it. The
  clip had grown from 0x20000 to 0x46540 bytes, two memory blocks where the page map has a slot for one; the
  registers held 0x50046500. vicerpf now pads such a clip to a whole 64 KiB, as it does a grown map file.
- 07:14 (the same, padded to 0x50000): it played in all 81 samples, the game reading the changed clip.
- 07:22 and 07:27 (control and the arm turned 1.2 rad, 40 s each, the camera on the player's left): it played in
  all 161 and 160 samples. At the same clip time (within 0.004 of the clip), the left hand of the changed clip
  is 0.208 m from the control's (median of 126 pairs), where the control's own second loop is 0.046 m from its
  first (110 pairs).
- Not done: a picture check. The pictures of the same clip time differ too much between loops (the player
  hops and drifts as the game blends its own movement in, and phone messages come and go) for a colour test to
  tell the arm from the control.
- 07:37 and 07:42 (the thirty-first launch: the clip on a tourist ped spawned 4 m to the player's right, the
  camera 2.5 m off its left side): it played in all 161 and 160 samples, and at the same clip time the changed
  clip's left hand is 0.168 m from the control's (median of 105 pairs) against 0.068 m between the control's two
  loops (72 pairs). The pictures still don't make a check: the model spawns in a random outfit (a patterned shirt
  and trousers in one run, a white T-shirt and shorts in the other), so a colour test measures the clothes.
- 08:01 and 08:07 (the thirty-second launch: the clip on a ped of the player's own model, which has a fixed look):
  it played in all 161 and 161 samples, and the hand of the clip with the arm turned 1.2 rad is 0.140 m from the
  control's at the same clip time against 0.029 m loop to loop. The pictures are not apart: a turn about the upper
  arm's own x twists it along the bone, so its outline barely changes.
- 08:15 (the thirty-third launch: the arm swung 1.2 rad about its own z, against the 08:01 control): it played for
  13 s (53 samples) and the hand is 0.615 m from the control's at the same clip time; the arm shows behind the
  player's back in the pictures. Then larp's 30-second watchdog stopped the game (its main loop stood still, with a
  release build running beside it). The picture test still does not tell the arm from the control: the mean
  difference in the box around the ped (black borders cropped, the HUD corners left out, both changed after the
  first tries, as the windows came up at different sizes and the HUD changes) is 18.9 and 20.1 against 13.9 to
  20.9 between the control's two loops. Moving palm shadows on the ground outweigh one arm. Next: the game's own
  screen point of the hand and elbow logged with each sample, and the colour tested there.
- Results: `H:\GTA6\layers\results\vicerpf-v27-v29-*` to `vicerpf-v27-v33-*` (ViceHook.log has the samples).

The run of 2026-12-01 in detail: `common.rpf` rebuilt with one entry
changed (`data\version.txt`, `VERSION_NUMBER` 930.048.020 -> `930.048.020-vicerpf-mod`) and served by the
loader. The game mounted it and ran, and its memory then held its build string as
`Americas XboxSeriesX Master (LLVM) 930.048.020-vicerpf-mod` and a `Game Version Ext` of
`930.048.020-vicerpf-mod`: text that exists nowhere on disk except, compressed, in the rebuilt archive.
The loader has to switch off the game's archive signature check for this (a rebuilt archive cannot carry
a valid signature); it does so in memory only.

**Texture stores.** Many textures the game draws (the models' textures: vehicles, peds, buildings;
much of the UI) come from the texture stores beside the archives, `data/ttdb/**/*.ttpf` and
`pack/*/data/ttdb/**/*.ttpf`; a dictionary may hold a smaller copy. The map screen's filter icons are an example: `pausemenu_map.ztd` in
textures.rpf has `filter_story` at 64 x 64, `data/ttdb/ui/ttdb_ui.ttpf` at 128 x 128, and a repainted
dictionary copy stayed unpainted on screen in two launches. A mod changes a store's texture with
`<store>.ttpf/<texture>.png` (the store's path in the game folder; the texture by name or by 16 hex
digits, as `convert` names it), and `mod check`, `pack`, `install`, `uninstall`, `list` and `live` take
it as they take a dictionary's texture: the store is rebuilt whole, in the place it has in the game
folder, under the mods folder's `rpf` (`rpf\data\ttdb\ui\ttdb_ui.ttpf`, 845 MB, about 3 s), read back
after it is written, and removed by `uninstall`; two mods that change textures of one store both take
effect, the later one where they change the same texture, and `install` and `list` name the store. The
mod loader gives the game a file under `rpf` for the one at the same path below the game folder,
archives and stores alike (the whole path: `data\ttdb\ui\ttdb_ui.ttpf` and the store of that name in
`pack\core_restofworld` are different files). In the game: the sixth launch drew the map screen's
filter icons from a store rebuilt this way (above).

**Live edits.** `vicerpf mod live <game folder> <mod folder>` packs the mod for the loader, then watches
the folder: an edit that keeps an entry's size (a texture, a PSIN value, a raw file of the same length)
is written into the rebuilt archive the running game has open. A resource's virtual block has to keep its size too. Its
file may have its header or not: RSC8, as `cat --loose` and the window's RSC8 button write it, or VRES, as other tools
write it. That goes for a file that is there when `mod live` starts and for one you save later. Changed entries are stored in uncompressed
(codec 0) chunks for this where the entry has a chunk table (a resource after its 16 lead bytes), as they are for one without; an entry stored as one deflate stream cannot be edited live, and the loader opens rebuilt archives with
write sharing. The new bytes are in the file at once. The game showed them the next time it read the
entry for one dictionary, the pause menu's (it read it again when the menu was opened again); the map's
filter icons, read just after their edit, did not change, as the game draws them from a texture store
(above). Textures the game keeps
loaded were not tried. An edit that changes an entry's size (most text and sound edits) needs a restart, which
`mod live` says. So does collision that covers another area than before.
A store's texture is packed in stored chunks, so a picture of the texture's own size is written in
place. A picture of another size goes in when you start `mod live` again, but only if the store has a texture of that size.
`mod live` finds a save by the file's modified time, so it misses one by a program that puts the old time back. A whole
file and an edit of the same entry (`LANG` and `lang.json`) are written together, as `mod pack` does.
Each edit reads the archive's table of contents again from the file; when something else has rebuilt the
archive since (an install, the window's build) and the entry has moved, `mod live` stops and says so
rather than write. Into the mods folder's `rpf` (the default) the installed mods are packed together with
the live folder (it comes last in the load order; an installed copy of the same mod is left out
meanwhile, and an archive that only that copy changes is taken out; the game is sure to read its own from
its next start), an edit is written on top of the installed mods' edits of the same entry, and the archives are listed in `mods.json`.
An install, an uninstall or a redeploy meanwhile stops `mod live` with a line that says so: start it again.
When `mod live` is stopped with Ctrl+C it rebuilds them from the installed mods alone (killed otherwise, the
next `mod install`, `uninstall` or `redeploy` does, and `mod list` says so until then).
With a list from 0.9.9 or older only `redeploy` clears an archive that no installed mod uses. `install`, `uninstall`
and `order` leave it. If that rebuild fails,
the archives still hold the live folder's edits: fix what the error names, then run `mod redeploy`. A file
saved while `mod live` still packs is written right after. One that another program holds is tried again until
it can be read. A file of your own where `mod live` writes an archive is kept as
`<archive>.kept`. `mod live` says its full path, and the file gets its own name back when `mod live` stops, unless an
installed mod goes into that archive. If it is killed while it puts its archives in place, the next `mod` command puts your
file back, or leaves it as `<archive>.kept` and says so. If it is killed later, your file stays `<archive>.kept`: run
`mod redeploy`, then give it its old name back. The same goes for `--out` to a folder named `rpf` that has
vicerpf's list or the loader beside it, or that already holds files, also with no mod installed. In any other `--out`
folder the archives are replaced and nothing is kept, so use another folder name to write the same folder again and again. A file of your own that you put in place of an archive `mod live` wrote stays, or is
kept the same way when a mod goes into that archive. vicerpf tells it apart by its size, so one of exactly the same size
counts as `mod live`'s. A raw file that is the entry itself (`x.xml` of the
game's own `x.xml`) is edited live like any other.

**Mod packages.** A mod is a folder laid out as for `mod pack` (loose files and converted forms) with a
manifest, `vicerpf-mod.json` (name, version, author, description, the game version it is for, its
files, and optionally `order`: the place in the load order it asks for, 1 being the first), which
`mod init` writes (`--order N` for the place, and `--version`, `--author` and `--description` for the rest):

```
vicerpf extract common.rpf -p data/version.txt -o mymod   # a mod folder: the files it changes, as laid out in the package
vicerpf mod init    mymod --name my-mod --game H:\GTA6\GTA6.Xbox.v1.0.2.1
vicerpf mod check   H:\GTA6\GTA6.Xbox.v1.0.2.1 mymod     # every problem, nothing written
vicerpf mod install H:\GTA6\GTA6.Xbox.v1.0.2.1 mymod     # into VIctory's mods folder (--layer, --mods)
vicerpf mod install H:\GTA6\GTA6.Xbox.v1.0.2.1 mymod.zip # the same from a zip
vicerpf mod list    --game H:\GTA6\GTA6.Xbox.v1.0.2.1    # load order; entries changed by more than one
vicerpf mod order   H:\GTA6\GTA6.Xbox.v1.0.2.1 my-mod 1  # 1 = first, lowest priority
vicerpf mod uninstall H:\GTA6\GTA6.Xbox.v1.0.2.1 my-mod
vicerpf mod redeploy  H:\GTA6\GTA6.Xbox.v1.0.2.1         # after a game update
```

A manifest can name other mods. `requires` lists mods that have to be installed first. `conflicts` lists mods
that can't be installed with this one, and it counts both ways. `load_after` and `load_before` set its place
next to those mods when both are installed:

```json
{ "name": "my-mod", "version": "1.2", "files": ["data.rpf/data/lang/american_final.rpf/global.json"],
  "requires": ["base-fixes"], "conflicts": ["other-labels"], "load_after": ["base-fixes"] }
```

An install that would break one of these is refused, and the message names both mods ("my-mod and
other-labels conflict"). A new mod goes after the mods it loads after, even when its `order` asks for an
earlier place. `mod uninstall` won't remove a mod another one requires, and `mod order` won't move a mod to
the wrong side of one it names.

`vicerpf mod zip <mod folder>` writes the folder as one zip, `<name>-<version>.zip`, with the manifest at its
top, to share it. `mod install` takes that zip.

Next to ragetools' or_loader.dll: both loaders can sit in one mods folder, and both take the game's file
opens. or_loader serves the mods in the game's own `mods` folder through the game's file functions, so where
one of them changes an entry an installed mod changes too, the game reads or_loader's. `mod list --game` and
every install name those entries (`clash: ... the game reads <mod>'s`), and the mod loader's log says when
or_loader.dll is beside it. A mod there that vicerpf can't read gets a warning with the reason, because its clashes
are not known.

`mod install` also takes other tools' packages, as a folder or a zip, and `mod check` checks one (a zip too) as the
mod install makes of it:

- ragetools' `openrage-mod/1` (`mod.json`): `data/<device>/<path>` goes to `<device>.rpf/<path>`, `files/<path>`
  to that path, and `archive_patches` (the older form's `files`) by archive and row. Its `requires`,
  `conflicts`, `load_after` and `load_before` carry over. Streamed assets (`stream/`) are left out with a
  warning, because they name no archive.
- LML's `install.xml`: each `FileReplacement` puts its `FilePath` at its `GamePath` (`data.rpf/data/x.meta`).
- forge9's `mod.toml`: each `[[replace]]` and `[[patch]]` names an entry of `target_archive` by index (`5/3`). They
  count in the order they have in the file. A `file` replaces the entry, and a warning names what was above it and is
  not used. The text, xml and bytes ops of a `[[patch]]` become a `.patch.json` (Patches, below) guarded by
  `base_sha256`. The ops of several `[[patch]]`es for one entry are all used, in the package's order. When their
  `base_sha256` differ, only the first is checked, and a warning says so.
- Keystone's `mod.json` and HorizonMods' `pack.json` are refused, with the reason. Keystone packages carry
  plugins for a framework, which ViceHook's installer installs. HorizonMods packs write only under
  `<game>\horizon`, never into the game's archives.

An `openrage-mod/1` or LML package that gives no name gets its folder's name. In a zip with no top folder it gets the
zip's file name, without the ` (1)` or `(1)` that a browser adds to a second download. That is one
or two digits: `mod (2025).zip` keeps its year. A forge9 package with no name is refused.
The installed mod's manifest says what the name was made from: `"named_after": {"zip": "mod"}`, or `folder`. Such a package only
replaces a mod that was named after the same. If another mod has the name, it is installed as `mod-zip` or
`mod-folder`, and a note says so. Mods that an older vicerpf named have no `named_after`, so they count as another mod:
installing such a package again adds a second copy. Uninstall the old one, which has the folder's name or
`vicerpf-zip-` and a number.

Every install that replaces a mod says which one, with its old version and author and the new version.

`mod install` also takes a `.zip`, under any file name, and so does **Install a mod...** in the window. The mod folder in it is the one with `vicerpf-mod.json`: at
the zip's top, in `data\` (a ViceHook package, with `vicemod.json` at the top) or in a folder further down. When a zip
has one `vicerpf-mod.json`, that is the mod, whatever is beside it. With two or more in folders further down, the zip
is refused and the message names them. Another tool's package at the zip's top, or in its one top folder, is the mod
even with a `vicerpf-mod.json` further down in it. Anywhere else it counts only when there is no `vicerpf-mod.json`,
and two of them are refused too. A Keystone or HorizonMods package next to one that vicerpf can
install is skipped. A mod in a plain folder is found the same way as in a zip. The search goes through 20,000 files
and folders, 32 folders deep. When there are more, the zip is refused, because another mod could be in the rest.

The zip is unpacked into a new temporary folder, installed from there, and the copy is removed. An entry whose path
leaves the folder, that is a link, or that has a name Windows can't hold (`What is this?.txt`, `aux.txt`,
`Notes 12:30.txt`) refuses the whole zip before anything is installed, and the message names the entry.

`mod check` finds the mod like `mod install` does, and has an error for a manifest, a file name or a link that
`mod install` refuses, in a folder, a zip or another tool's package. With `--json` it is in `errors` too. A mod
for another game version is only a warning in `mod check`, so it still exits 0. When the mod is in a folder below the
one you gave, a warning says which.

The manifest can be saved as UTF-8, with or without a byte order mark, or as UTF-16. Anything else you give it (a
`.rar`, a web page, a download that stopped early, a mod for ViceHook) is refused with one line that says what it is
and what to do.

VIctory's mods folder is `mods` in the folder `VICTORY_HOME` names when that is set (VIctory's own
rule, for its data on another drive), else `%LOCALAPPDATA%\victory\mods`. Every `mod` command takes it.
The window uses the launcher picked in it instead (see [Desktop app](#desktop-app)). `--mods` goes first, then `--layer`.
 `--layer` takes another layer's, by the rules ViceHook's installer uses: `larp`
`%LOCALAPPDATA%\larp\mods`, `darner` `DARNER_HOME\mods` else `%LOCALAPPDATA%\darner\mods`, `vodka`
`LARP_MODS_DIR` (VODKA's other folder is beside `vodka.exe`: give it with `--mods`. `vicerpf gui --layer vodka` also uses the VODKA folder you picked in the window earlier). `--mods` names any folder. The load order is kept there, in `vicerpf\mods.json`: a new
mod goes to the place its manifest asks for, else last; an upgrade keeps its place; `mod order` moves it.
The files of a mod are the ones its manifest lists (a file in the folder it does not list is left out, and
`check`, `pack` and `install` say so); a file in no folder named as an archive or texture store of the
game (a readme.txt or Thumbs.db at the top of the folder) is left out with a warning by `mod init`,
`check`, `pack` and `install` alike (`mod init` also leaves out Thumbs.db, desktop.ini and .DS_Store
anywhere), and a mod none of whose files goes into one is refused. A manifest's files are relative paths
of plain names (none ending in a dot or a space, which Windows would take for another), and a mod's name
is one Windows keeps apart from every other (no trailing dot or space, no device name such as `CON`, not
an installed name in other letter case). Paths that differ only in letter case (`COMMON.RPF/...`,
`common.rpf/...`) are one archive and one entry, as they are for the game.
`check`, `pack`, `install` and `mod live` stop on a file name that not every system can use, such as
`notes: v2.txt` or `aux.txt`, and name the file.
`pack` and `mod live` refuse an `--out` that goes through a link inside the mod folder: choose a folder
outside the mod.

An install is all or nothing: the mod's files are copied in beside its package, every archive is built
beside its place (`.partial`) and read back, and only when all are built are they put in place, each
archive they replace kept aside (`.old`) until the mod is listed; when any step fails, what was done is
undone and the mods folder is as it was. `mod uninstall`, `order` and `redeploy` work the same way (an
uninstall whose rebuild of the other mods fails changes nothing). `mods.json` names a change before it
starts and is written beside and renamed; a command that was stopped half way is undone by the next `mod`
command (`mod list` too), which says so and removes what it left (`.partial` and `.old` files, packages
the list does not name). One command at a time changes a mods folder (a lock on `vicerpf\lock`): another
waits up to a second, then says so and stops, and `mod list` then only reads.

Every change rebuilds the archives it touches (those of the mod installed, upgraded, removed or moved),
each from all installed mods' files for it, in load order, into the folder the loader reads, and deletes
the ones no longer needed; the other rebuilt archives stay as they are (installing a texture mod does not
write a 28 GB audio.rpf again). `mod redeploy` rebuilds them all, as does any change after a game update,
after `mod live` wrote into them, or when one is missing. Converted forms merge: two mods that change
different labels of a table, different textures of a dictionary or different sounds of an AWC both take
effect; where two change the same thing, or replace the same raw file, the later one wins, and `install`
and `list` name the entries more than one mod changes. When one entry gets both a whole-file replacement
and converted edits (png, json, xml, opus, wav), the mod order decides: converted edits from a later mod are
applied on top of the raw file; a raw file from a later mod replaces the entry and the earlier edits are
dropped. The conflict report says which. Two `.xml` files for one entry are an error, and so are two
`.opus` or `.wav` files for one sound in one mod's folder (an old and a new `NNN_hash` name of one stream) and a
whole file for an archive together with files that go inside it. Uninstalling the last mod leaves nothing behind.

Windows does not let vicerpf delete an archive that the game has open. The archive then stays, and the game still reads
it. The command warns you and names the file, and `mod list` names it until it is gone. Close the game and run
`mod redeploy`, or make any other change with `mod install`, `uninstall` or `order`. Each of them deletes it, but only
if it is still the same file: vicerpf keeps its size and write time in `mods.json`. If you put a file of your own there,
vicerpf leaves it alone, says so once and forgets about it.

If a mod goes into an archive and a file of your own is already there, vicerpf renames your file first, to `a.rpf.kept`,
or `a.rpf.kept-2` if that name is taken. The game does not read it under that name. The command warns you once with the
full path. Your file does not come back by itself: uninstall the mods that go into that archive, then rename it back.
If the change fails, your file gets its own name back. If it is stopped halfway, the next `mod` command on that mods folder does
that: `install`, `uninstall`, `order`, `redeploy`, `list` or `live`. After a stopped change, run `mod list` before you put
files in the mods folder. If you replace an archive that your mods use, vicerpf cannot tell, and the next change that
touches it writes over your file.

An archive that 0.9.9 or older left has no size and write time in the list. Only `mod redeploy`, or turning Live off,
deletes that one, so move the file out first if it is your own. The same goes if you go back to 0.9.8 or 0.9.9 for a change, because they drop them.

`mod check` reports unknown entries, converted files that would not go back (image size, unknown
labels, channels), raw files of another kind than the entry (PSIN, AWC, archive, text table), raw files
that do not read as the entry's format (a file for a nested archive has to open as an archive whose table
of contents passes `verify`'s checks, in the archives nested in it too; a file for a PSIN file, a text
table, a texture dictionary, a model or a sound has to read as one), PSO resources, clips, texture dictionaries and models with a part that lies across
two of the game's memory blocks (docs/FORMAT.md, "Memory map of a resource"; the game stops at one), resources
whose physical block would change, every refusal of the writer (it runs the writer's checks on each
archive the mod touches, nested ones included, without copying them; a file cut short is one line), a
converted form of another kind than the entry's (it names the form the entry takes) and, with `--mods`,
a missing mod loader in that folder (without it the game stops on the first rebuilt archive).
`diff --mods` writes the installed mods an update touches into the `--changelog` file too, each with what
to do (`mod check`, then `mod redeploy`).

**Patches.** Two mods that each give a whole `.xml` for one entry can't both win. A patch file changes part of
an entry instead, so two mods can each add to one list. Name it after the entry with `.patch.json`
(`data.rpf/data/ui/ui_content.rpf/map_scripted/screens/map_scripted_main.zmt.patch.json`). Patches apply in
load order, on top of what the mods before did:

```json
{
  "sha256": "26e54b41625b6f256d5c1b98c2096ad108a4c26bf2b0b81170977ed79b7a35f4",
  "patches": [
    { "xpath": "//Item[Name='SP_Index']/Children", "add": "<Item type=\"rage__fwuiGrid\">...</Item>" },
    { "xpath": "//Item[Name='TXT_Label']/Text", "set": "PROG_WEAPONS" }
  ]
}
```

- `xpath` works on the XML `convert` writes for PSIN files, PSO resources and RBF0 files, and on the game's
  own XML files. `add` puts the XML in each element found, last. `replace` puts it in their place, `remove`
  takes them out, and `set` changes their text or, for a path that ends in `/@name`, an attribute. A PSO
  array's `n` follows the items in it.
- The XPath is a subset: `/a/b`, `//b`, `*`, and on a step `[2]`, `[last()]`, `[@k]`, `[@k='v']`, `[k]` (has
  that child), `[k='v']` (that child's text) and `[text()='v']`. A name or value can be written as `convert`
  shows it with names, or with the hash it has without them (`_0x1234ABCD`).
- `{"offset": 64, "find": "01 00", "replace": "02 00"}` changes bytes of the entry, the same number of them, and
  `{"find": "...", "replace": "..."}` changes text that is in a text entry exactly once (or `count` times).
  `set` also takes `expect`: the value or text it has to find there first, in quotes even when it is a number.
- `sha256` is the entry's, as the patch was made against it. When the entry differs (after a game update, or
  under another mod's whole file), the install is refused and says both hashes. A byte or text patch needs
  it, and the refusal for a missing one gives this game's hash to copy. A path that finds nothing is
  refused too.

- A patch may still give the hex an earlier build showed for a value that is text now. A patch file that does that and
  also takes an item out of a list (`delete="1"`) or puts one in at its place (`new="1"`) is refused when a later path goes
  through that list, as it could hit the wrong item. It is also refused when that can't be ruled out: a later path with
  `//`, with a test in `[ ]` that is not a number, or to an element that holds the list. Write that value as text.
- In a value that points at text, `set` with 16 hex digits sets the reference and not a text. A null one is shown with
  `hex="1"`, which `set` keeps, so use `replace` with the whole element to give it a text.

Example: a car mod adds its own line to the list of car files in `vehiclecontent.zmt`. Name the patch after that
entry, with `.patch.json` on the end. In the list, write the path to the car file without its `.zmt`:

```json
{
  "patches": [
    { "xpath": "/*/_0xBDA5F9F5", "add": "<Item>vrcar1/vehicleinfo</Item>" }
  ]
}
```

A second car mod does the same with its own path. `mod install` puts both lines in the list, after the game's own.
Remove one mod and the other's line stays. A list changed like this has not been tried in the game yet.

**What the game read.** `vicerpf mod reads <game folder>` reads the mod loader's log in the mods folder
after the game ran. It lists, for each rebuilt archive, how many entries the game read and which of them
mods changed. `--dstorage <file>` adds VIctory's DirectStorage request log (`--set
VICTORY_DSTORAGE_LOG=<file>`). For a rebuilt texture store, it says which textures mods added or replaced
were read, at which bytes, by name when a mod's file names them:

```
data/ttdb/ui/ttdb_ui.ttpf: 203 reads, 192 textures read, 4 of them changed by mods
  changed (added), read: vr_added_tile (03b3d899f5b51445) at 0x325f9200..0x325f9b00, 1 requests: 0x325f9200+0x864
  changed (replaced), read: filter_story (101c585e0968ce4a) at 0x325f8a00..0x325f8d00, 5 requests: ...
```

## Verify

`vicerpf verify <store>.ttpf` checks a texture store's tables as the game reads them (docs/FORMAT.md,
"Texture stores") and that every texture vicerpf reads starts and ends on a chunk; all 57 stores of the
package pass, as did the stores `mod pack` wrote in testing. With `--data` or `--deep` it also reads every one
of those textures, so a damaged chunk is reported.

`vicerpf verify <archive or folder>` reports, one line each: archives that do not open, signatures (TOC
chunk 6) that do not verify under the executable's RSA key (the game's own check: docs/FORMAT.md,
"Signature"; an archive vicerpf wrote cannot pass it, so for an archive whose table is in the clear this
is a note, printed and counted apart from the problems), entries outside their
archive or overlapping another, entries whose type says they are an archive but that don't start as one,
resources the game could not place in memory (it replays how the game
fills a resource's memory blocks from its chunks: docs/FORMAT.md, "Memory map of a resource"), named
entries whose joaat column disagrees, with `--data` entries that do not decode to their size (zlib's
Adler-32 covers compressed contents), and with `--deep` also entries of a kind vicerpf reads that do not
read as it (text tables, PSIN files and PSO resources, RBF0 files, a texture dictionary's header and
texture table, an AWC file's header and pages, a model's header), each with the reason `convert` would
give, and PSO resources, clips, texture dictionaries and models with a part that lies across two of the game's memory blocks. `--deep` takes about three and a half times as long as `--data` (table below), so it is not part
of `--data`; `mod check` and `mod pack` read every entry they write that way. It exits with 1 if there is a problem; notes alone leave it at 0,
so the exit status tells a rebuilt archive that is in order from one that is not. The whole 1.0.2.1 package (1,255,039
entries) checks in 1.7 s without `--data` and has no problem; an archive written by vicerpf 0.2.1
or older with a changed resource is reported (`the game cannot place this resource`), which is the form
that stopped the game.

**The game's stops met in testing.** Every time the game stopped while rebuilt archives were tried
(launches of 2026-12-01 to 2026-12-02 under VIctory; `image+` is an offset in the game's executable as
VIctory maps it), its cause where it is known, and what reports it now (this build's output on the files
kept from those runs):

| When | What the game did | Cause | What reports it |
|---|---|---|---|
| 2026-12-01 13:29 | stopped in System Init, one second in, on an assertion (`int3` at image+0x1CE6E13) | a rebuilt `common.rpf` opened with the game's archive signature check on: the loader of that run did not yet switch it off (its log has no `archive signature check off` line) | `mod check <game> <mod> --mods <folder>`: `warning: the mod loader (vicerpf_mods.dll) is not in <folder>: without it the game stops on a rebuilt archive (its signature no longer matches)`; `verify` of the rebuilt archive: `note: signature does not match (TOC in the clear: an archive vicerpf wrote, which the game loads only with the mod loader's signature switch)` |
| 2026-12-02 08:24 and 08:44 | stopped in the texture dictionary's place function: its pointer fix-up stopped on a field read 16 bytes too far in, and VIctory logged `dstorage: request failed: zlib` (docs/FORMAT.md, Memory map of a resource) | resources written by vicerpf 0.2.1 or older, which stored them as files: the game reads a resource's chunks from 16 bytes into the entry | `verify` of such an archive: `the game cannot place this resource: its chunks start 0 bytes into the entry, and the game reads them from 16`, `1 problems`, exit 1; the same archive written by this build: `0 problems, 1 notes` (the signature note), exit 0 |
| 2026-12-01 13:00 and 13:03 | two assertions (`int3` at image+0x4DCBC9D) | not known: VIctory's logs of that day are no longer kept, and no file of that hour says what the game had loaded | nothing: no check claims to catch it |

The launches after these (the third, fourth and fifth, on archives rebuilt by this writer) logged no
exception and no failed request.

## Performance

On the whole Xbox Series 1.0.2.1 package (22 archives, 4,373 with the nested ones, 1,255,039 entries;
209 GB), Windows 11, NVMe drive, files in the OS cache:

| Command | Time |
|---|---|
| `verify` (every table, signature and entry location) | 1.7 s |
| `verify --data` (decode every entry) | 2 min 28 s, 0 problems |
| `verify --deep` (decode every entry and read those vicerpf reads) | 8 min 58 s, 0 problems |
| `find` without an index / with one | 1.7 s / 0.7 s |
| `index` | 2.4 s |
| `extract common.rpf` (418 entries) | 0.6 s |
| `names build` (reads every entry up to 32 MB) | 7 min 32 s |
| `refs build` (every entry up to 64 MB: 59.8 million references, an 853 MB index) | 2 min 47 s |
| `refs picador` (168 entries that mention it) | 0.7 s |
| `refs` of a model's path (picador.zft: what it uses, and its shaders' 22 textures) | 0.9 s |
| `search build` (every entry up to 64 MB but models and collision: a 1,074 MB index) | 1 min 24 s |
| `search picador` (329 entries) | 0.4 s |

Archive files are memory-mapped once and read in parallel (rayon).

## Installers and updates

Besides the zips, `packaging/` makes an installer for each system: `vicerpf.nsi` (an NSIS setup for Windows that
installs for you alone, without admin rights, into `%LOCALAPPDATA%\Programs\vicerpf`, puts it on your PATH and in
Apps & features, and whose uninstaller takes all of that back out), `deb.sh` (a .deb, `/usr/bin/vicerpf`),
`appimage.sh` (an AppImage) and `dmg.sh` (a .dmg to copy vicerpf out of). The `installers` workflow builds each one
on a fresh GitHub runner, installs it, runs `vicerpf --version`, removes it and checks it is gone.

`vicerpf update` asks GitHub whether a newer release is out. Nothing does that unless you run it. When there is
one, it says so with a link to what changed, and asks before it downloads the release's archive for your computer,
checked against the release's SHA256SUMS, into the current folder (`--out` elsewhere, `--yes` without asking). It
never replaces the program that is running: you unpack the archive where the old one was.

## Testing

`cargo test --release --workspace --exclude vicerpf-py` runs without game files: hashes, chunk formats, the
cipher (tables built from standard AES-256 for a made-up key, checked against the `aes` crate),
archives written from nothing and read back, and 20,000 damaged tables that must fail cleanly.
`fuzz/` holds a cargo-fuzz target for the table parser (`cargo +nightly fuzz run toc`). With
`VICERPF_GAME_DIR` set, tests also read the real package (`-- --ignored` decodes a sample of every
archive). The ignored tests also repack 4,041 entries of every storage form from their own contents and
check that each comes out with the game's table format, chunk sizes, lead bytes and location words, and
that every chunk descriptor of the 22 archives re-encodes exactly
(`the_games_entries_come_out_as_they_went_in`); and they serialize every table of the package with no
change and with one entry replaced, comparing every array and block of the 1,926 archives that have
array columns (`the_games_arrays_come_out_as_they_went_in`).

Every texture of the package converts as `convert` writes it. `every_store_texture_converts` (run in parts with
`VICERPF_STORES=<part of a path>`) takes the 57 texture stores: 356,415 PNG and 699 DDS, 1 not read (a store array
laid out in a way vicerpf does not know), none failed. `every_dictionary_texture_converts` (`VICERPF_ARCHIVES=` for
parts) takes the 2,612 dictionaries of 4,373 archives: 6,557 PNG and 173 DDS, 8 volumes not read, none failed.
Both as of 2026-12-17.

## Limits

- Tested on Xbox Series 1.0.2.1, and PS5 01.002.001 for reading: archives (`ls`, `cat`, `extract`, `verify`;
  give the PS5's `eboot.bin` with `--exe`) and textures (`convert`, dictionaries and stores). No address in the
  executable is fixed (keys, tables and IVs are found by their shape), so later builds should open too. PS5
  dictionary textures in 64 KiB tiles (tile mode 9) are untried, vicerpf does not write PS5 texture stores, and
  mods for PS5 are not tried.
- Platforms: what may differ on PC or PS5 (the executable's name and container, how its keys are found, the
  extension letter, texture tiling and format codes, and the texture stores' magic, tile modes and level
  counts) is kept in one place (`vicerpf_core::platform`): a second platform is one more value there, and
  tests with a made-up one show that the value is what is read (an executable of another container, a store
  of another magic, its letter, extensions and keys). They do not decode, lay out or write a texture of that
  platform: the store's chunk layout and the texture code are Xbox's, so a platform that lays those out
  otherwise needs code beside its value. Xbox Series and PS5 are filled in; no PC file has been seen. An executable or archive of another
  platform is refused with what was found; docs/FORMAT.md "Platforms" says what the Xbox executable shows
  of the others.
- The game accepts written archives only with its signature check off (the mod loader does this).
- Only zlib and stored chunks; other codecs (if any turn up) are reported, not decoded.
- Writing refuses: an archive with a table column vicerpf does not know (none in 1.0.2.1: the array
  columns of 1,926 archives, the map metadata archives' among them, are carried; docs/FORMAT.md,
  "Array columns"; a rebuilt map metadata archive loaded in the sixth launch); a replacement of a resource that has a physical block
  with contents of another length (unless it is a resource file with its header, RSC8 or `VRES`) or one that is not a nonzero multiple of 16 bytes; an added entry of a type whose entries in that archive are all
  resources, unless it is an RSC8 or `VRES` file; an RSC8 or `VRES` file for an entry that is stored as an ordinary
  file; a file over 64 KiB under a format-4 table; a replacement of a raw deflate entry that does not
  deflate smaller. `mod check` shows these before anything is written.
- An edited text table is padded to a multiple of 64 KiB and must stay under 32 MiB.
- Texture stores: textures of one slice only (arrays, cube maps and volumes convert out, but are not
  replaced), replaced by PNG or DDS of their own size, or of a size the store has a texture of (above);
  replacing a pixel texture in 64 KiB tiles, read since 0.5.0, is not tested yet; a store must stay
  under 4 GiB (the game reads its offsets in 32 bits), hold at most 65,535 textures and keep a virtual
  space under 8 GiB; `mod check` reports these. Its replaced chunks are zlib, not BCPack, which
  vicerpf cannot encode; the game's request builder takes zlib chunks for any texture (918,223 of the
  package's 1,026,833 chunks are zlib); a store written by vicerpf was drawn in the sixth launch.
- PSIN and PSO resources: values change, references do not (a reference to a text is shown as the text, and that
  can change to any length); items can be added to an array or a
  map, anywhere in it (a map file's entities: copy the last `<Item>`, edit it, set `n`), but not in a
  PSIN file of the older form. An item is taken out when its `<Item>` gets `delete="1"` (not the root, nor
  anything inside an item the same XML adds: both are refused with the line). When the same XML adds an item, one of its
  shape has to stay in the array to copy. Two arrays that share their items need the same ones deleted in both.
  Where they share only some, nothing can be deleted from them. An item is also refused when something else that the
  XML shows points at it or at one after it (a reference shown as hex is not checked). The later
  items move down in place and the count goes down, so the entry keeps its size (a value that points at
  items by their number is not renumbered; a map file's high-detail entities are pointed at only from
  their low-detail parents in other files). An empty array gets none. A new item copies what the item
  it copies points at (its structs, arrays, maps and hash maps). New pairs for a hash map go in as `<Item new="1" key="...">`, but not in an item that is itself new. An array
  shown as hex stays shared. An item put in before the end moves the later ones, so a value that
  points at them by index (a parent index) must be renumbered by hand; an item marked `new="1"` goes
  in at its place, others at the end. An
  added entity was drawn in the sixth launch (one of a building, under a low-detail parent, was not
  seen). Also
  some member types show as hex (in the older PSIN form also the vectors the game gives no type).
  Text tables gain labels only up to 7/8 of their map.
- RBF0: the binary text of the 30 float arrays (an element with a `content` attribute) is shown as
  hex, its element type is not read; a comment token and an element with words other than 0 after its
  name are refused (none in the game's files).
- Models convert out only (no glTF back to a drawable). A ped's parts are joined to
  the ped's skeleton only with `--join` and `--skeleton`, which you name; of the bones a part holds
  itself only the face rig is hung on the ped's bones (on the head), not garment bones. A joined
  ped's colours are stand-ins: clothes come out in their texture set's base colour, not in the
  colours the game composes for them, and skin in one of the tones a kit lists, by file order where
  the part's normal map does not pick one, so head, hands and feet can differ. A head that no kit
  lists and whose shaders name no texture (the player's, a cutscene head that names none of its
  own) and a child's skin stay plain.
- `verify` does not check the per-entry trailer digest (column 0xB6F5BDB2C66DA2E9, MurmurHash3 of the
  stored bytes, see Columns in FORMAT.md), and the game does not check it either: its column hash is nowhere in the executable, and the game used
  a rebuilt entry that has no digest (the writer leaves it out for new contents). The signature covers it.
