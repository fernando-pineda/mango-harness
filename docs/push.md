# Notifications

The daemon decides what to tell the owner and sends it to a small relay, which holds the Apple key and
passes it on to Apple. The phone shows it with the avatar of who sent it.

```
daemon (crates/mh-push)  --https, bearer token-->  relay (crates/mh-push-relay)  --APNs-->  iPhone
```

## What is notified

| Event | Notification |
|---|---|
| An agent opens a gate | The agent's name, its folder and the title of the gate. Opens that agent |
| The Chief finishes or fails a reply | The Chief's name and the text, or why it failed. Opens the chat |
| A turn of the Chief that an agent started ends with text for the owner | Same as a reply |

Never: raw reports of agents, agents that finish or wait, stopped turns, empty replies and app updates.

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
  relay availability, registered device environments (without raw tokens), and gate push state. A
  revoked phone is removed. A token is removed only when Apple says it is dead: 410, or 400 with
  `BadDeviceToken` or `Unregistered`.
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

- `AppDelegate` receives Apple's token directly and opens what a tapped notification points to.
- With the app open only still-open gates not currently on screen show a banner; resolved gates are
  suppressed and pruned from Notification Center as soon as state syncs. Opening the app clears the
  delivered notifications.
- The `Notifications` extension draws the avatar and turns the notification into a message from that
  agent (`INSendMessageIntent`). If iOS refuses, it attaches the picture instead.
- The target needs Push Notifications and Communication Notifications. The extension needs nothing, and
  there is no app group: the avatars are in `apps/ios/Shared`, compiled into both.

A payload, for `xcrun simctl push`. On the iOS 27.2 simulator that command showed the app icon and not the
avatar, so check the extension on an iPhone:

```json
{
  "aps": {
    "alert": { "title": "Nori", "subtitle": "web · needs your approval", "body": "Audit policies" },
    "sound": "default",
    "mutable-content": 1,
    "thread-id": "nori"
  },
  "open": { "agent": "nori", "gate": "gate-1" },
  "sender": { "agent": "nori" }
}
```
