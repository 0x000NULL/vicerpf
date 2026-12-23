- `mod pack` writes each archive under a temporary name of its own, `<name>.<number>.partial`, so two commands can build into one
  folder at the same time. If a command was killed, that file is safe to delete.
