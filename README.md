# vicerpf: OpenIV-style tool for GTA VI RPF9 archives

[![Latest release](https://img.shields.io/github/v/release/0x000NULL/vicerpf?label=release)](https://github.com/0x000NULL/vicerpf/releases/latest) [![GitHub downloads](https://img.shields.io/github/downloads/0x000NULL/vicerpf/total?label=GitHub%20downloads)](https://github.com/0x000NULL/vicerpf/releases) [![License: MIT](https://img.shields.io/github/license/0x000NULL/vicerpf)](LICENSE)

![vicerpf](assets/social-preview.png)

Project page, release mirror and the RPF9 format write-up: **[projects.ethanaldrich.net/vicerpf](https://projects.ethanaldrich.net/vicerpf/)**

GTA VI archive mods for the vicerpf modloader: **[gta6mods.sh](https://gta6mods.sh)**

[中文说明](README.zh-CN.md)

**Also for GTA VI**, by the same author:

- [ViceHook](https://github.com/0x000NULL/vicehook): a script hook, .asi plugin loader and ViceMenu mod menu (trainer) for GTA VI story mode on Xbox Series under any Xbox compatibility layer. [Project page](https://projects.ethanaldrich.net/vicehook/)
- [GTA VI save editor](https://projects.ethanaldrich.net/gta6-save-editor/): edit GTA VI story saves in your browser, nothing to install ([source](https://github.com/0x000NULL/gta6-save-editor), MIT).
- Formats, decoded: [RPF9 archives](https://projects.ethanaldrich.net/vicerpf/FORMAT.txt.html) (also [docs/FORMAT.md](docs/FORMAT.md) and the write-up [Reverse-engineering GTA VI's RPF9 archive format](https://ethanaldrich.org/blog/rpf9-format)), [NATIVES.txt](https://projects.ethanaldrich.net/vicehook/NATIVES.txt.html) (GTA VI's natives and script VM), [save files](https://projects.ethanaldrich.net/gta6-save-editor/FORMAT.txt.html)

An OpenIV-style tool for the RPF9 archives of GTA VI (Xbox Series 1.0.2.1): a desktop window and a command line
program to extract, search, mount, convert and repack game files. It decrypts the archive tables and file data, decompresses them, walks nested
archives, shows entries by name, and writes changed copies of archives.

The keys and cipher tables come from your own `game_scarlett_master.exe` when the tool runs (found
above the archive, or `--exe`). Nothing from the game is in this repository.

## First mod in 5 minutes

For GTA VI for Xbox Series (1.0.2.1) under any Xbox compatibility layer (VIctory, darner, larp and their forks), on
Windows.

1. Download `vicerpf-<version>-windows-x64.zip` from the
   [releases](https://github.com/0x000NULL/vicerpf/releases) and unpack it anywhere.
2. Double-click `vicerpf.exe`. When asked, choose the game folder (the one that holds
   `game_scarlett_master.exe`); it is remembered. The first start also builds the name list, once
   (several minutes), so entries show by name.
3. In the window, click **Changes**. If it warns that the mod loader is missing, click **Copy the mod
   loader here**: without `vicerpf_mods.dll` in the mods folder the game stops on a rebuilt archive.
4. Type `pausemenu_textures` in the search box and open the texture dictionary. Click a texture's
   **PNG** to save it.
5. Paint the PNG (keep its size) and drop it on the texture's picture. **Changes** now counts 1.
6. Name the mod in the Changes panel and click **Build and install**. It goes into VIctory's mods
   folder (`%LOCALAPPDATA%\victory\mods`); for another layer start vicerpf with `--layer larp`, `darner` or
   `vodka`, or give `--mods`.
7. Start the game under your layer as usual and open the pause menu: the icons of its first page come
   from this dictionary, so a painted one shows there.

To undo it, click **Uninstall** beside the mod in the Changes panel. Texts (a table's labels), sounds
and other entries are replaced the same way: [Desktop app](docs/REFERENCE.md#desktop-app) and
[Mods](docs/REFERENCE.md#mods) say what each takes.

## Use

```
vicerpf names build H:\GTA6\GTA6.Xbox.v1.0.2.1     # once: collect names from your copy (about 8 min)
vicerpf names stats H:\GTA6\GTA6.Xbox.v1.0.2.1     # how many entries of each archive have a name
vicerpf names stats H:\GTA6\GTA6.Xbox.v1.0.2.1 --unnamed   # archives and entry types by unnamed entries

vicerpf info  common.rpf
vicerpf ls    levels.rpf -r -l              # -r: inside nested archives, -l: sizes and storage
vicerpf cat   common.rpf/data/version.txt
vicerpf cat   --raw appdata0.rpf/092df78629f7833a   # stored bytes, undecoded; unnamed entries by hash
vicerpf extract data.rpf -o out -r          # -r: nested archives' contents instead of the .rpf files
vicerpf extract common.rpf -p "*.meta"
vicerpf find  H:\GTA6\GTA6.Xbox.v1.0.2.1 "*picador*"
vicerpf verify H:\GTA6\GTA6.Xbox.v1.0.2.1        # signatures, layout, names; --data decodes everything, --deep reads it
```

A path names an archive on disk, then entries inside it, through nested archives:
`levels.rpf/levels/americas/vehicles/vehicles_cars_sedan.rpf/stanierg2_roofext_taxi_cv_01.zft`.
The archive is the shortest leading part of the path that is a file, so any form the system takes
works (a drive, a folder relative to here, `/home/...`, `\\server\share\...`, `\\?\H:\...`).
Extracted entries go to their own paths under the output folder.


Everything else is in [docs/REFERENCE.md](docs/REFERENCE.md): [Names](docs/REFERENCE.md#names), [Browse](docs/REFERENCE.md#browse), [In the browser](docs/REFERENCE.md#in-the-browser), [Desktop app](docs/REFERENCE.md#desktop-app), [Convert](docs/REFERENCE.md#convert), [Plugins](docs/REFERENCE.md#plugins), [Mount](docs/REFERENCE.md#mount), [Search and compare](docs/REFERENCE.md#search-and-compare), [Scripting and AI agents](docs/REFERENCE.md#scripting-and-ai-agents), [Writing](docs/REFERENCE.md#writing), [Mods](docs/REFERENCE.md#mods), [Verify](docs/REFERENCE.md#verify), [Performance](docs/REFERENCE.md#performance), [Testing](docs/REFERENCE.md#testing), [Limits](docs/REFERENCE.md#limits).

Limits in short: tested on one build, Xbox Series 1.0.2.1 (not PS5); the game takes rebuilt archives only
through the mod loader, which turns its signature check off; models convert out only. The whole list is in
[Limits](docs/REFERENCE.md#limits).

## Library and Python

`core/` is the `vicerpf-core` crate: everything above except the command line (open, decode, name,
verify, rebuild), for other tools to build on instead of carving streams out of archives.

```rust
use vicerpf_core::{exe::Exe, rpf::Archive};
let exe = Exe::load("game_scarlett_master.exe".as_ref())?;
let a = Archive::open(&exe, "common.rpf".as_ref())?;
let bytes = a.read(&exe, &a.entries[0])?;
```

`py/` is a Python module over it (build with `maturin build --release -m py/Cargo.toml`, or take the
wheel from a release):

```python
import vicerpf
a = vicerpf.Archive(r"H:\GTA6\GTA6.Xbox.v1.0.2.1\common.rpf")
for e in a.entries():                      # name, hash, type, size, stored, encrypted, archive
    print(e["name"], e["size"])
text = a.read("data/version.txt")          # bytes
credits = vicerpf.Archive(r"...\data.rpf").open("data/credits/credits.rpf")
```

## Build

```
cargo build --release
```

The format is in [docs/FORMAT.md](docs/FORMAT.md), with every entry type, the game address of its
handler, and the formats `convert` reads. `tools/rpfdump` is the one-run VIctory mod that
dumped the decrypted tables used to confirm it.
