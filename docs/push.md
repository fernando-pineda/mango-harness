# Notifications

The daemon decides what to tell the owner and sends it to a small relay, which holds the Apple key and
passes it on to Apple. The phone shows a rounded Communication Notification card with the sender's real
avatar on the left, a localized `"<Name> needs you"` / `"<Name> te necesita"` title, and a short message
body.

```
daemon (crates/mh-push)  --https, bearer token-->  relay (crates/mh-push-relay)  --APNs-->  iPhone
```

## What is notified

| Event | Notification |
|---|---|
| An agent opens a gate | `"<Agent> needs you"` / `"<Agent> te necesita"` and the gate title, with the agent's avatar. Opens that agent |
| The Chief finishes or fails a reply | `"<Chief> needs you"` / `"<Chief> te necesita"` and the reply or failure, with the Chief's avatar. Opens the Chief chat |
| A turn of the Chief that an agent started ends with text for the owner | Same as a Chief reply |
| A persistent bot finishes or fails a direct reply (with `bot.notifications` enabled) | `"<Bot> needs you"` / `"<Bot> te necesita"` and the reply or failure, with the bot's full avatar (`shape`, `color`, `expression`). Opens that bot's chat |
| A relevant bot message in a Bot Group (with `group.notifications` and `bot.notifications` enabled) | `"<Bot> needs you"` / `"<Bot> te necesita"` and `"<Group> · <message>"`, with the bot's full avatar. Opens that bot group's chat |

Never:
- Raw reports of deployed agents, agents that finish or wait, stopped turns, empty replies and app updates.
- `[NO_REPLY]` / `NO_REPLY` bot responses.
- Internal bot-to-bot noise in Bot Groups: leading `@<other_bot>` handoffs, `[Internal]` / `[Handoff]`
  markers, intermediate non-supervisor chatter when a group has an active supervisor (except scheduled tasks
  explicitly assigned without the supervisor), or mirrored direct-chat copies of group turns.
- Scheduled task runs whose task has `notify = false`.
- Bots with `bot.notifications = false` or Bot Groups with `group.notifications = false` (toggled in UI or
  via `mh bot notifications <bot> on|off` and `mh group notifications <group> on|off`).

Nothing is sent while the owner is using any client (`Hub::owner_is_here`). The exception is a gate that is
still open after 60 seconds, which is sent anyway. Texts use the language in `settings.general.language`.

## Phones

- `GET /v1/push` answers `204` on a daemon with a relay and `404` on one without it or older. The app asks
  for permission only after a `204`, so nobody is asked for notifications that cannot come.
- With the permission, the app gets a token from Apple and sends `Register { device, token, environment }`.
  `device` is the `device_id` of `POST /v1/pair`.
- The daemon keeps them in `push.json` in its data folder, readable only by its owner, with the open
  gates it already told, so a restart does not repeat them. Resolved, closed or removed gates are
  pruned immediately, and any held timer or in-flight retry for a resolved gate is cancelled so an
  already-decided gate is never sent again. `GET /v1/push/status` (and `mh push status`) inspects
  relay availability, registered device environments (without raw tokens), gate push state, and
  notifying/muted bots and bot groups. A revoked phone is removed. A token is removed only when Apple
  says it is dead: 410, or 400 with `BadDeviceToken` or `Unregistered`.
- `environment` is `sandbox` or `production`. The app reads it from `aps-environment` in its own
  `embedded.mobileprovision`, because a TestFlight build with the wrong one gets `BadDeviceToken`.
- A phone that pairs with another daemon unregisters from the previous one first, if that one answers
  within 3 seconds.
- A phone paired with a build from before notifications has no `device_id` saved. Pair it again.
- An agent cannot register or remove phones.

## The daemon

```toml
[push]
url = "https://<host>/harness-push"
token_file = "/home/me/.config/mango-harness/push-token"
```

The token is in its own file, so it never shows in an error about the config. Without this section the
daemon sends no notifications. A failed delivery is tried again after 2 and 15 seconds and then dropped.
A daemon that stops, also to update itself, first waits up to 8 seconds for what is on its way.

## The relay

It keeps nothing: no phones, no texts, no list of daemons. It only sends to the topic it was started
with, so it cannot notify another app. It checks the token before it reads a body, takes one request per
connection, up to 64 at a time, and closes each one after 30 seconds. It has its own token, port and
address, separate from any other relay of the same Apple team.

Apple keeps a notification for an hour at most when the phone is off, and one that is sent twice shows
once.

| Variable | Value |
|---|---|
| `APNS_KEY_PATH` | Apple's `.p8` key, mounted read only |
| `APNS_KEY_ID`, `APNS_TEAM_ID` | The key's id and the team |
| `APNS_TOPIC` | `app.mango.harness.ios` |
| `RELAY_TOKEN` | A long random token of its own |
| `RELAY_LISTEN` | `0.0.0.0:8080` in the image |

```sh
docker build -f crates/mh-push-relay/Dockerfile -t mh-push-relay .
docker run -d --name mh-push-relay --restart unless-stopped \
  --user "$(id -u):$(id -g)" --read-only --cap-drop ALL \
  -p 127.0.0.1:8788:8080 --env-file <file with the variables> \
  -v <folder of the key>:/keys:ro mh-push-relay
curl -fsS http://127.0.0.1:8788/health
```

- `--user` is the owner of the key, which only its owner can read.
- Publish it with its own Tailscale Funnel path: `tailscale funnel --bg --set-path /harness-push
  http://127.0.0.1:8788`. The path is removed before the relay sees the request.
- The log has one line per notification with its result, never the text, the phone or the token.

| `POST /v1/push` answers | Meaning |
|---|---|
| `200` | Apple took it |
| `400`, `401` | Malformed push, wrong token |
| `410` | The phone's token is dead |
| `502` | Apple refused it or did not answer. The body has the reason |

## The app

- `AppDelegate` receives Apple's token directly and opens what a tapped notification points to (Chief chat,
  deployed agent, persistent bot chat, or bot group chat).
- With the app open, still-open gates and bot/group chats not currently on screen show a banner; resolved
  gates and chats already on screen are suppressed, and resolved gates are pruned from Notification Center
  as soon as state syncs. Opening the app clears delivered notifications.
- The `Notifications` extension (`NotificationService`) draws the sender's real avatar (`BotAvatar`,
  `ChiefAvatar`, or `AgentAvatar` + attention mark on a transparent background) and turns the notification
  into a Communication Notification (`INSendMessageIntent`). If iOS refuses, it attaches the picture instead.
- Older iOS builds remain compatible: `sender` keeps `"chief"` and `"agent"` intact, and unknown `"bot"`
  senders fall back cleanly to a plain alert notification without crashing.
- The target needs Push Notifications and Communication Notifications. The extension needs nothing, and
  there is no app group: the avatars are in `apps/ios/Shared`, compiled into both.

## Payload examples

For `xcrun simctl push` (check the Communication Notification avatar rendering on a real iPhone as iOS
simulators may show the app icon instead):

Bot direct chat:

```json
{
  "aps": {
    "alert": { "title": "Ops needs you", "subtitle": "", "body": "Pay Olmo Paper $4,820?" },
    "sound": "default",
    "mutable-content": 1,
    "thread-id": "bot:bot-ops"
  },
  "open": { "bot": "bot-ops", "message": "am-1" },
  "sender": {
    "bot": {
      "id": "bot-ops",
      "name": "Ops",
      "shape": "star",
      "color": "#f29191",
      "expression": "worried"
    }
  }
}
```

Bot group chat (supervisor alert):

```json
{
  "aps": {
    "alert": { "title": "Luna needs you", "subtitle": "", "body": "Growth · The PDF brief is ready for review" },
    "sound": "default",
    "mutable-content": 1,
    "thread-id": "bot-group:grp-growth"
  },
  "open": { "bot_group": "grp-growth", "bot": "bot-luna", "message": "gm-3" },
  "sender": {
    "bot": {
      "id": "bot-luna",
      "name": "Luna",
      "shape": "flower",
      "color": "#b494f0",
      "expression": "happy",
      "group": "grp-growth",
      "group_name": "Growth"
    }
  }
}
```

Agent gate:

```json
{
  "aps": {
    "alert": { "title": "Nori needs you", "subtitle": "", "body": "Audit policies" },
    "sound": "default",
    "mutable-content": 1,
    "thread-id": "nori"
  },
  "open": { "agent": "nori", "gate": "gate-1" },
  "sender": { "agent": "nori" }
}
```
