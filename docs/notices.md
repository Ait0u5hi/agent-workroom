# Notifications

The bell at the bottom of the left column, above Settings, lists what happened that you may want to know about,
newest first, with a count of what you have not read. On a phone the bell is also in the top bar. Each
notification opens what it tells of. They stay until you clear them, one at a time or all at once.

A notification is a pointer, not a decision: it never answers, moves or starts anything, and reading or clearing
one changes nothing else.

## What is told

| Kind | When | Opens |
|---|---|---|
| Ready for you | An item's turn ended and nothing more runs on it now. A step that waits for you says why; otherwise the notification shows the first line of what the agent said last. A quick chat says that the agent answered. An item its workflow brought to a final `done` step says it is done in its workflow, and that Finish is left. Later, the notification says where the item stands when that changed: merged, discarded, or done in its workflow with Finish left to do. | The item |
| Asks you | An agent asks a permission or a question. The notification says whether it still waits. | The item |
| Failed | An item's turn failed, with why. | The item |
| Interrupted | Workroom was stopped (or killed) while an item's turn ran, and its next start cut the turn there. Its work so far is kept; a follow-up goes on. | The item |
| Held for you | A message between agents is held for you ([messages.md](messages.md)). The notification says whether it is still held. | The item it was sent to |
| Budget | A budget passed its warning mark (once per budget and period, [budgets.md](budgets.md)). | The item whose turn passed it |
| New item | A schedule or a webhook made an item ([intake.md](intake.md)). | The item |
| What's new | Workroom was updated and has changes you will notice (see below). | The What's new window |
| Team chat | A team chat's round ended by itself: settled, stopped at its limit of answers, or an agent could not answer ([team-chats.md](team-chats.md)). Its agents' own chats tell nothing of their own. | The team chat |

Each is written once, where it happens, so a restart tells nothing again. One that tells of what is settled since
counts as read by itself: an ask answered, or cancelled when its turn was stopped or cut, and an item told ready,
failed, interrupted or made that has since been merged, discarded or set to work again. A turn you stopped yourself tells you
nothing. A notification about what you have open in front of you (the item's page, the team chat) counts as read
at once. Workroom keeps the newest 500.

## What's new

Workroom carries a short list of the changes a person notices, newest first, each with a date, a title, a few
words, a place to open it, and where things you knew have moved to (`crates/workroom/src/news.json`). The What's
new window lists it; it opens from the ··· menu beside Settings, and from its notification. After an update, the
first start tells what is new since the last start with one notification (one entry by its title, several as a
count with their titles). A new install is told nothing: everything there is new to you, and the first-run steps
show it. An install counts as new only while nothing was made or set in it (no project, item, team chat, account,
setting in the file or organization of your own), so one updated from before the list is told even with no item. The window never opens by itself. A change goes in the list when someone who used Workroom yesterday would
notice it today; fixes and inner changes stay in the changelog.

Browser notifications, turned on in Settings, are separate: they announce asks and ready items while the page is
open in a tab you are not looking at.

## The API

| Call | What it does |
|---|---|
| `GET /api/notices` | The notifications not cleared, newest first (at most 100): `kind`, `title`, `body`, `ts`, `read`, `open` (the page address it opens), `waiting` (for an ask or a held message: whether it still waits; otherwise null), `now` (for a ready item: `merged`, `discarded`, or `finish` with `into`, the base branch, when its workflow ended with Finish left; otherwise null); and `unread`, the count |
| `POST /api/notices/read` | Mark read: `{"ids": [N, ...]}` or `{"all": true}` |
| `POST /api/notices/clear` | Clear: the same body |
| `GET /api/news` | What's new: `entries`, newest first, each with `id`, `date`, `title`, `body`, `open` (a page address, or empty) and `moved` (`was`, `now`) |
