# Notifications

The bell at the bottom of the left column, above Settings, lists what happened that you may want to know about,
newest first, with a count of what you have not read. On a phone the bell is also in the top bar. Each
notification opens what it tells of. They stay until you clear them, one at a time or all at once.

A notification is a pointer, not a decision: it never answers, moves or starts anything, and reading or clearing
one changes nothing else.

## What is told

| Kind | When | Opens |
|---|---|---|
| Ready for you | An item's turn ended and nothing more runs on it now. A step that waits for you says why; otherwise the notification shows the first line of what the agent said last. A quick chat says that the agent answered. | The item |
| Asks you | An agent asks a permission or a question. The notification says whether it still waits. | The item |
| Failed | An item's turn failed, with why. | The item |
| Held for you | A message between agents is held for you ([messages.md](messages.md)). The notification says whether it is still held. | The item it was sent to |
| Budget | A budget passed its warning mark (once per budget and period, [budgets.md](budgets.md)). | The item whose turn passed it |
| New item | A schedule or a webhook made an item ([intake.md](intake.md)). | The item |
| Team chat | A team chat's round ended by itself: settled, stopped at its limit of answers, or an agent could not answer ([team-chats.md](team-chats.md)). Its agents' own chats tell nothing of their own. | The team chat |

Each is written once, where it happens, so a restart tells nothing again. A turn you stopped yourself tells you
nothing. A notification about what you have open in front of you (the item's page, the team chat) counts as read
at once. Workroom keeps the newest 500.

Browser notifications, turned on in Settings, are separate: they announce asks and ready items while the page is
open in a tab you are not looking at.

## The API

| Call | What it does |
|---|---|
| `GET /api/notices` | The notifications not cleared, newest first (at most 100): `kind`, `title`, `body`, `ts`, `read`, `open` (the page address it opens), `waiting` (for an ask or a held message: whether it still waits; otherwise null); and `unread`, the count |
| `POST /api/notices/read` | Mark read: `{"ids": [N, ...]}` or `{"all": true}` |
| `POST /api/notices/clear` | Clear: the same body |
