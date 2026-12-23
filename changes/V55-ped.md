- New command `ped copy`: it copies a ped of the game under a name of its own, so the game has one more ped and none of
  its own peds changes. `--picture` and `--body` give the new ped its own look. Run it again on the same folder to add
  more peds. One folder of the output goes in the mods folder by hand, and `mod install` takes the other.
  With `--body` the new ped uses the game's flat bump and mask pictures. The mount table goes in as a patch, so
  it installs beside another mod that adds rows to it.
- New command `gta5 addon-ped`: it turns a GTA V add-on ped into one more ped of the game, with one command. It does the
  work of `gta5 ped` and `ped copy`, and takes the ped's name from its `.ydd`. `--wear` picks the hair and clothes of a
  ped that has a choice of them. `--to` takes a human ped of the game for the bones, the walk and the voice. Only
  `cs_ricardo_diaz` has been tried in the game so far, and not yet with this one command.
