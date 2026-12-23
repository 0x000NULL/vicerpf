- `vicerpf gta5 prop bridge.ydr --game <game folder> --into <path of a .zdr> -o <mod folder>` puts the shape of a static
  GTA V model in the place of a GTA VI prop. The prop keeps its own textures, collision and draw distance.
  Tried in game with a footbridge, a garage door and girders, packed without `--loose`: the shapes were right. The door
  was black from the front. Its normals are turned now, but that has not been tried in game yet. Packed with `--loose`
  the prop is black.
