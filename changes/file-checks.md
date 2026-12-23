- `mod pack` writes each archive under a temporary name of its own, `<name>.<number>.partial`, so two commands can build into one
  folder at the same time. If a command was killed, that file is safe to delete.
- `vicerpf mcp --out` finds out whether the folder is in the game folder by the folder itself, not by how its path is written.
  `extract`, `convert` and `patch` ask that for each file too, so `--out` can be a folder the game folder is in.
