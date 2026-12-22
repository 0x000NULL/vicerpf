- Fixed a crash while the game loads: a mod that adds items to a `.ztyp`, `.zmap` or other PSO resource (vicerpf 0.3.1
  to 0.9.8), or gives a clip new values (0.6.0 to 0.9.8), could leave a list lying across two of the game's memory
  blocks. `mod check`, `mod pack` and `verify --deep` now name such a file. Make it again from its XML or `.glb`.
