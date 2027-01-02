# vicerpf-core

The library under [vicerpf](https://github.com/0x000NULL/vicerpf). It opens, decrypts, decodes, names, verifies
and rebuilds the RPF9 archives of GTA VI (Xbox Series). It reads the keys and cipher tables from your
own `game_scarlett_master.exe` at run time. Nothing from the game is in this crate.

```rust
use vicerpf_core::{exe::Exe, rpf::Archive};
let exe = Exe::load("game_scarlett_master.exe".as_ref())?;
let a = Archive::open(&exe, "common.rpf".as_ref())?;
for e in &a.entries {
    let bytes = a.read(&exe, e)?;
}
```

Its features, all on by default: `names` (the name lists), `verify` (signature and placement checks),
`plugin` (conversions by other programs) and `parallel` (rebuilt entries packed on every core). With
`default-features = false` it still reads archives and writes changed copies, without rayon, sha2,
num-bigint and serde_json. Leave `parallel` on if you write big entries: a zlib chunk of 14.9 MB took 65 seconds
without it and 12.4 with it.

The format is in [docs/FORMAT.md](https://github.com/0x000NULL/vicerpf/blob/main/docs/FORMAT.md). MIT.
