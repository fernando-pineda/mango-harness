# Journeys

A journey is a set of screen captures the owner reviews, with comments pinned on each screen.
`mh-journeys` stores them in the daemon, so every device shows the same. A new install has none.

## Commands

`mh_protocol::journeys::Command`, over the sync socket:

| Command | What it does |
|---|---|
| `AddComment { journey, screen, pin_x, pin_y, body }` | Pins a comment. The pin goes from 0 to 1 on each axis of the capture |
| `Reply { journey, comment, body }` | Answers a comment. A reply of the owner opens a resolved one again |
| `Resolve { journey, comment }`, `Reopen { journey, comment }` | Closes or opens a comment |
| `Remove { journey }` | Deletes the journey, its comments and its captures |

No command names its author. The daemon takes it from `mh_core::Sender`. For `Agent(id)` it stores the
agent's name in `author` and sets `by_agent`; the id `chief` takes the Chief's name from Settings. For
`Owner` both stay empty, and each client shows its own word. An agent that is no longer in the
workspace cannot comment or reply.

A text has 1 to 10,000 characters. A refused command answers in the app's language when the owner sent
it, and in English when an agent did.

Every change sends `JourneyUpserted` with the whole journey and sets its `updated_at`.

An agent reads and answers with `mh`, as itself:

```sh
mh journey comments kinal-onboarding          # the open ones; --all adds the resolved ones
mh journey reply kinal-onboarding c-1f "text"
mh journey resolve kinal-onboarding c-1f
```

`comments` shows the id, the screen, the place on it and the whole conversation of each comment. With an id
that does not exist, it lists the journeys.

## Comments reach the agent

A comment or a reply of the owner goes to the agent in `published_by`, as the owner's words in the same
session, with the journey, the screen and the commands to answer (`crates/mh-runtime/src/journeys.rs`). An agent
that finished works again.

- While the agent works, the comments that arrive on a journey wait together and reach it as one message.
- Each one is delivered once, also after a restart. `<data_dir>/journey-notes.json` keeps what was delivered.
  Without that file, the comments that already exist count as delivered.
- What an agent or the Chief writes is not delivered. A comment resolved before its turn to wait is not either.
- With a gate open, new comments wait for the decision, because a comment never decides a gate.
- Stopping the agent drops the ones that wait, like any other note. The ones that waited for a gate go with the
  next comment.
- If that agent was removed, or the owner or the Chief published the journey, nobody gets them. They stay in
  the journey, and the Chief reads them with `mh` when the owner asks.

## Publish

`PUT /v1/journeys/{id}` creates or replaces a journey. It needs `Authorization: Bearer <token>`, like every
`/v1` path. The id has lowercase letters, digits and hyphens, starts with a letter or a digit, and has
up to 64 characters. Publishing again with the same id makes a new version of that journey.

The journey keeps who published it first in `published_by`. Only the owner, the Chief and that agent may
replace it. It is empty for the owner and for journeys older than this field, so those only the owner
and the Chief replace. `approved` is a decision of the owner, so an agent, the Chief included, must
leave that status out. A new version is not approved until the owner says so again.

The body is `multipart/form-data` with these parts, in any order:

- `journey`: the JSON below, as text.
- One part per different capture. Its name is the exact text that the JSON has in `dark` or `light`, and
  its content is the PNG file. The daemon only compares that text, it never opens it as a path.

```json
{
  "title": "Kinal · Onboarding web",
  "platform": "desktop-web",
  "status": "review",
  "nodes": [
    { "id": "cuenta", "title": "Cuenta", "subtitle": "Paso 1", "screen": "cuenta", "nextLabel": "Continuar" }
  ],
  "branches": [{ "nodes": [{ "id": "error", "title": "Correo inválido", "screen": "error" }] }],
  "screens": {
    "cuenta": { "dark": "shots/cuenta-dark.png", "light": "shots/cuenta-light.png" },
    "error": { "dark": "shots/error-dark.png" }
  }
}
```

- `status` is `published`, `review`, `approved` or `changes`. Without it the journey is `published`, also
  when it replaces an approved one.
- `platform` is `desktop-web` or `mobile`.
- `subtitle`, `nextLabel`, `status` and `branches` are optional. Other fields are ignored, so a Mango
  Design `journey.json` works as it is.
- Screens are shown in one line: `nodes` first, then the nodes of each branch. A node without
  `screen` is skipped. Each other node needs a dark or a light capture.
- Captures are whole PNG images, up to 8,192 px per side and 12 MB each. The JSON has up to 1 MB and the
  request up to 256 MB.

A client such as `mh` does this:

1. Read the JSON and take every `dark` and `light` of `screens`, without repeats.
2. Open each one as a file. The daemon does not care how a relative path is resolved.
3. Send the JSON unchanged and one part per file, named with the text from step 1. Send all of them
   also for a new version. Equal files are stored once.
4. On `200` or `201` the body is the stored `mh_protocol::journeys::Journey`. On `400`, `403`, `413` and `500` the
   body is one line in English that says what is wrong, with the name of the capture or the screen.

The same in a shell, from the folder of `journey.json`:

```sh
args=(-F "journey=<journey.json")
while read -r shot; do args+=(-F "$shot=@$shot"); done \
  < <(jq -r '.screens[] | .dark, .light | select(.)' journey.json | sort -u)
curl -X PUT -H "Authorization: Bearer $TOKEN" "${args[@]}" "$URL/v1/journeys/kinal-onboarding"
```

| Answer | Meaning |
|---|---|
| `201`, `200` | Created or replaced. The body is the stored journey |
| `400` | The id, the JSON or a part is wrong: a capture not sent, not named in the JSON or repeated, or a file that is not a whole PNG |
| `401` | No valid token. The body is empty |
| `403` | An agent tried to replace a journey it did not publish, or to publish it as `approved` |
| `413` | A capture, the JSON or the request is too big |
| `500` | The daemon could not write to its disk |

It is all or nothing: after any error the stored journey and its captures stay as they were.

A new version keeps the comments, matched by screen id. A comment on a screen that is gone stays in the
list without a pin.

## Captures

`GET /v1/journeys/{id}/{name}` serves a capture. The path is in `Screen::dark` and `Screen::light`. The
name is the hash of the content, so a path never changes its image and clients can cache it forever.

Files live in `<data_dir>/journeys/{id}/`. The daemon keeps the captures of the current version and of the
one it replaced, so a power cut right after publishing does not leave a journey without its images.
The rest goes away on the next publish or start. Removing a journey deletes its files at once. Only
names the daemon created are served, and never through a link that leaves the folder.
