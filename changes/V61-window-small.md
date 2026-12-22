- A staged whole file can't be removed while an XML edit made after it is staged. That edit holds all the file's values, so a
  build would still put them in. The window says to remove the edit first.
- In the native app (app/) a job that failed says so, with its exit code. Before, it said "finished". A job no longer stays on
  "running" in the app or the window when one request for its log fails.
- The open editor loads again when you replace or remove its staged file. Text you typed and did not stage stays, and a message
  says that the staged file changed.
- A text table's .json that has a label twice is refused, and the message names the label. Before, the last text won.
- An entry shown only by its hash and a file put into the work folder by the entry's name are now taken as the same entry, and
  the other way round.
