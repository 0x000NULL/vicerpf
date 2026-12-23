- `mod pack` writes each archive under a temporary name of its own, `<name>.<number>.partial`, so two commands can build into one
  folder at the same time. If a command was killed, that file is safe to delete.
- `vicerpf mcp --out` finds out whether the folder is in the game folder by the folder itself, not by how its path is written.
  `extract`, `convert` and `patch` ask that for each file too, so `--out` can be a folder the game folder is in.
- `mod pack --loose` puts new files into a mods folder in the game folder, whatever that folder is called.
- `mod live` keeps a file of your own in place of an archive that only the installed copy of the mod changes. It is called
  `<archive>.kept`.
- A file that vicerpf kept for you stays on its list while its folder is away, for example on a drive that is not connected.
  The message names it.
- `mod live` calls the game's own archive under a second name in the mods folder a link, and says to remove it.
- When undoing a change stops on a file in use, the message says to close the game, and the exit code is 3.
- `replace`, `add`, `delete`, `rename`, `repack` and the MCP `patch` refuse the archive they read as `-o` under any name of it,
  such as a hard link or a path through a share.
- An archive that is being replaced is kept as `<name>.vicerpf-<number>.old` until the new one is in place. If a command was
  stopped there, the next one that writes to that folder puts it back and says so. A file of your own called `<name>.old` stays.
- `repack --only` refuses a folder that holds no files, and names it.
- `mod init` in a folder that has a manifest changes only the files and the game version in it, and keeps every other field.
  `--name`, `--version` and the like no longer change a field that is there: it warns, and you edit the file. The window writes
  what you typed and keeps the rest. A manifest that cannot be read is refused.
- **Changed for scripts:** `extract` and `convert` leave a file that is there with other contents as it is, name it, write the
  rest and exit 1. `--overwrite` writes over it. The same contents again is no error. `tui` has the flag too, and the MCP
  `extract` and `convert` have `overwrite`.
- **Changed for scripts:** `replace`, `delete`, `rename`, `add` and `repack` stop with exit 1 when a file is there at `-o`, and
  leave it as it is. `--overwrite` writes over it. The MCP `patch` does the same and has `overwrite`.
- An output file that is read-only is an error on Linux and macOS too, as on Windows, and stays as it is.
- `diff --changelog` refuses to write over one of the two archives. `replace` and `add` refuse an `-o` that is the file they put in.
