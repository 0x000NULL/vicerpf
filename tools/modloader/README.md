# vicerpf_mods

A VIctory mod that makes GTA VI open rebuilt archives in place of its own, so mods need no change to the
game install.

1. Lay out the files to change like the package (nested archives included):
   `mymod\common.rpf\data\version.txt`, `mymod\data.rpf\data\credits\credits.rpf\scroll_final\writing.zmt`.
2. `vicerpf mod pack H:\GTA6\GTA6.Xbox.v1.0.2.1 mymod -o %LOCALAPPDATA%\victory\mods\rpf`
   rebuilds each archive those files go into, once, with all of them.
3. Copy `vicerpf_mods.dll` into `%LOCALAPPDATA%\victory\mods`.

When the game opens an archive for reading whose path ends like one under `mods\rpf`
(`...\common.rpf` and `mods\rpf\common.rpf`), it gets the rebuilt one. `mods\vicerpf_mods.log` lists
the rebuilt archives found, the hooks, every `.rpf` the game opens (the first 400) and each redirect.

How: VIctory maps the title image (seen with `LdrRegisterDllNotification`), resolves its imports, then
calls its entry point. VIctory's copy has its entry point and import directory cleared, so the loader
reads both from the original `.exe` named on the process command line (read from the PEB: the title's
`GetCommandLineW` is VIctory's and returns the title's own). A hook on the entry point runs once the
imports are bound and hooks the `CreateFileW` and `CreateFile2` the title imports: VIctory's own,
through which its DirectStorage `OpenFile` goes too.

Status: checked with a stand-in title image (`test\`: the harness opens `game\common.rpf` through a DLL
named `victory-image-test.dll` and reads the rebuilt copy; pass the stand-in copied to `orig.exe` as a
second argument to check the original-exe path too). Two runs with the game installed no hooks (fixed
since: the cleared entry point, then the command line) and are no proof either way. Whether the game
accepts a rebuilt archive (its table of contents in the clear, its old signature) is still open.

Build (Visual Studio 2022, CMake 3.21+):

```
cmake -S . -B build -A x64
cmake --build build --config Release
build\Release\harness.exe build\Release     # PASS: common.rpf read MOD, other.rpf read OTHER
```
