- If you put your own archive in the mods folder and a mod goes into that same one, vicerpf now keeps yours as
  `a.rpf.kept` and tells you the full path. Before this, the mod's archive replaced it without a word. `mod live` still
  writes over it. If it is killed halfway, the next `mod` command puts your archive back or keeps it as `a.rpf.kept`.
- If that change fails, your archive gets its own name back. If it is stopped halfway, the next `mod install`, `uninstall`,
  `order`, `redeploy`, `list` or `live` does that. After a stopped change, run `mod list` before you put files in the
  mods folder.
