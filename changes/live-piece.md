- `mod live` takes a resource file with its header (VRES or RSC8), as `vicerpf extract` and other tools write it. Before,
  the header went into the archive with it, or the save was refused as another size. A save that changes the size of the
  resource's virtual block is refused too, because only a restart can take it.
