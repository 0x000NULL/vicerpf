# Roadmap

This is where vicerpf is going, in rough order. There are no dates. A release ships when its parts pass the
tests, and anything that changes the game's files has to load in the game first. The release notes say what each
release has and what was checked in the game.

## Now (0.4)

- Opens every GTA VI archive and the archives inside them, with names and the game's own folder tree.
- Extracts, searches, compares builds and mounts archives as a read-only drive.
- Replaces textures, a whole menu language from a PO file, and menu layouts, then rebuilds and installs the mod
  from a folder or a zip. In texture stores a texture can change size; in texture dictionaries it keeps its size.
  The [mod loader](https://github.com/0x000NULL/vicerpf-modloader) lets the game open the rebuilt archives.
- Comes as a window, a command-line tool, a Rust crate, a Python module and an MCP server.

## 0.5

- A native app replaces today's window. It starts without a console, and shows the whole map and sound
  waveforms.
- Sounds from WAV, Ogg, FLAC and MP3, and new sounds added to a sound pack.
- Patch mods that add to the game's lists, so two mods can change the same list.
- Reads other tools' mod packages, so their mods install too.
- Deletes and renames entries.
- Map editing: move, add and delete things in the world, and export the map. Views of collision, navmesh,
  lights, water and the height map.
- The first part of vicerpf's own name list, built only from the game files and published under MIT.

## The app after 0.5

- Installing mods from inside the app, and extracting or converting whole folders at once.
- Viewers for vehicles and outfits, and a before and after for a replaced texture.
- Plugins can add their own preview panes.
- Last: animation and video, and releases for all six targets, with a signed Windows app and winget and Scoop.

## Names, open for everyone

- More of the name list, still only from the game files and checked against the game's own hashes, so any tool
  can use it.

## Bigger edits

- The mod loader on every layer that runs here: VIctory-NVIDIA, darner, larp, foxhound and VODKA.
- Add entries to any archive, and make new archives.
- Replace models from glTF: geometry, UVs, materials and bones.

## Later

- Animation import from glTF.

## Not planned

- Shipping game files or keys. vicerpf reads the keys from your own copy of the game when it runs.

## Asking for something

Open an [issue](https://github.com/0x000NULL/vicerpf/issues). The order above changes when people need something
sooner.
