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

## Speech and the face

Most spoken lines carry the face animation for that line inside the `.awc`. vicerpf keeps it as it is when you replace the sound. It can't change its length, make a new one, or write it out as a file.

In most lines the face animation is about 0.4 seconds longer than the game's sound. So start your speech where the original starts, and keep it about as long. If your line is longer than the animation, there's no face movement stored for the rest. We haven't checked in the game what the face does then.

The cutscene packs we looked at have no face animation in them. A cutscene's faces are in its `.zad` files, in the animations with `face_q8` in their name. [`convert`](convert.md) writes those as numbers in a `.json`, but you can't put that `.json` back.

## Packs that have to keep their size

The game loads some packs whole, like `hud.awc`. Those can't get bigger. Use a `.wav`, `.ogg`, `.flac` or `.mp3` that's as long as the old sound or shorter, and vicerpf fits it to the old size. A longer sound is refused, and the message says so. We haven't tried a sound fitted this way in the game yet.

In versions up to 0.17.0, a sound of the same length can be refused too. An `.opus` file goes in as it is, so it's also refused when its size differs. For both, make the `.opus` file yourself, as long as the game's sound and with a fixed bitrate:

```bat
ffmpeg -i in.wav -c:a libopus -b:a 64k -vbr off -frame_duration 20 out.opus
```

Change `64k` until your file is about as big as the `.opus` you took out, then run `mod check` again. In `hud.awc`, 64k fit a 13.6 second stereo sound and 32k fit a 1.5 second mono one. We only tried this with `mod check`, not in the game.

## Music

A song has one file for each channel. Replace all of them, or your sound only plays in some channels.

## Add a sound

A file called `new_<name>.wav` adds a sound to the pack. The game only plays it when its sound metadata names it, and `mod check` reminds you of that.

## Limits

- Some packs are loaded whole and can't get bigger: 746 of 5,125. A longer or new sound in one of those is refused. [This is what fits](#packs-that-have-to-keep-their-size).
- The face animation of a spoken line stays the original one. [What that means for your line](#speech-and-the-face).
- 1,818 engine sounds come out as `.xma`, and 227 reverbs as `.wav`. That's since 0.15.0. You can't replace them yet. ffmpeg turns an `.xma` into a `.wav`: `ffmpeg -i sound.xma sound.wav`.
- A change in `audio.rpf` makes a copy of that whole archive, which is about 28.5 GB. Check your free space first. [Loose files](loose-files.md) can avoid that.
