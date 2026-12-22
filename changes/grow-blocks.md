- Fixed a crash while the game loads: a mod that adds items to a `.ztyp`, `.zmap` or other PSO resource could leave a list
  lying across two of the game's memory blocks. vicerpf 0.9.8 and older can write such a file, so pack those mods again.
  `mod check`, `mod pack` and `verify --deep` now name one. Clips with new values get the same fix.
