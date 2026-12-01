# vicerpf

An OpenIV-style command line tool for the RPF9 archives of GTA VI (Xbox Series 1.0.2.1). It decrypts
the archive tables and file data, decompresses them, walks nested archives, and shows entries by name.

The keys and cipher tables come from your own `game_scarlett_master.exe` when the tool runs (found
above the archive, or `--exe`). Nothing from the game is in this repository.

## Use

```
vicerpf names build H:\GTA6\GTA6.Xbox.v1.0.2.1     # once: collect names from your copy (about 15 min)
vicerpf names stats H:\GTA6\GTA6.Xbox.v1.0.2.1     # how many entries of each archive have a name

vicerpf info  common.rpf
vicerpf ls    levels.rpf -r -l              # -r: inside nested archives, -l: sizes and storage
vicerpf cat   common.rpf/data/version.txt
vicerpf cat   --raw appdata0.rpf/3a83f72986f72d09   # stored bytes, undecoded; unnamed entries by hash
vicerpf extract data.rpf -o out -r          # -r: nested archives' contents instead of the .rpf files
vicerpf extract common.rpf -p "*.meta"
vicerpf find  H:\GTA6\GTA6.Xbox.v1.0.2.1 "*picador*"
vicerpf verify H:\GTA6\GTA6.Xbox.v1.0.2.1        # signatures, layout, names; --data decodes everything
```

A path names an archive on disk, then entries inside it, through nested archives:
`levels.rpf/levels/americas/vehicles/vehicles_cars_sedan.rpf/stanierg2_roofext_taxi_cv_01.zft`.
Extracted entries go to their own paths under the output folder.

### Names

The archives store two hashes of each name (MurmurHash3 and joaat), not the name. `names build` reads
the executable, the package's loose files and every entry's contents for strings that hash to an entry,
then tries names that differ from known ones only in their numbers (`navmesh[12][40]`, `tw2_17`). The
list goes to `names.txt` in your local app data folder (`--names` or `VICERPF_NAMES` to choose); it is
built from your copy and never shipped. Entries without a name show as 16 hex digits plus their type's
extension.

Name lists from other projects can be merged in: `names build <dir> --add list.txt` keeps every string
in the file that names an entry (any layout: one per line, `name<TAB>note`, `0xHASH name`).
`--no-scan` skips reading the archives' contents. `names stats` also counts named entries whose joaat
column disagrees with the name, which should stay 0.

`ls -l` columns: size, stored size, offset, storage (`E` encrypted, `Zn` n compressed chunks), joaat
column, trailer digest, path.

### Verify

`vicerpf verify <archive or folder>` reports, one line each: archives that do not open, signatures (TOC
chunk 6) that do not decode as PKCS#1 v1.5 SHA-256 under the executable's RSA key, entries outside their
archive or overlapping another, named entries whose joaat column disagrees, and with `--data` entries
that do not decode to their size (zlib's Adler-32 covers compressed contents). It exits with 1 if any.
The whole 1.0.2.1 package checks in about 30 s without `--data`.

## Limits

- Tested on one build, Xbox Series 1.0.2.1. No address in the executable is fixed (keys, tables and IVs
  are found by their shape), so later Xbox builds should open too; the PS5 build is not supported.
- Read-only: no replacing or rebuilding archives.
- Only zlib and stored chunks; other codecs (if any turn up) are reported, not decoded.
- `verify` checks that each signature decodes under the executable's RSA key, not yet what it signs, and
  does not check the per-entry trailer digest (its hash function is not identified).

## Build and test

```
cargo build --release
cargo test --release                                     # unit tests
set VICERPF_GAME_DIR=H:\GTA6\GTA6.Xbox.v1.0.2.1 && cargo test --release   # + the real appdata0.rpf
```

The format is in [docs/FORMAT.md](docs/FORMAT.md). `tools/rpfdump` is the one-run VIctory mod that
dumped the decrypted tables used to confirm it.
