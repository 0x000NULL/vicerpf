# vicerpf

A read-only, OpenIV-style command line tool for the RPF9 archives of GTA VI (Xbox Series 1.0.2.1).
It decrypts the archive tables and file data, decompresses them, and walks nested archives.

The keys and cipher tables come from your own `game_scarlett_master.exe` when the tool runs (found
above the archive, or `--exe`). Nothing from the game is in this repository.

## Use

```
vicerpf info  common.rpf
vicerpf ls    levels.rpf -r -l              # -r: inside nested archives, -l: sizes and storage
vicerpf cat   appdata0.rpf/3a83f72986f72d09 > file.pso
vicerpf cat   --raw appdata0.rpf/3a83f72986f72d09   # stored bytes, undecoded
vicerpf extract data.rpf -o out -r          # -r: nested archives' contents instead of the .rpf files
vicerpf extract common.rpf -p "*.xml"
vicerpf find  H:\GTA6\GTA6.Xbox.v1.0.2.1 "*0123*"
```

Archives store 64-bit name hashes, not names: entries are shown as 16 hex digits. Extracted files
get an extension from their contents (`xml`, `pso`, `rpf`, `sgd`, `rbf`, else `bin`). A path names
an archive on disk, then entries by hash through nested archives:
`levels.rpf/1c42ab0123456789.rpf/9f3e0123456789ab`.

`ls -l` columns: size, stored size, offset, storage (`E` encrypted, `Zn` n compressed chunks), type
hash, path.

## Limits

- One build: Xbox Series 1.0.2.1 (fixed table addresses, checked at start).
- Read-only: no replacing or rebuilding archives.
- Names are hashes; no name list yet.
- Only zlib and stored chunks; other codecs (if any turn up) are reported, not decoded.
- Integrity digests and signatures are not checked.

## Build and test

```
cargo build --release
cargo test --release                                     # unit tests
set VICERPF_GAME_DIR=H:\GTA6\GTA6.Xbox.v1.0.2.1 && cargo test --release   # + the real appdata0.rpf
```

The format is in [docs/FORMAT.md](docs/FORMAT.md). `tools/rpfdump` is the one-run VIctory mod that
dumped the decrypted tables used to confirm it.
