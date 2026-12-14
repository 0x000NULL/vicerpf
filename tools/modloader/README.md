# vicerpf_mods

A mod for every Xbox layer (VIctory and its forks such as foxhound, darner, larp and its forks such as VODKA,
GIMZZY's and Nerr) that makes GTA VI open rebuilt archives in place of its own, so mods need no change to the
game install. Which layers it was run under, and when: ViceHook's
[docs/COMPAT.md](https://github.com/0x000NULL/vicehook/blob/main/docs/COMPAT.md).

1. Lay out the files to change like the package (nested archives included):
   `mymod\common.rpf\data\version.txt`, `mymod\data.rpf\data\credits\credits.rpf\scroll_final\writing.zmt`.
2. `vicerpf mod pack H:\GTA6\GTA6.Xbox.v1.0.2.1 mymod -o %LOCALAPPDATA%\victory\mods\rpf`
   rebuilds each archive those files go into, once, with all of them.
3. Copy `vicerpf_mods.dll` into `%LOCALAPPDATA%\victory\mods`.
   With the DLL beside `vicerpf.exe`, `vicerpf mod loader` does it, and so does the button **Copy the mod
   loader here** in the Changes panel of the window (it shows while the loader is missing).

The release workflow builds it (`cmake -S tools/modloader -B <dir> -A x64`, then `cmake --build <dir>
--config Release`) and packs it beside `vicerpf.exe` in the Windows x64 zip (from 0.3.0 on).
MinHook's license is in `THIRD_PARTY_NOTICES.md`.

The log also records every read of a rebuilt archive made through `ReadFile` (its offset and length, the
first 200,000): `vicerpf mod reads <game folder>` turns them into the entries the game read, and names the
ones mods changed. It does not see DirectStorage reads: VIctory serves those with `NtReadFile` on handles
it reopens, and resources are read that way. To log them, run the game with
`victory play ... --set VICTORY_DSTORAGE_LOG=<file>`: it records every request (file, offset, source size,
destination size, options, result). A zlib request must end inside its source bytes and fit the
destination.

When the game opens a file for reading whose path below the game folder is a file's under `mods\rpf`
(`G:\common.rpf` and `mods\rpf\common.rpf`; `G:\.\data\ttdb\ui\ttdb_ui.ttpf` and
`mods\rpf\data\ttdb\ui\ttdb_ui.ttpf`), it gets the rebuilt one: archives, and the texture stores `mod pack`
rebuilds. VIctory gives the title the game folder as a drive, so the path after the drive is compared
whole: the store of the same name in `pack\core_restofworld\data\ttdb\ui` is another file and is not
redirected (a path without a drive is taken as relative to the game folder). The game opens a store
twice, both through `CreateFileW`: its DirectStorage file, and a plain handle that reads the header and
chunk table and is closed. `mods\vicerpf_mods.log` lists the rebuilt files found, the hooks, every
`.rpf` and `.ttpf` the game opens (the first 400) and each redirect. The rebuilt files are listed once,
when the loader is loaded: when one of them does not open later (removed or locked by an uninstall or a
rebuild while the game runs), the game is given its own file and the log says so (`... did not open
(error 2): the game's own G:\common.rpf is opened`).

How: VIctory maps the title image (seen with `LdrRegisterDllNotification`), resolves its imports, then
calls its entry point. VIctory's copy has its entry point and import directory cleared, so the loader
reads both from the original `.exe` named on the process command line (read from the PEB: the title's
`GetCommandLineW` is VIctory's and returns the title's own). A hook on the entry point runs once the
imports are bound and hooks the `CreateFileW` and `CreateFile2` the title imports: VIctory's own,
through which its DirectStorage `OpenFile` goes too. (The command line is split by hand: shell32's
`CommandLineToArgvW` returns nothing during a DLL load notification.)

darner and larp (and the forks of each) do the same: they map a copy of the title with its entry point and
import directory cleared, as `darner-image-*.dll` and `larp-image-*.dll`, load the mods first, bind the
original import slots and call the entry point themselves; larp's DirectStorage `OpenFile` calls its own
`CreateFileW`, the one the title imports. A layer that renames the copy is still found: the loader also
knows the title by its CodeView record, `game_<platform>_master.pdb`. On a PC build, where the title is the
process's own exe and is bound before any mod loads, it hooks at once (not tried: no PC build exists).

The archive signature: mounting an archive checks chunk 6 unless bit 0 of the mounting device's flags is
set (`mov al,[rdx+8]; test al,1; sete dl; jmp <open>`, 0x1408EC200 in Xbox 1.0.2.1), and a failed check
fails the open; the game then stops in System Init on an assertion (`int3`). A rebuilt archive keeps the
old signature, which no longer matches, so the loader finds those bytes (by pattern, in the original
executable) and turns `sete dl` into `xor dl,dl` in memory before the title starts: no archive's
signature is checked while the loader is installed. Nothing on disk changes.

Status, Xbox 1.0.2.1 under VIctory: on 2026-12-01 a rebuilt archive with one changed ordinary file
(`data\version.txt`) loaded. On 2026-12-02 two launches crashed on resources written by the old writer
(vicerpf up to 0.2.1); a later launch that day, with rebuilt data.rpf, audio.rpf and textures.rpf from
the current writer, ran for about 13 minutes with 813,549 DirectStorage requests and none failed. The
game read the rebuilt text table, PSIN file and texture dictionaries, and drew a texture edited while
it ran (the main README, "Mods", has the details and what was not shown). A fourth launch, on archives
rebuilt by `mod install` of two mods, stayed on the start screen because the screen was locked: 9,767
requests, none failed, and both mods' texts and the edited PSIN values in the game's memory. A fifth
launch (2026-12-02 23:01 to 23:12), on data.rpf, audio.rpf and textures.rpf rebuilt by `mod install` of
two mods: 132,873 requests, none failed; the mods' edited labels and the textures made from PNG (zlib
chunks, from the pack `mod install` made) on screen in the pause menu, the XML-made PSIN file read whole
and its edited values in the game's memory, and the mods folder as it was after uninstalling both. The run of 2026-12-01: with a rebuilt `common.rpf` the log shows

```
archive signature switch RVA 0x8EC200
archive signature check off at 00007FFB4AA3C200
entry point at 00007FFB4F7F1EC8: MH_OK
CreateFileW at 00007FF66BA23440: MH_OK
open G:\common.rpf
  -> C:\Users\...\AppData\Local\victory\mods\rpf\common.rpf
open G:\movies.rpf
...
```

and the game mounted every other archive after it and ran for about ten minutes (it then ran out of
memory, as unmodded runs on that machine also do). Without the signature switch, the same archive
stopped the game one second in. The game used the changed entry: a read-only scan of its memory a
minute in found `Americas XboxSeriesX Master (LLVM) 930.048.020-vicerpf-mod` (its build string) and a
`Game Version Ext` of `930.048.020-vicerpf-mod`, text that exists nowhere on disk except, compressed,
in the rebuilt archive. (The version is not shown on screen.)

The stand-in check (`test\`): with `game` as the current folder, the harness opens `common.rpf` (also
as `C:common.rpf`, a path with a drive), `other.rpf`, `.\data\ttdb\ui\x.ttpf` and
`pack\p\data\ttdb\ui\x.ttpf` through a DLL named `victory-image-test.dll`; the first and the store must
read the rebuilt copies, the others their own, `gone.rpf`, whose rebuilt copy is removed after the loader
listed it, the game's own, and the stand-in's copy of the signature switch must be patched. The second
argument names the stand-in as another layer gives the title (`larp-image-test.dll`,
`darner-image-test.dll`). A third, `<folder>\game\title.exe`, checks the original-executable path too:
the harness copies the stand-in there, the loader reads the title's layout and game folder from it, and
the files are also opened by their full paths (`C:\...\game\common.rpf`, `\\?\C:\...`), as Larp and
VODKA open them. CI runs all six.

Build (Visual Studio 2022, CMake 3.21+):

```
cmake -S . -B build -A x64
cmake --build build --config Release
build\Release\harness.exe build\Release     # PASS: common.rpf read MOD (with a drive MOD), other.rpf read OTHER, the store read STORE, the pack's store of that name read PACKSTORE, a rebuilt file removed after load read GAMEGONE, signature check off
build\Release\harness.exe build\Release larp-image-test.dll %CD%\build\Release\game\title.exe     # ...; by full path: common.rpf read MOD, the store (\\?\) read STORE, the pack's store read PACKSTORE
```
