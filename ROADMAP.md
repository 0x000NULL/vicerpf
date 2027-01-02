# Roadmap

This is where vicerpf is going, in rough order. There are no dates. A release ships when its tests
pass and a test build has run in the game. The release notes say what each release has and what was checked in the
game. The docs say what hasn't been tried there yet.

## Now

- Opens every GTA VI archive and the archives inside them, with names and the game's own folder tree. It extracts,
  searches, compares builds and mounts archives as a read-only drive.
- Puts back textures, texts, sounds, menus, models, clips, data files and map files, adds, deletes and renames
  entries, and builds a mod from them. [Limits](docs/wiki/limits.md) says what doesn't come back.
- Installs mods from the window, also ragetools', LML and forge9 packages. The
  [mod loader](https://github.com/0x000NULL/vicerpf-modloader) lets the game open them.
- Turns cars, bikes, trucks, boats, aircraft, guns, peds, props and some maps from GTA V mods into GTA VI ones.
- Comes as a window, a command-line tool, a Rust crate, a Python module and an MCP server.

## Next

- The [mod loader](https://github.com/0x000NULL/vicerpf-modloader) in launchers it doesn't know yet. It tries each way to
  open a modded file, checks it and keeps the one that works. A short list in the log says what works and what doesn't.
  Stand-in launchers that act in odd ways go into the tests, and each new launcher gets a short real try before we call
  it supported. A launcher that loads no mods needs the ViceHook loader, and a new game build can still break things in
  every launcher.
- Converted GTA V mods that look right: lamps, hinges and the colours of small parts. The known issues in
  the [release notes](https://github.com/0x000NULL/vicerpf/releases) have the list.
- Whole custom maps. Your own ground and walls from a `.glb`, so a new place is solid, and then one command that packs
  it. You can't make solid ground from your own model yet.
- More of the GTA V maps people download. Most are still refused.
- GTA V guns with the muzzle flash, the silencer and the sights at the new gun's own places.
- Small installs for weapon values, languages and clothes. A small mod then doesn't rebuild an archive of several GB.
- Mods with choices. One mod brings a few versions, like calm or hard police, and you pick one in the menu.
- Custom shaders that a mod brings itself.

## Later

- A before and after for a replaced texture.
- winget and Scoop.
- More names, only from the game files and checked against the game's own hashes, so any tool can use them.

## Not planned

- Shipping game files or keys. vicerpf reads the keys from your own copy of the game when it runs.

## Asking for something

Open an [issue](https://github.com/0x000NULL/vicerpf/issues). The order above changes when people need something
sooner.
