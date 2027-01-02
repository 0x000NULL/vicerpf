# The window

vicerpf's window shows every file in the game's archives. You search, look, save a copy, and drop in files of your own.

Your game folder is only read. What you change is kept apart until you build it into a mod.

Have a GTA V mod? The window can [convert and install it](gta5-window.md). Since 0.12.0.

## Two pages

In 0.19.1 and older, the window has two pages, **Player** and **Files**. Since 0.20.0, it's a new window, and everything has its own tab at the top:

| Tab | What it's for |
|---|---|
| **Player** | Your mods in one list, each with a switch. [Install a mod](install-a-mod.md) explains it. **Add a GTA V mod...** is here too. |
| **Browse** | The game's files. This was **Files**. |
| **Animations** | [The game's clips](#play-a-clip) |
| **Sound** | [The sound packs](#listen-to-a-sound-pack) |
| **Map** | [Everything that stands on the map](map-edits.md#a-map-you-can-click-on) |
| **World** | [One square of the map](#look-at-one-square-of-the-map): its collision, lights and more |
| **Changes** | [What you changed](window-changes.md), and the mod you make of it |
| **Tools** | [The slow jobs](window-tools.md) |

The window opens on **Player** the first time. After that it opens on **Player** if you left it there, and on **Browse** if not. The list at the top right changes the language.

This page is about the new window. If you have 0.19.1 or older, get [the newest vicerpf](install.md#update-vicerpf). In that one, click **Files** where this page says **Browse**. **Changes** and **Tools** are buttons at the top there, and it has no Sound, Map or World.

## Open it

Double-click `vicerpf.exe`. It opens the game folder you picked last. If the program sits inside a game folder, it opens that one. If it finds none, it asks. Click **Browse…**, pick the folder with `game_scarlett_master.exe` in it, and click **Open**.

The window is a file of its own, `vicerpf-app.exe`. It's in the same zip. Keep the two files together in one folder, and don't mix them with files of another version.

On [the first start](install.md#the-first-start) files show as codes. A line at the top offers to make the list of names.

From [a command line](install-from-a-command-line.md#open-a-command-line) you name the folder yourself:

```bat
vicerpf gui "D:\Games\GTA6"
```

| Command | What it does |
|---|---|
| `vicerpf gui` | Opens the window on a game folder. `--layer larp` or `--mods <folder>` picks where mods are installed. `--serve` opens no window. It's for programs that talk to vicerpf. |

The `--browser` option of older versions is gone. The window is the same program on Windows, Linux and macOS now. We only tried it on Windows. Nobody has told us yet how it runs on Linux or a Mac.

<!-- picture: window-overview | The list on the left, a texture dictionary open on the right -->

## Find a file

Click **Browse** first. The list on the left has the archives. Click one to open it. An archive inside an archive opens the same way.

The box above the list searches the whole game while you type. The two buttons next to it say what it looks in:

| Pick | It finds |
|---|---|
| **Names** | Files with your word in the name. A texture's hash, or 8 or more digits of it, finds the texture store it's in. |
| **Text** | Files with your words inside, each with the line that matched. Put a phrase in quotes. |

**Text** needs an index of the game. When it's missing, the window offers **Build the search index**. You do that once. Clear the box to see the list again.

Both show the first 500 hits. If yours isn't there, type more to narrow it down.

Files whose name nobody knows yet show a number instead. A name search can't find those.

## Look at a file

Click a file. The right side shows what it is and how big it is. The **Preview** tab opens first:

| File | What you see |
|---|---|
| Texture dictionary or store | Every texture as a picture, with its name, size and format. A filter box finds one by name, and in a store by hash too. |
| Sounds | One line for each sound, with the button that saves it. [The Sound tab](#listen-to-a-sound-pack) plays them. |
| Text table | Every text with its label, and a filter box |
| Data and menu files | XML |
| Model | The model in 3D. Drag to turn it, use the wheel to zoom. A car comes with its wheels. |
| Animation clip | The clip, playing on a ped. [Play a clip](#play-a-clip) has the rest. |
| Plain text | The first 1 MB |
| Anything else | The bytes |

An HDR texture can look too dark or too bright. The **Exposure** slider changes how it's shown, not the texture.

The other tabs:

- **Hex** shows the raw bytes.
- **Used by** lists the files that mention this one. It needs **Build reference index** under [Tools](window-tools.md) first.

## Play a clip

**Animations** at the top lists every clip of the game by category. The categories are the parts of the clips' own names, like `gameplay`, `locomotion` and `female_generic`. The number is how many clips are in it. The box above takes words of the name, such as `walk female`.

Click a clip, and a ped does the movement. The first one takes longer, because vicerpf dresses the ped with the parts, the hair and the colours the game's own list gives it. Under **Browse** a clip plays too. Clips end in `.zcd` and are in `anim.rpf`. A cutscene's animations end in `.zad`.

- **Pause** stops it and **Play** goes on. Move the bar to look at one moment.
- **Speed** goes from 0.1 to 2.
- **Woman** or **Man** picks the ped, one of the game's passers-by. vicerpf starts with the one the clip was made for.
- **What is shown** has a tick for each part. Take one off to hide the **Clothes**, the **Accessories** (hat, glasses, jewellery), the **Hair** or the **Beard and body hair**. Without **Ped** only the skeleton is left, down to the fingers. What you hide stays hidden in the next clips.
- An animal's clip plays on that animal. When people and animals move in one clip, or an animal and its prey, the same list has each of them to pick. Take the tick off **Animal** to see its skeleton.
- A clip with more than one animation for the same bones gets a list to pick one.
- **Export glTF** saves the ped with the clip on it, for Blender. [Animations](animations.md) shows how to change it and put it back.

The game's own clips do not move the faces here yet.

### Play a file of your own

**Open a .glb file…** at the top of the list plays a `.glb` from your PC. You can also drop the file on the page. Its bones move, and so do its shape keys (glTF calls them morph targets), so a face you animated in Blender moves its lips here too. It only shows the file. Nothing of it goes into a mod.

1. In Blender, choose **File > Export > glTF 2.0** and the format **glTF Binary (.glb)**.
2. Open the file here. A file with more than one animation has a list to pick one.
3. After you change it in Blender, export it again to the same place and press **Read again**. The animation stays at the moment where you were.

Pictures have to be PNG and inside the file. A part with a JPEG picture shows without it. To get a head of the game with its shape keys, use [`convert --face`](convert.md#options).

## Save a copy

The buttons above the preview save the file to your PC. It asks where to put it. You only see the buttons that fit the file:

| Button | What you get |
|---|---|
| **Extract** | The file as the game has it |
| **Extract with RSC8 header** | The form [loose mods](loose-files.md) use |
| **Extract as XML** | A data or menu file you can edit |
| **Extract as JSON** | A text table you can edit |
| **Export glTF** | A model, or a clip on a ped, for Blender |
| **PNG** | One texture |
| **WAV**, **XMA** or **Ogg Opus** | One sound |

You can't drag a file out of the window. Use **Extract**.

A texture store has no **Extract**. Save its textures one at a time with **PNG**, or [all of them at once](convert.md#options) with `vicerpf convert`.

## Listen to a sound pack

Since 0.20.0.

1. Click **Sound** and type part of a name in the box.
2. Click a pack. You see its sounds, one line for each.
3. Click **Play** on one. **Waveform** draws it. The other buttons save or replace it, the same as under **Browse**.

A music pack has its instruments in layers. **Play the layers together** plays them all at once, and you take the tick off one to mute it.

594 of the game's 3,008 music packs only show a code, because nobody knows their names yet.

## Look at one square of the map

Since 0.20.0. **World** shows one square of the map, 512 m wide. Pick it from the list. It has the collision, the paths people walk on (the navmesh), the lights, the sea and the height map, each in 3D with **Export glTF**.

Simple collision shapes such as boxes and balls are counted, not drawn. Rivers and canals aren't in it.

To find, move or add things on the map, use [the Map tab](map-edits.md#a-map-you-can-click-on).

## Change a file

[Change files in the window](window-changes.md) has that part, up to a mod you can play with.

## Limits

- The window draws with your graphics card. Without one, or without its driver, Windows draws it, and that's slower. If that doesn't work either, it says so and closes. The commands still work then.
- `cargo install` only gives you the commands. For the window, download the zip.
- A clip plays on the spot. The hips move, but the way it goes through the world is left out. So are the face and the clothes' own movement.
- A ped's hair is close to the game's, but not the same. The files say how many hairs there are and in which colours. Where each one grows wasn't found, so vicerpf spreads them evenly. A full head of hair is a lot to draw: the first clip can take 10 to 15 seconds.
- Without **Clothes** you see the head, the arms and the legs. The rest of the body isn't drawn.
- Clothes have the colours the game mixes for them, as if they were new, with their folds and seams. Prints and dirt aren't drawn.
- An animal's fur is flat. Its strands aren't drawn.
- A clip for a face, a car or a camera doesn't play. The window says so.
- A very long cutscene animation doesn't play here. `vicerpf convert --clip` takes it.
- XML over 1 MB can't be edited in the window. Use **Extract as XML**, edit it and put it back with **Replace…**.
- **PNG** always saves the game's own texture, also after you replaced it. The picture you see is your new one.
- Every button and list has a name for screen readers, but the map and the 3D view have no description. We haven't tried it with a screen reader yet.
