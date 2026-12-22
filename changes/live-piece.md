- `mod live` takes a resource file with its header (VRES or RSC8), as `vicerpf extract` and other tools write it. Before,
  the header went into the archive with it, or the save was refused as another size. A save that changes the size of the
  resource's virtual block is refused too, because only a restart can take it.
- `mod live` keeps a whole file and an edit of the same entry together, however each path spells the entry (`LANG` and
  `lang.json`, or its hash). Before, a save of one of them could write the entry without the other.
- `mod pack` gives a new file named by its hash (`<16 hex digits>.ztyp`) the 32-bit hash another entry of that hash has
  in the archive, as `vicerpf repack` does. Before, it had none, so the game could miss it.
- `vicerpf tui` opened on one archive or on a folder below the game folder extracts with that folder in front
  (`out/pack/story000/...`), as `vicerpf extract` does. Before, `mod pack` did not know where the files belong.
