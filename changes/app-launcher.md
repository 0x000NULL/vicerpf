- `vicerpf gui --serve --ask-launcher`: for a program that starts the server and asks for the launcher itself. Nothing goes into a
  mods folder before a launcher is picked, and each change names the folder the program shows. Plain `--serve` works as before.
- The native app (app/, not in the release zips) asks which launcher you play with, before it changes a mods folder. Before
  this, it put mods into VIctory's folder without saying so.
