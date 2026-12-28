# Sounds

How to replace the game's speech, effects and music.

Type the commands on this page in the vicerpf folder. [Open a command line](install-from-a-command-line.md#open-a-command-line) shows how.

## Get the sounds out

Sounds are in packs that end in `.awc`. This writes the 126 sounds of one of Jason's packs:

```bat
vicerpf convert "D:\Games\GTA6\pack\story000\story000.rpf\audio\sfx\story000.speech.player.rpf\jason_ai_main_jl.awc" -o mymod\pack\story000
```

You get files like `000_00919f1e.opus`. The first number is the sound's place in the pack and the second is its ID. VLC and most players open them. Add `--wav` if your sound editor can't.

## Put yours in

Save your sound under the same name in the same folder. It can be a `.wav`, `.ogg`, `.flac`, `.mp3` or `.opus` file. vicerpf turns it into what the pack needs. It also measures the loudness again, so your sound plays at its own level.

In versions before 0.11.0, about one sound in three stops vicerpf with `panicked at src\sound.rs`. It depends on the length only. Make the sound 10 ms longer or shorter (480 samples at 48 kHz), or make the `.opus` file yourself.

Keep only the sounds you changed, then [install the folder](how-a-mod-is-laid-out.md#build-and-install-it). Two files for the same sound are an error, so delete `000_00919f1e.opus` when you add `000_00919f1e.wav`.

If you make the `.opus` file yourself, use ffmpeg like this. Files with other settings can be refused:

```bat
ffmpeg -i in.wav -c:a libopus -frame_duration 20 out.opus
```

## Packs that have to keep their size

The game loads some packs whole, like `hud.awc`. `mod check` refuses a sound that changes the size of one, and says what the size would be. A sound of the same length can be refused too, because vicerpf's own `.opus` can come out bigger than the game's.

Make the `.opus` file yourself, as long as the game's sound and with a fixed bitrate:

```bat
ffmpeg -i in.wav -c:a libopus -b:a 64k -vbr off -frame_duration 20 out.opus
```

Change `64k` until your file is about as big as the `.opus` you took out, then run `mod check` again. In `hud.awc`, 64k fit a 13.6 second stereo sound and 32k fit a 1.5 second mono one. We only tried this with `mod check`, not in the game.

## Music

A song has one file for each channel. Replace all of them, or your sound only plays in some channels.

## Add a sound

A file called `new_<name>.wav` adds a sound to the pack. The game only plays it when its sound metadata names it, and `mod check` reminds you of that.

## Limits

- Some packs are loaded whole and have to keep their size: 746 of 5,125. A sound that changes the pack's size is refused, shorter or longer, and so is a new sound. [This is how to make one fit](#packs-that-have-to-keep-their-size).
- 1,818 engine sounds come out as `.xma`, and 227 reverbs as `.wav`. That's since 0.15.0. You can't replace them yet. ffmpeg turns an `.xma` into a `.wav`: `ffmpeg -i sound.xma sound.wav`.
- A change in `audio.rpf` makes a copy of that whole archive, which is about 28.5 GB. Check your free space first. [Loose files](loose-files.md) can avoid that.
