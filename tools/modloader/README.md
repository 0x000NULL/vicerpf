# vicerpf_mods

A mod for every Xbox layer. It makes GTA VI open rebuilt archives in place of its own, so mods don't need any change
to the game install. It works under VIctory and its forks (foxhound for example), darner, and larp and its forks
(VODKA, GIMZZY's and Nerr). ViceHook's
[docs/COMPAT.md](https://github.com/0x000NULL/vicehook/blob/main/docs/COMPAT.md) has which layers it was run under,
and when.

## Using it

1. Lay out the files you want to change the same way the package has them, including nested archives:
   `mymod\common.rpf\data\version.txt`, `mymod\data.rpf\data\credits\credits.rpf\scroll_final\writing.zmt`.
2. Run `vicerpf mod pack H:\GTA6\GTA6.Xbox.v1.0.2.1 mymod -o %LOCALAPPDATA%\victory\mods\rpf`. It rebuilds each
   archive those files go into, once, with all of them.
3. Copy `vicerpf_mods.dll` into `%LOCALAPPDATA%\victory\mods`. If the DLL is next to `vicerpf.exe`,
   `vicerpf mod loader` does it for you. So does the "Copy the mod loader here" button in the Changes panel of the
   window. The button shows while the loader is missing.

The release workflow builds it with `cmake -S tools/modloader -B <dir> -A x64`, then
`cmake --build <dir> --config Release`. It packs it next to `vicerpf.exe` in the Windows x64 zip, from 0.3.0 on.
MinHook's license is in `THIRD_PARTY_NOTICES.md`.

## Which files get redirected

The game opens a file for reading. If its path below the game folder matches a file's path under `mods\rpf`, it
gets the rebuilt one. For example `G:\common.rpf` and `mods\rpf\common.rpf`, or `G:\.\data\ttdb\ui\ttdb_ui.ttpf` and
`mods\rpf\data\ttdb\ui\ttdb_ui.ttpf`. That covers archives, and the texture stores that `mod pack` rebuilds.

VIctory gives the title the game folder as a drive, so the whole path after the drive is compared. The store with the
same name in `pack\core_restofworld\data\ttdb\ui` is a different file. It doesn't get redirected. A path without a
drive is taken as relative to the game folder. The game opens a store twice, both times through `CreateFileW`. The
first time is as its DirectStorage file. The second is a plain handle that reads the header and chunk table and then
gets closed.

The rebuilt files are listed once, when the loader is loaded. One of them might not open later, because an uninstall
or a rebuild removed or locked it while the game was running. Then the game is given its own file and the log says
so (`... did not open (error 2): the game's own G:\common.rpf is opened`).

## The log

`mods\vicerpf_mods.log` lists the rebuilt files it found, the hooks and each redirect. It also lists every `.rpf`
and `.ttpf` the game opens (the first 400).

It also records every read of a rebuilt archive made through `ReadFile`, with its offset and length (the first
200,000). `vicerpf mod reads <game folder>` turns those into the entries the game read. It names the ones mods
changed. It doesn't see DirectStorage reads. VIctory serves those with `NtReadFile` on handles it reopens, and
resources are read that way. To log them, run the game with `victory play ... --set VICTORY_DSTORAGE_LOG=<file>`.
That records every request: file, offset, source size, destination size, options, result. A zlib request has to end
inside its source bytes and fit the destination.

## How it hooks

VIctory maps the title image. The loader sees that with `LdrRegisterDllNotification`. VIctory then resolves the
title's imports and calls its entry point. VIctory's copy has its entry point and import directory cleared. So the
loader reads both from the original `.exe` named on the process command line. It reads the command line from the
PEB, because the title's `GetCommandLineW` is VIctory's and returns the title's own. A hook on the entry point runs
once the imports are bound. It hooks the `CreateFileW` and `CreateFile2` that the title imports. Those are VIctory's
own, and its DirectStorage `OpenFile` goes through them too. The command line is split by hand, because shell32's
`CommandLineToArgvW` returns nothing during a DLL load notification.

darner and larp, and the forks of each, do the same thing. They map a copy of the title with its entry point and
import directory cleared, as `darner-image-*.dll` and `larp-image-*.dll`. They load the mods first, bind the original
import slots, and call the entry point themselves. larp's DirectStorage `OpenFile` calls its own `CreateFileW`, which
is the one the title imports. A layer that renames the copy is still found. The loader also knows the title by its
CodeView record, `game_<platform>_master.pdb`. On a PC build the title is the process's own exe and is bound before
any mod loads, so it hooks right away. That hasn't been tried, since there's no PC build.

## The archive signature

Mounting an archive checks chunk 6 unless bit 0 of the mounting device's flags is set (`mov al,[rdx+8]; test al,1;
sete dl; jmp <open>`, 0x1408EC200 in Xbox 1.0.2.1). If the check fails, the open fails. The game then stops in System
Init on an assertion (`int3`). A rebuilt archive keeps the old signature, which doesn't match anymore. So the loader
finds those bytes by pattern in the original executable. It changes `sete dl` to `xor dl,dl` in memory before the
title starts. That means no archive's signature is checked while the loader is installed. Nothing on disk changes.

## What's been run

All of this is Xbox 1.0.2.1 under VIctory.

- 2026-12-01: a rebuilt archive with one changed ordinary file (`data\version.txt`) loaded. The details are below.
- 2026-12-02: two launches crashed on resources written by the old writer (vicerpf up to 0.2.1). A later launch that
  day, with data.rpf, audio.rpf and textures.rpf rebuilt by the current writer, ran for about 13 minutes with 813,549
  DirectStorage requests, and none failed. The game read the rebuilt text table, PSIN file and texture dictionaries,
  and drew a texture that was edited while it ran. [Mods](../../docs/REFERENCE.md#mods) has the details and what
  wasn't shown.
- A fourth launch, on archives rebuilt by `mod install` of two mods, stayed on the start screen because the screen
  was locked. It had 9,767 requests and none failed, and both mods' texts and the edited PSIN values were in the
  game's memory.
- A fifth launch (2026-12-02 23:01 to 23:12), on data.rpf, audio.rpf and textures.rpf rebuilt by `mod install` of two
  mods, had 132,873 requests and none failed. The mods' edited labels and the textures made from PNG (zlib chunks,
  from the pack `mod install` made) were on screen in the pause menu. The XML-made PSIN file was read whole and its
  edited values were in the game's memory. The mods folder was the way it had been after uninstalling both.

For the run of 2026-12-01, with a rebuilt `common.rpf`, the log shows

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

and the game mounted every other archive after it and ran for about ten minutes. (It then ran out of memory, which
unmodded runs on that machine also do.) Without the signature switch, the same archive stopped the game one second
in. The game used the changed entry. A read-only scan of its memory a minute in found
`Americas XboxSeriesX Master (LLVM) 930.048.020-vicerpf-mod` (its build string) and a `Game Version Ext` of
`930.048.020-vicerpf-mod`. That text doesn't exist anywhere on disk except compressed in the rebuilt archive. (The
version isn't shown on screen.)

## Tests

The stand-in check is in `test\`. With `game` as the current folder, the harness opens `common.rpf` (also as
`C:common.rpf`, a path with a drive), `other.rpf`, `.\data\ttdb\ui\x.ttpf` and `pack\p\data\ttdb\ui\x.ttpf` through a
DLL named `victory-image-test.dll`. What it checks:

- the first one and the store have to read the rebuilt copies
- the others have to read their own
- `gone.rpf`, whose rebuilt copy is removed after the loader listed it, has to read the game's own
- the stand-in's copy of the signature switch has to be patched

The second argument names the stand-in the way another layer names the title (`larp-image-test.dll`,
`darner-image-test.dll`). A third argument, `<folder>\game\title.exe`, checks the original-executable path too. The
harness copies the stand-in there. The loader reads the title's layout and game folder from it. The files are also
opened by their full paths (`C:\...\game\common.rpf`, `\\?\C:\...`), the way Larp and VODKA open them. CI runs all
six.

## Build

You need Visual Studio 2022 and CMake 3.21+:

```
cmake -S . -B build -A x64
cmake --build build --config Release
build\Release\harness.exe build\Release     # PASS: common.rpf read MOD (with a drive MOD), other.rpf read OTHER, the store read STORE, the pack's store of that name read PACKSTORE, a rebuilt file removed after load read GAMEGONE, signature check off
build\Release\harness.exe build\Release larp-image-test.dll %CD%\build\Release\game\title.exe     # ...; by full path: common.rpf read MOD, the store (\\?\) read STORE, the pack's store read PACKSTORE
```
