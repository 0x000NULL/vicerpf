# Report a security problem

Please don't open a public issue for a security problem. Others could use it before there's a fix.

## Where to report it

1. Open [a private report](https://github.com/0x000NULL/vicerpf/security/advisories/new). You need a free GitHub account.
   You can also get there from the **Security** tab of this repository, with **Report a vulnerability**.
2. Fill in the title and the description, and send it. It isn't public.

Is it in the mod loader? Use [its own private report](https://github.com/0x000NULL/vicerpf-modloader/security/advisories/new).

## What to put in it

- Your vicerpf version, and which part it is: the window, the command line, the Rust crate, the Python module or the MCP
  server. `vicerpf --version` prints the version.
- What somebody could do with the problem, and what they need for it. For example, a mod that the player has to install.
- The steps to see it, one by one, with the command you ran and a small example file if you have one.
- Your system: Windows, Linux or macOS.
- Whether it's already public somewhere, with the link.

Please try [the newest release](https://github.com/0x000NULL/vicerpf/releases/latest) first. Fixes only go into new
releases. Leave out game files and keys.

## What belongs here

- A mod or an archive that makes vicerpf write, change or delete files where it shouldn't.
- A file that runs code when vicerpf only reads it.
- Anything else that lets somebody do something on a player's PC that they shouldn't be able to do.

A crash, a wrong result or a mod that doesn't work is a normal [issue](https://github.com/0x000NULL/vicerpf/issues).
[A mod doesn't work](docs/wiki/mod-problems.md) says what to send. Not sure which one it is? Use the private report.
