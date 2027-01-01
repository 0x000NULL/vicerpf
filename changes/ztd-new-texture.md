- `mod pack` and `mod check` add a new texture to a texture dictionary (`.ztd`): put a PNG or DDS with a new name in its
  folder. The other textures stay as they are. A PNG gets the format most of the dictionary's pictures have, a DDS
  keeps its own. The game uses a new texture only where a model or a menu names it. Seen in the game on map markers, not in
  the pause menu yet.
- A picture whose name a dictionary doesn't have was an error before. Now it is a warning, so check the name in it.
  `mod check` ends with 0 then, not with an error code.
