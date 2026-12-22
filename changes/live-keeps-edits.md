- Saving an edit while `mod live` runs keeps what the installed mods changed in the same entry. Before, their edits of
  that entry were gone from the game until `mod live` stopped.
- `mod live` now works on a mod that is installed too. The live folder takes the installed copy's place until you stop
  it, and an archive that only the installed copy changes is taken out of the mods folder until then. Before, a text
  patch that no longer found its text could stop `mod live` from starting.
- `mod live` stops and tells you to start it again when you install or uninstall a mod while it runs. Before, the next
  save could drop the new mod's edits, or fail with "cannot find the path" after an uninstall.
- The native app says "failed" or "stopped" when a job of the Changes tab ended that way. Before, it said "finished"
  whatever happened. It also keeps asking after one missed answer, and an old job's answer no longer shows on the next
  job.
