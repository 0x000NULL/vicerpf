# rpfdump

A diagnostic DLL for VIctory's mods folder (`%LOCALAPPDATA%\victory\mods`). When the game image is
mapped it hooks the RPF9 header reader (`+0x1FB2600`) and TOC parser (`+0x87AF70`) and writes each
archive's header and table of contents, as the game holds it, to `rpfdump\` beside the DLL. That
gave the plaintext used to confirm the cipher in docs/FORMAT.md. It writes ~1,700 files a run:
remove it from the mods folder afterwards.

```
cmake -S . -B build -A x64 && cmake --build build --config Release
```
