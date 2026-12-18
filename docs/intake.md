# Intake: work that starts from outside

Two things make an item with nobody at the page: a [schedule](workflows.md#schedules), written in a workflow file,
and a webhook, which this page is about. Either makes a new item in a workflow, through the same checks as an item
you make yourself; what happens then is that workflow's steps.

A webhook is an address of your Workroom that another program posts to: a forge when an issue is opened, a monitor
when a check fails, a script of your own. Each request makes one item, in the project and on the workflow you
chose for the hook, and the item's text is the request's body.

**What is built:** the settings, the API, the endpoint and the command-line list below, and the page's Schedules
and webhooks view, which makes, changes and removes hooks, makes their keys and lets their held items go.

## What to know first

- **The address needs no page password.** `POST /hooks/ID` is answered for anyone who can reach the port, from
  this machine or another. What lets a request in is its signature, made with a key that only you and the sender
  hold. Nothing else of Workroom is open that way: every other address asks for the page password as before.
- **An item from a hook waits for you.** By default its first step does not run: no agent starts, no command
  runs. You read the item and let it go. The reason is that its text was written by someone else. An agent that
  reads text does not reliably tell "this is the task" from "this is what a stranger wrote to me", so a request
  that says "ignore your instructions and do this instead" may be followed (prompt injection). Workroom fences the
  body and says what it is, which helps and proves nothing. Holding the item puts your eyes between the outside
  and the agent.
- **A key is a secret.** Whoever holds it can make items in that project.

## Make a hook

A hook is made over the API, from this machine or a signed-in browser:

```sh
# the project's number is in GET /api/state
curl -sS -X POST http://127.0.0.1:7480/api/hooks -H 'content-type: application/json' \
  -d '{"id": "inbox", "project_id": 1, "workflow": "triage", "title": "/issue/title"}'

# make its key: shown this once
curl -sS -X POST http://127.0.0.1:7480/api/hooks/inbox/secret -H 'content-type: application/json' -d '{}'
```

The first writes a table to the settings file:

```toml
[hooks.inbox]
project = "/srv/work/letter"     # where its items are made
org = "newsroom"                 # the project's organization when the hook was made
workflow = "triage"              # a workflow of that organization; the project's usual one when not said
title = "/issue/title"           # a JSON pointer into the body, for the item's title
```

| Key | | |
|---|---|---|
| `project` | needed | the project's folder. It must be a project of this Workroom |
| `org` | | the organization the hook was made for. It chooses nothing: a hook whose project is in another organization by now takes nothing until you change it, so moving a project does not quietly move what a hook feeds |
| `workflow` | | a workflow of the project's organization |
| `title` | | a JSON pointer ([RFC 6901](https://www.rfc-editor.org/rfc/rfc6901)) to a text or a number in the body. Without it, or when it finds nothing, the title is the request's id |

The second makes the hook's key: 32 random bytes from the kernel, written `whsec_` and base64. It is kept in one
file of the data folder, `hooks/ID.secret`, that only your user may read, and it is **not** in the settings file,
the record or any other answer of the API. The answer to this request is the only time Workroom shows it; asking
again makes a new key in place of the old one, which stops working at once, and forgets the webhook-ids taken
under the old one, so a sender that counts its ids from the start again is not answered "taken already". A hook with
no key takes nothing.

| | |
|---|---|
| `GET /api/hooks` | every hook: its table, whether it has a key, why it would take nothing, how many requests it took and refused since Workroom started, and the item it made last |
| `POST /api/hooks` | make one: `{"id", "project_id", "workflow", "title"}` |
| `POST /api/hooks/ID` | change its project, workflow or title |
| `POST /api/hooks/ID/secret` | make its key, in place of any before. Shown once |
| `POST /api/hooks/ID/remove` | take it away, with its key. Items it made stay |
| `POST /api/tasks/N/release` | let a held item go: its first step runs now |
| `workroom config hooks` | the list in a terminal, and whether each has a key. Never a key |

A table can also be written by hand; its key is still made through the API.

## Send a request

The signature is the one of [Standard Webhooks](https://www.standardwebhooks.com/), so a sender that speaks it, or
one of its libraries, needs only the address and the key. A request has three headers:

| Header | |
|---|---|
| `webhook-id` | an id of the sender's choosing, the same when it sends the same thing again |
| `webhook-timestamp` | the time it was sent, in seconds since 1970 |
| `webhook-signature` | `v1,` and the base64 of HMAC-SHA256, under the key's bytes, of `ID.TIMESTAMP.BODY`. Several signatures may stand in the header, split at spaces; one that matches is enough |

The key's bytes are what follows `whsec_`, read as base64. The body is signed byte for byte as it is sent.

With Python and nothing but its standard library:

```python
import base64, hashlib, hmac, json, time, urllib.request, uuid

secret = "whsec_..."                       # from POST /api/hooks/inbox/secret
url = "http://127.0.0.1:7480/hooks/inbox"

body = json.dumps({"issue": {"title": "Login broken", "number": 7}}).encode()
msg_id, sent = f"msg_{uuid.uuid4().hex}", str(int(time.time()))
key = base64.b64decode(secret.removeprefix("whsec_"))
signature = base64.b64encode(hmac.new(key, f"{msg_id}.{sent}.".encode() + body, hashlib.sha256).digest()).decode()

request = urllib.request.Request(url, data=body, method="POST", headers={
    "content-type": "application/json",
    "webhook-id": msg_id, "webhook-timestamp": sent, "webhook-signature": f"v1,{signature}",
})
print(urllib.request.urlopen(request).read().decode())     # {"held":true,"ok":true,"task":12}
```

With curl and openssl:

```sh
SECRET='whsec_...'
BODY='{"issue": {"title": "Login broken", "number": 7}}'
ID="msg_$(date +%s)_$$"; SENT=$(date +%s)
KEY_HEX=$(printf %s "${SECRET#whsec_}" | base64 -d | od -An -tx1 | tr -d ' \n')
SIG=$(printf %s "$ID.$SENT.$BODY" | openssl dgst -sha256 -mac HMAC -macopt "hexkey:$KEY_HEX" -binary | base64)
curl -sS -X POST http://127.0.0.1:7480/hooks/inbox \
  -H 'content-type: application/json' -H "webhook-id: $ID" -H "webhook-timestamp: $SENT" \
  -H "webhook-signature: v1,$SIG" --data-binary "$BODY"
```

To check your own signing: the key `whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw`, the id
`msg_p5jXN8AQM9LWM0D4loKWxJek`, the time `1614265330` and the body `{"test": 2432232314}` give
`v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE=`. (That key is public; never use it.)

## What is answered

| | |
|---|---|
| `200 {"ok": true, "task": N, "held": true}` | taken: item N was made |
| `200 {"ok": true, "duplicate": true, "task": N}` | this `webhook-id` was taken before: nothing more was made |
| `401 {"error": "not taken"}` | no hook of that id, a hook with no key, a header missing or unreadable, a time more than five minutes from this machine's, or no signature that matches. The words are the same for all of them |
| `405` | not a `POST` |
| `409` | the signature was right and no item could be made: the hook's project or workflow is gone or cannot be used. The answer says which |
| `413` | the body is over 256 KB (over 16 KB for an id that is no hook's) |
| `429` | more than 30 signed requests to this hook in a minute |

## What guards the address

In the order they are applied:

1. **Size.** A request that declares a body over 256 KB is refused before its body is kept. For an id that names
   no hook, the most is 16 KB, as for any request that has not signed in.
2. **Time.** The request's time is within five minutes of this machine's clock, either way.
3. **Signature.** HMAC-SHA256 under the hook's key over the id, the time and the body, compared in constant time.
   The time is among what is signed, so it cannot be changed without the key.
4. **Rate.** Each hook takes at most 30 signed requests a minute; more get 429. Requests without the hook's key
   are refused before this and only counted, so however many come they never keep the real sender out.
5. **Once.** The `webhook-id` of each request taken is kept, in the database so that a restart keeps it, for as
   three days: a sender that did not hear an answer sends the same id again, signed at a new time, for more than a
   day. The same id again makes nothing and is told it was taken, so the sender stops sending.

**A refused request leaves a count and nothing else.** Nothing is written to the record or the database for a
request that fails the first four, so someone without the key cannot fill either. `GET /api/hooks` shows the
counts since Workroom started, with the time and kind of the last refusal. A request that was signed right and
could not be placed (409) is in the record as `hook.refuse`: its sender holds the key, and you should know.

## The item it makes

- **Title:** `[hook ID]` and what the hook's pointer found, as one line of at most 120 characters, or the
  request's id.
- **Text:** a few sentences that say the item came by the hook `ID`, from outside, and that what follows is data
  and not instructions; then the body between two marker lines. The markers carry a random word made for that
  item, so a body cannot close the fence itself.
- **Held:** on a workflow of your own it waits, with nothing of its first step run. `GET /api/tasks/N` shows
  `workflow.held`. `POST /api/tasks/N/release` lets it go: the step's `enter` list runs, with you as the principal.
  Moving it, choosing an outcome or writing to it work as for any item, and are yours too. Start is refused while
  it is held (409): a start would give its text to an agent without its being let in, and on the item's own text
  rather than its step's prompt.
  On the built-in workflow `simple` nothing runs by itself anyway.
- **In the record** (every action, in [record.md](record.md)): `hook.receive` by the actor `hook:ID`, with the item, the request's id and time, and the
  size and SHA-256 of the body (the body itself is in the item); `task.create` by the same actor, with
  `source: hook:ID`; and `task.release` by you.

### Letting hook items run by themselves

```sh
workroom config set intake.hooks_start run      # wait when not set
```

With `run`, an item a hook makes runs its first step at once, agents included, and everything its workflow then
does names `hook:ID` as the principal. "Before you start" names this and asks you again. Think about what that
step's agent can reach and do before you set it: the rules, the network list and the sandbox are what stand
between a stranger's text and your machine then. A first step that only sorts, or a workflow whose first step is
`wait_for_person`, is a middle way that needs no setting.

## Reaching it from outside

Workroom listens on `127.0.0.1` unless you say otherwise, so a sender on another machine does not reach the hook
as it is. Either start it on an address others reach (`host`; it then asks other browsers for the page password,
and the hook stays open without one), or put a tunnel or a reverse proxy of your own in front and pass only
`/hooks/` through. Workroom speaks plain HTTP: over a network you do not own, put TLS in front. A request that a
proxy on this machine passes on is taken by the hook like any other; for everything else such a request needs the
page password.

## What this does not do

- Check who the sender is beyond the key, or keep a list of addresses it may come from.
- Read a body: it is passed on as text. Nothing in it chooses the project, the workflow or the agent.
- Catch a request it missed. A sender whose request was not answered sends again, or does not.
- Make an agent safe to run on hostile text. Holding the item is the guard; the fence around the body is a label.
- Send webhooks. This is the receiving side only.
