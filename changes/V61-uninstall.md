- Uninstalling a mod while the game is open no longer leaves its archive there for good. The next install, uninstall, move
  or redeploy deletes it. Before this, only a redeploy did, and the game kept reading the removed mod.
- The window now says when an archive could not be deleted, names it, and says to close the game and redeploy. Before this,
  it only said the mod was uninstalled.
- `mod list` names archives left from a removed mod and says how to clear them. With `--json` that is one more line,
  `{"leftovers": [...], "note": ...}`.
- Uninstalling the last mod while another program has `mods.json` open now waits up to three seconds for it, then fails and
  says so. Before this, it said the mod was uninstalled and the mod came back.
