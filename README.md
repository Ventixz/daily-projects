# daily-projects

One project a day, picked from
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).

## How it works

A scheduled Claude Code routine runs every day at 1:00 PM (UTC+8). It picks a tutorial
from the list, builds the project in a new dated folder, writes up what it teaches, and
opens a pull request. Commits go out under my GitHub account, but the code and write-ups
in the dated folders are written by the routine, not by me.

## Project folders

Each folder is named `YYYY-MM-DD-language-project` and stands on its own, with its own
build files and tests. Start with its `LEARNING.md`:

- the tutorial it follows, and where the build differs from it
- how to run the project and its tests
- the ideas the project teaches

[HISTORY.md](HISTORY.md) lists every project by date, with a link to each folder.

## License

MIT, see [LICENSE](LICENSE). Upstream attribution is in [NOTICE](NOTICE). The tutorials
themselves belong to their authors.
