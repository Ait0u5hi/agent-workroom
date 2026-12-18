# Budgets

A budget is a limit you set on what your agents use: dollars, tokens or turns, for an account, an organization, a
workflow, or each work item. Workroom counts what the agent programs themselves report, checks your budgets before
each turn starts, and does nothing else with them: it never picks a cheaper model, never moves work to another
account, and never ends a turn that is running.

Two parts:

- **The meter**: one row for every turn of an agent, with what its program said the turn used.
- **Budgets**: tables of the settings file, each checked against the meter when a turn is about to start.

**What is built so far.** The meter, budgets in the settings file and over the API, the check before each turn,
`workroom usage`, a line for each budget in `workroom doctor`, and the page's Usage and budgets view, which shows
the meter added up and adds, changes and removes budgets. **What is not built yet:** a per-item limit written in an
organization's own files.

## The meter

Every turn of an agent gets a row when it starts, and the row is filled when the turn ends: the item, its project,
organization, workflow and step, the account the turn ran as, who started it, the model, tokens in and out, tokens
read from and written to the cache, and a cost in US dollars. The same numbers are in the record, in the `usage`
of the turn's `turn.end` entry.

**Workroom has no price list and works out no price.** A number is in the meter only when the program reported
it. What a program did not report is stored as unknown, with the reason in words, and is never counted as 0.

The same rule holds wherever a cost is shown, not only in the meter: a turn's row in an item's view (`turns`), its
session, the `result` event of the conversation, `cost_usd` of the record's `turn.end` and the item's total in
`GET /api/state` are `null` when the program reported no cost that Workroom keeps, with `no_cost` beside it saying
why. The page then shows no amount: the item's details say "Cost: not known". Tokens are kept as reported.

What each program reports (read from their documentation on 2026-12-15):

| Program | Tokens | Cost in US dollars |
|---|---|---|
| Claude Code, signed in | The `usage` of its `result` message: `input_tokens`, `output_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`. It is of that one answer, and of the main conversation only: tokens its subagents used are not in it. A turn with several answers is added up | `total_cost_usd` of the `result` message. It is the conversation's total so far, so the turn's share is what was added since the turn before. **It is Claude Code's own estimate**, worked out on your machine from the price list built into the program; on a subscription it is what the same use would cost at list prices, not what you are billed |
| Claude Code on a [model server of your own](agents.md#local-models) | As above | Unknown. Claude Code's estimate is from Anthropic's price list, which says nothing about your server, so it is not kept |
| Antigravity CLI, Copilot CLI, another ACP agent | Unknown. The settled part of the Agent Client Protocol says how full the conversation is (`usage_update`: `used` of `size`), not what a turn used. Token counts for a turn are a draft of the protocol that Workroom does not ask for | Only when the agent sends one: `cost` in a `usage_update` is optional (`amount` and `currency`, the conversation's total so far). A cost in `USD` is metered like Claude Code's total. A cost in another unit, such as credits, is unknown: Workroom converts nothing. Neither program's documentation says it sends one; Copilot's own accounting is in AI credits, and Antigravity's is a plan quota ([what each account says of its own use](agents.md#accounts)) |
| Any program, in a turn that failed before its result, or that was running when Workroom was stopped | Unknown | Unknown |

A turn that ran before this version is not in the meter: the meter starts empty.

`GET /api/usage?by=account|org|item|model|day&since=DAY&tz=ZONE` adds the meter up (`since` is a day as `2026-12-01`
or seconds since 1970; without it, this month). `tz` is the time zone whose calendar the day of `since` and the days
of `by=day` are in, by its name in the system's time zone database (`Europe/Berlin`); without it, the machine's own,
and the machine's own too for a name this machine's database does not have (an older one, or none), which the answer
names as `tz_unknown`. The page sends the browser's, so its days are the person's own; the answer says the zone it
counted in (`tz`). By `model` is by the last model: the model of the turn's last answer, as
the program said it, with the whole turn's cost and tokens under it. A turn whose answers used more than one model (a
fallback, a subagent's) is not split between them: Claude Code's result does name each model's share (`modelUsage`),
but as totals of the whole conversation and with its subagents in them, while the meter's tokens are of each answer of
the main conversation, so the two would not add up. The page and `workroom usage` call this grouping the last model. A
turn that said none (one still running, or one that failed first) is under an empty name. Each row has `turns`, `cost_usd`, the four token sums, and beside them
`turns_without_cost` and `turns_without_tokens`: a sum is of what was reported, and a row where nothing was
reported has `null`, not 0. `workroom usage [--by ...] [--since DAY] [--json] [--home DIR]` prints the same as a
short table, with your budgets under it; it reads the data folder and needs no running Workroom.

## A budget

Budgets are in the [settings file](first-run.md), which is your machine's and not an organization's, because they
are about your money. Each is a table named by a short id:

```toml
[budgets.claude-month]
scope = "account:claude"
measure = "usd"
limit = 50
period = "month"
tz = "Europe/Berlin"
warn_at = 80
```

| Key | Values |
|---|---|
| `scope` | `account:ID`: every turn that ran as that account (an account of the file, or a program's own login by its word: `claude`, `copilot`, `antigravity`). `org:ID`: every turn on an item of that organization (`org:default` is the built-in one). `workflow:ORG/ID`: every turn on an item that is on that workflow. `item`: each work item by itself; the limit holds for every item, and each is counted alone |
| `measure` | `usd`: the cost the program reported. `tokens`: every token it reported for the turn, in, out, read from the cache and written to it, added up. `turns`: turns of an agent, whatever they used |
| `limit` | A number above 0; a whole number for `tokens` and `turns` |
| `period` | `day`, `week`, `month` or `total`. A day starts at midnight, a week on Monday, a month on its first day. `total` has no period: everything since the meter began |
| `tz` | The time zone the calendar periods are in, by its name in the system's time zone database (`Europe/Berlin`, `UTC`). Left out: the machine's own. A day in which the clocks change is 23 or 25 hours long |
| `warn_at` | A percent from 1 to 100, 80 when left out. 100 warns of nothing before the limit |

A turn belongs to the period it started in. A file with a budget that cannot be read (a limit that is not a
number, a scope that is none of the four) is refused as a whole, as with any other setting: a typo is not read as
no limit. A running Workroom that finds its file in that state keeps the budgets it had and says so.

A budget in `usd` for an account that runs Claude Code on a model server of your own is refused when it is added or
changed, on the page and over the API: such a server has no price, so no cost is kept for its turns and the budget
could never count one. Count its `turns` or `tokens` instead. (An ACP program's cost is optional, so a budget in
`usd` for one is saved, and says when it cannot count.) The page's form starts on turns for such an account.

## What happens before a turn

Every turn of an agent starts in one place, whoever asks for it: your message, a workflow's `start_agent`, or
Workroom's own second try after a lost sign-in. There, each budget whose scope counts the turn is asked:

- **At or past its limit: the turn does not start.** The request is answered with 409 and the reason: which
  budget, how much it has counted, and until when. The refusal is shown on the item and written to the record
  (`budget.stop`). When a workflow asked, its item is flagged and waits for you, as for any agent that could not
  be started ([workflows.md](workflows.md#how-a-workflow-runs)).
- **Past `warn_at`: the turn starts**, and the item is told once in the budget's period, and the record with it
  (`budget.warn`). For an `item` budget, once for each item.
- **The turn cannot be measured: it starts, and the budget says so.** A budget in `usd` or `tokens` whose turn
  runs a program that reports none (the table above) cannot count that turn. It does not refuse it, and it does
  not count it as 0: the item is told once in the period that this budget cannot count the turn and why
  (`budget.unmeasured`), and `GET /api/budgets` lists such turns under `unmeasured`. What *was* reported still
  counts: an organization's budget that is past its limit by its Claude Code turns alone refuses every turn it
  counts. To limit an agent that reports nothing, use `measure = "turns"`, which can always be counted.

**A running turn is never ended for a budget.** The check is at the start only. Ending a turn in the middle
throws away work that is already paid for and can leave files half written, and what a turn costs is only known
when its program reports it at the end. So a budget can be passed: by the turn that takes it over its limit, and by
turns of other items that were running at that moment. The next turn is the one that is refused.

A command of a workflow (`run_command`) is not a turn: it calls no model. No budget counts it, not one in `turns`
either. Nor does a turn whose program never started, because the sandbox refused it or ended first: its row in
the meter has the state `not_started`.

## Going on past a stop

A turn that a budget refuses is answered with 409. `error` holds the words for a person: which budget, what was
counted, and that you can raise its limit or allow more turns. The requests for a program that calls the API are
beside it, not in the words: `api.allow_more_turns` and `api.raise_limit`. The note on the item has the same
under `budget.api`.

Only you lift a stop:

- `POST /api/budgets/ID/allow {"turns": 3}` lets three more turns that the budget counts start in the period it
  is in now (for an `item` budget, add `"item": N`). It is in the record (`budget.allow`), and so is each turn that
  uses one (`budget.pass`). A turn that uses one and whose program then never starts (`not_started`, above) gives
  it back, and says so on the item and in the record (`budget.return`). Then send your message again, or move the
  item again.
- Or raise the limit: `POST /api/budgets/ID {"limit": 80}`, or in the file. It holds from the next turn, with no
  restart.

## The API

| Request | What it does |
|---|---|
| `GET /api/budgets` | Each budget with `spent`, `limit`, `percent`, `state` (`ok`, `warn`, `stopped`, or `allowed` when turns you allowed are left), `turns`, `period_start` and `period_end` (seconds since 1970, and as text), `allowed_turns_left`, and `unmeasured`: the turns it counts that reported nothing of its measure, by account, with why. `spent` and `percent` are `null` when nothing at all was reported. `cannot_measure` is there when the budget is for an account whose program is not expected to report its measure. An `item` budget has `items` instead, each item with its own numbers. Beside the list, `cannot` says for each account offered for tasks why `usd` or `tokens` cannot count its turns (`null` when they can), and `usd_refused` when a budget in dollars for it is refused |
| `POST /api/budgets` | Add one: `{"id", "scope", "measure", "limit", "period", "tz", "warn_at"}` |
| `POST /api/budgets/ID` | Change one; a key left out stays as it is |
| `POST /api/budgets/ID/remove` | Take one out of the file. The meter keeps what it counted |
| `POST /api/budgets/ID/allow` | `{"turns": N}`: let N more turns start past the limit in this period |
| `GET /api/usage` | The meter, added up (above) |

In the record ([record.md](record.md) lists every action): `settings.budget.add`, `settings.budget.change` and `settings.budget.remove` and `budget.allow` by
`person`; `budget.warn`, `budget.stop`, `budget.pass` and `budget.unmeasured` by `workroom`, each with the budget,
what it had counted, its limit and period, the account, and who asked for the turn; and `budget.return` by
`workroom`, with the budget, its period, the turn whose program never started and the allowed turns left.

`workroom doctor` lists each budget, and warns of one in `usd` or `tokens` on an account whose program may not
report that.

## What a budget is not

- **Not a bill.** The dollars are what the agent programs report, and Claude Code's are its own estimate. What
  you are charged is between you and whoever you pay.
- **Not a hard cap.** A turn that has started runs to its end, and several items can have a turn running at once.
- **Not a plan's quota.** How much of a subscription is left is the program's to say
  ([agents.md](agents.md#accounts)); Workroom does not act on it.
- **Not checked for the page's own questions.** Asking a program for its version, its sign-in or its models calls
  no model and is not a turn.

## Checked so far

With stand-ins for the agent programs (`make test-flow`, the part `budgets`): the meter's rows, the warning once
in a period, the stop for a person's message and for a workflow's `start_agent`, allowed turns, a raised limit, a
budget for each item, and an ACP agent that reports no cost, a cost in another unit, and a cost in dollars. Period
arithmetic (month ends, time zones, days in which the clocks change) is in the unit tests. Not checked: any of it
against a real agent program's numbers.
