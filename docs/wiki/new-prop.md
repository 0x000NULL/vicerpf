# Add a new prop

How to give the game one more prop, with your own model and a name of its own. The game's own props stay as they are.

The prop goes in a small pack of its own, so none of the game's big archives is built again. You then spawn it with a trainer or a script. This page makes a cube called `my_toy_dog` in a pack called `mytoys`. Do it once as it stands, then again with [your own model and names](#use-your-own-model-and-names).

## Before you start

- [The name list](names.md#build-the-list). vicerpf's window makes it the first time you open it. By hand it's `vicerpf names build "D:\Games\GTA6"`, about 9 minutes.
- [The mod loader](mod-loader.md), v0.2.6 or newer. An older one can't add a pack, so the prop would be missing.
- A trainer that can spawn an object by its name, such as ViceMenu.

[Open a command line](install-from-a-command-line.md#open-a-command-line) in the vicerpf folder. Use the Command Prompt, not PowerShell. The `set` lines don't work in PowerShell, and it can break the files that `>` writes.

Make a work folder, and say where your game and your mods folder are:

```bat
set PATH=%CD%;%PATH%
mkdir newprop
cd newprop
set GAME=D:\Games\GTA6
set EXE=%GAME%\game_scarlett_master.exe
set MODS=%LOCALAPPDATA%\larp\mods
```

This is larp's mods folder. [Launchers](launchers.md) has the others. If you close the Command Prompt, go back to `newprop` and type the four `set` lines again. The first one then needs the vicerpf folder in place of `%CD%`.

## 1. Get a prop to start from

A new prop starts as a copy of one of the game's. This one is a small toy dog. It gives your prop its material, its textures and its collision.

```bat
vicerpf extract "%GAME%\pack\core_restofworld\core_restofworld.rpf" -p "*am_cvar*.rpf" -o out
mkdir stock
move out\pack\core_restofworld\core_restofworld.rpf\levels\americas\props\cvar\*.rpf stock
vicerpf convert stock\am_cvar.rpf\cvar_am_toy_dog_01a.zdr --exe "%EXE%" -o donor
```

`stock` now has two archives: `am_cvar.rpf` with the models and `am_cvar_metadata.rpf` with the list that describes them.

## 2. Put your model on it

Make the model. `notepad` asks if you want a new file. Click **Yes**, paste the text under the commands, save and close.

```bat
notepad cube.obj
```

```text
v -0.1 0 0.1
v 0.1 0 0.1
v 0.1 0 -0.1
v -0.1 0 -0.1
v -0.1 0.2 0.1
v 0.1 0.2 0.1
v 0.1 0.2 -0.1
v -0.1 0.2 -0.1
f 1 4 3 2
f 5 6 7 8
f 1 2 6 5
f 2 3 7 6
f 3 4 8 7
f 4 1 5 8
```

It's a cube of 20 cm that stands on the ground. Now put its shape on the toy dog:

```bat
mkdir edit\am_cvar.rpf edit\am_cvar_metadata.rpf
vicerpf fit donor\am_cvar.rpf\cvar_am_toy_dog_01a.zdr.glb cube.obj -o edit\am_cvar.rpf\cvar_am_toy_dog_01a.zdr.glb
```

It says `12 triangles of the model placed, of 88 the donor could give`.

## 3. Describe it

The game knows a prop by its line in a list, a `.ztyp` file. This patch takes every other prop out of a copy of the list and gives the toy dog's line your name, number and size.

```bat
notepad edit\am_cvar_metadata.rpf\am_cvar.ztyp.patch.json
```

```json
{
  "patches": [
    {"xpath": "/_0xD98BB561/archetypes/Item/@delete", "set": "1"},
    {"xpath": "/_0xD98BB561/archetypes/Item[name='cvar_am_toy_dog_01a']/@delete", "remove": true},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/_0x66D9CB52", "set": "my_toy_dog"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/_0xD3C717FC", "set": "my_toy_dog"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/_0x9A77C7C5", "set": "my_toy_dog"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/name", "set": "my_toy_dog"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/_0x8BFB6095", "set": "4d8972dc3e3ea642"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/_0x99D56B7B", "set": "4d8972dc3e3ea642"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/_0xD9EF8236", "set": "-0.1, -0.1, 0"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/_0xE78AA618", "set": "0.1, 0.1, 0.2"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/_0xD61872FF", "set": "0, 0, 0.1"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/_0x82E8C5DE", "set": "0.173206"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/ID", "set": "a644396e1f1f5321"},
    {"xpath": "/_0xD98BB561/archetypes/Item[guid='1860690903973757005']/guid", "set": "2401297246172300454"}
  ]
}
```

Keep the lines in this order. The `guid` comes last, because the lines above it look for the old one.

## 4. Build the two files

```bat
vicerpf mod pack stock edit --exe "%EXE%" -o built
mkdir models types pack\data pack\changesets
vicerpf cat --loose built\am_cvar.rpf\cvar_am_toy_dog_01a.zdr --exe "%EXE%" > models\my_toy_dog.zdr
vicerpf cat built\am_cvar_metadata.rpf\am_cvar.ztyp --exe "%EXE%" > types\mytoys.ztyp
```

This is where the model gets its new name.

## 5. Put each in an archive

```bat
vicerpf repack stock\am_cvar.rpf models --only --like cvar_am_toy_dog_01a.zdr --exe "%EXE%" -o pack\data\mytoys.rpf
vicerpf repack stock\am_cvar_metadata.rpf types --only --like am_cvar.ztyp --exe "%EXE%" -o pack\data\mytoys_metadata.rpf
```

| Option | What it does |
|---|---|
| `--only` | Leaves the game's own files out, so only yours are in the new archive. |
| `--like` | Gives your file the same settings in the archive as this one of the game's. |

## 6. Write the pack's three text files

They tell the game what is in the pack. For these three, click **File**, **Save as** in Notepad and pick **UTF-8 with BOM** next to **Encoding**. The game's own are saved that way. The other files on this page stay **UTF-8**.

```bat
notepad pack\setup2.xml
```

```xml
<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<SSetupData>
  <deviceName>mytoys</deviceName>
  <datFile>content.xml</datFile>
  <timeStamp />
  <nameHash>mytoys</nameHash>
  <contentChangeSets />
  <contentChangeSetGroups>
    <Item>
      <NameHash>GROUP_DEFAULT</NameHash>
      <ContentChangeSets>
        <Item>mytoys</Item>
      </ContentChangeSets>
    </Item>
  </contentChangeSetGroups>
  <startupScript />
  <type>EXTRACONTENT_LEVEL_PACK</type>
  <order value="1" />
  <minorOrder value="0" />
  <dependencyPackHash />
  <requiredVersion />
  <subPackCount value="0" />
  <platformDataUnderRoot value="false" />
</SSetupData>
```

```bat
notepad pack\content.xml
```

```xml
<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<CDataFileMgr__ContentDef>
  <contentSets />
  <includedSets />
  <includedChangesets>
    <Item>
      <loadPath>$(root)/changesets/mytoys.meta</loadPath>
      <changesetIncludeFlags>kDefault</changesetIncludeFlags>
    </Item>
  </includedChangesets>
</CDataFileMgr__ContentDef>
```

```bat
notepad pack\changesets\mytoys.meta
```

```xml
<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<CDataFileMgr__ContentChangeSetDef>
  <id>mytoys</id>
  <registrationGroup />
  <fileList>
    <Item>
      <filename>$(target)/data/mytoys.rpf</filename>
      <fileType>RPF_FILE</fileType>
      <flags>Persistent</flags>
      <contents>CONTENTS_DEFAULT</contents>
    </Item>
    <Item>
      <filename>$(target)/data/mytoys_metadata.rpf</filename>
      <fileType>RPF_FILE</fileType>
      <flags>Persistent</flags>
      <contents>CONTENTS_DEFAULT</contents>
    </Item>
  </fileList>
  <flags>Default</flags>
  <changesetIncludeFlags />
  <mapAddAtPhase value="0" />
  <mapRemoveAtPhase value="0" />
  <executionConditions>
    <activeChangesetConditions />
    <genericConditions />
  </executionConditions>
</CDataFileMgr__ContentChangeSetDef>
```

## 7. Build the pack and copy it to your mods folder

```bat
vicerpf repack "%GAME%\pack\core_licenses\core_licenses_data.rpf" pack --only -o mytoys.rpf
vicerpf verify --deep mytoys.rpf --exe "%EXE%"
mkdir "%MODS%\rpf\pack\mytoys"
copy mytoys.rpf "%MODS%\rpf\pack\mytoys"
```

`verify` has to say `0 problems`. Its notes say that the pack needs the mod loader, and that's right.

## 8. Tell the game to load the pack

The game has a table of the archives it loads. This small mod adds yours to it.

```bat
mkdir mytoys-mod\appdata0.rpf
notepad mytoys-mod\appdata0.rpf\install.dat.patch.json
```

```json
{
  "patches": [
    {"xpath": "/_0xD457AB07/_0xB0A4DA95", "add": "<Item new=\"1\" key=\"mytoys_gc\"><value type=\"_0x6D94E06E\"><_0x35977D02 hex=\"1\">00000000000000000000000000000000</_0x35977D02><_0xE2075067 hex=\"1\">00000000000000000000000000000000</_0xE2075067><_0x78DDD8E1 hex=\"1\">00000000000000000000000000000000</_0x78DDD8E1><_0x53D298EC hex=\"1\">00000000000000000000000000000000</_0x53D298EC><_0x36605E7A hex=\"1\">00000000000000000000000000000000</_0x36605E7A><_0xF7727CEA hex=\"1\">00000000000000000000000000000000</_0xF7727CEA><_0x605091E8>0</_0x605091E8><_0xDC79CE51>mytoys_GC:/</_0xDC79CE51><_0x5B183DDC>%ROOT%/pack/mytoys/</_0x5B183DDC><_0xAC2A1CA7 hex=\"1\">00000000000000000000000000000000</_0xAC2A1CA7><_0xB5B0B370>true</_0xB5B0B370><_0xAA3DCA34>false</_0xAA3DCA34></value></Item>"},
    {"xpath": "/_0xD457AB07/_0xB0A4DA95", "add": "<Item new=\"1\" key=\"mytoys_data\"><value type=\"_0x80AA47E6\"><_0x35977D02 hex=\"1\">00000000000000000000000000000000</_0x35977D02><_0xE2075067 hex=\"1\">00000000000000000000000000000000</_0xE2075067><_0x78DDD8E1 hex=\"1\">00000000000000000000000000000000</_0x78DDD8E1><_0x53D298EC hex=\"1\">00000000000000000000000000000000</_0x53D298EC><_0x36605E7A hex=\"1\">00000000000000000000000000000000</_0x36605E7A><_0xF7727CEA hex=\"1\">00000000000000000000000000000000</_0xF7727CEA><_0x605091E8>0</_0x605091E8><_0xDC79CE51>mytoys:/</_0xDC79CE51><_0x5B183DDC>mytoys_GC:/mytoys.rpf</_0x5B183DDC><_0x3718F2BB>1</_0x3718F2BB><_0x7A0485CF>false</_0x7A0485CF><_0xAA3DCA34>true</_0xAA3DCA34></value></Item>"},
    {"xpath": "/_0xD457AB07/_0xB0A4DA95", "add": "<Item new=\"1\" key=\"mytoys_pack\"><value type=\"_0x82E51B81\"><_0x35977D02 hex=\"1\">00000000000000000000000000000000</_0x35977D02><_0xE2075067 hex=\"1\">00000000000000000000000000000000</_0xE2075067><_0x78DDD8E1 hex=\"1\">00000000000000000000000000000000</_0x78DDD8E1><_0x53D298EC hex=\"1\">00000000000000000000000000000000</_0x53D298EC><_0x36605E7A hex=\"1\">00000000000000000000000000000000</_0x36605E7A><_0xF7727CEA hex=\"1\">00000000000000000000000000000000</_0xF7727CEA><_0x605091E8>0</_0x605091E8><_0xC3A2F469>mytoys</_0xC3A2F469><_0x2E556633>0x00000000</_0x2E556633><_0x48FF35FE n=\"0\" /><_0x90D233BA n=\"0\" /><_0xDDE5F5FB>mytoys:/</_0xDDE5F5FB><_0x15A417F4 hex=\"1\">00000000000000000000000000000000</_0x15A417F4><_0x3BF129F2 hex=\"1\">00000000000000000000000000000000</_0x3BF129F2><_0xD2A36019 hex=\"1\">00000000000000000000000000000000</_0xD2A36019><_0x8FDACCDD hex=\"1\">00000000000000000000000000000000</_0x8FDACCDD><_0xF68D9423 hex=\"1\">00000000000000000000000000000000</_0xF68D9423><_0x774E6AA4 hex=\"1\">00000000000000000000000000000000</_0x774E6AA4><_0x4B621302 hex=\"1\">0700000000000000</_0x4B621302></value></Item>"},
    {"xpath": "//Item[@key='0xAEE74B7D']/value/_0xB0A4DA95", "add": "<Item>mytoys_gc</Item><Item>mytoys_data</Item><Item>mytoys_pack</Item>"}
  ]
}
```

The lines are long. Use the copy button, or copy them whole.

## 9. Install it

Close the game first.

```bat
vicerpf mod init mytoys-mod --name mytoys --game "%GAME%"
vicerpf mod check "%GAME%" mytoys-mod
vicerpf mod install "%GAME%" mytoys-mod --mods "%MODS%"
```

`mod install` can't carry the pack itself yet. That's why step 7 copies it by hand.

## 10. Spawn it

Start the game and load into story mode. In ViceMenu, open **Spawn**, click **Spawn by name or key (type it)** and type `my_toy_dog`.

## If it doesn't show up

| What you see | What to do |
|---|---|
| `0 extracted` in step 1 | There's no name list yet. Run `vicerpf names build "%GAME%"`. |
| `the model has 120 triangles and the donor's largest mesh can give 88` in step 2 | Your model has more triangles than the donor. Use [another donor](#a-donor-with-more-triangles), or make the model simpler. |
| `OBJ line 10: index 8 is out of range` in step 2 | The `.obj` was saved as **UTF-8 with BOM**. Save it again as **UTF-8**. |
| The prop doesn't spawn | Check that `mytoys.rpf` is in `rpf\pack\mytoys` in the mods folder, and that the mod loader is v0.2.6 or newer. Then check the two `4d8972dc3e3ea642` lines in step 3 against [your name](#the-name-as-a-number). |
| It disappears when you look at it from one side | The size in step 3 is probably smaller than the model. |

## Use your own model and names

Start again in a new, empty work folder and change these everywhere on the page. Use small letters, numbers and `_`.

| On this page | Yours |
|---|---|
| `mytoys` | The name of your pack. It's in file names, in the three text files and in both archives. Pick one no other mod has. |
| `my_toy_dog` | The name of your prop. |
| `4d8972dc3e3ea642` | [The name as a number](#the-name-as-a-number). |
| `2401297246172300454` and `a644396e1f1f5321` | [A number of its own](#a-number-of-its-own). |
| The four lines with sizes | [The size](#the-size). |
| `cube.obj` | Your model, a `.glb` or an `.obj`. |

In Blender, 1 unit is 1 metre. Put the model in the middle of the grid, standing on it. Press **Ctrl+A** and click **All Transforms** before you export it. Leave the export's axes as they are.

### The name as a number

```bat
vicerpf hash my_toy_dog
```

It prints `name64  0x42A63E3EDC72894D`. Leave out the `0x` and write the pairs from the last to the first, in small letters: `4d 89 72 dc 3e 3e a6 42`. Without the spaces that's `4d8972dc3e3ea642`.

### A number of its own

Every prop needs a number no other prop has. This makes a random one:

```bat
powershell -c "$b=[guid]::NewGuid().ToByteArray()[0..7]; [BitConverter]::ToUInt64($b,0); ($b|%{$_.ToString('x2')}) -join ''"
```

The first line goes in `guid`, the second in `ID`. They are the same number written in two ways, so use both from one run.

### The size

Blender shows the model's X, Y and Z under **Dimensions**. For a model that stands in the middle of the grid:

| Line in step 3 | What it is | How to get it | The cube |
|---|---|---|---|
| `_0xD9EF8236` | The lowest corner | -X/2, -Y/2, 0 | `-0.1, -0.1, 0` |
| `_0xE78AA618` | The highest corner | X/2, Y/2, Z | `0.1, 0.1, 0.2` |
| `_0xD61872FF` | The middle | 0, 0, Z/2 | `0, 0, 0.1` |
| `_0x82E8C5DE` | From the middle to a corner | Half the square root of X² + Y² + Z² | `0.173206` |

### A donor with more triangles

These three are in the same archive and each is one piece. Change `cvar_am_toy_dog_01a` everywhere on the page, and `1860690903973757005` in step 3.

| Donor | Triangles it can give | Its `guid` |
|---|---|---|
| `cvar_am_toy_dog_01a` | 88 | `1860690903973757005` |
| `cvar_am_toy_dog_02a` | 207 | `1370537276061447809` |
| `cvar_am_python_head_01a` | 869 | `12238618502863298935` |

## Take it out

Close the game, then:

```bat
vicerpf mod uninstall "%GAME%" mytoys --mods "%MODS%"
rmdir /s /q "%MODS%\rpf\pack\mytoys"
```

## Limits

- Your prop has the donor's textures and collision.
- This is for props you spawn. For a prop that stands on the map, see [Map edits](map-edits.md).
- One cube from a pack made this way was [seen in the game](tested-in-game.md#each-kind-of-change), under larp. It was spawned from ViceHook's console. Spawning one by its name in ViceMenu hasn't been tried.
- The game ran with three added packs in it. More haven't been tried.
- A new prop you walk into or shoot at hasn't been tried.
