# iOS app

Native companion for iPhone (`apps/ios`, Swift 6, iOS 26 or later). It is one more client of the
daemon: same state, same commands, no data of its own beyond a cache and the messages in its queue.

## Layout

| Path | Role |
|---|---|
| `apps/ios/HarnessKit` | Swift package without UI imports |
| `HarnessKit/Sources/HarnessProtocol` | One file per module of `crates/mh-protocol`: models, commands, events, reducers. `Workspace` is the observable state |
| `HarnessKit/Sources/HarnessSync` | Socket, reconnection, message queue, cache, pairing link, Keychain |
| `HarnessKit/Sources/HarnessPresentation` | Rules behind the screens: ages and days without words, agent filter, `#project` tags |
| `HarnessKit/Sources/HarnessLive` | Browser stream: framing, decoder, zoom, input |
| `apps/ios/MangoHarness` | The app, SwiftUI. One folder per area: `Chat`, `Agents`, `Browser`, `Journeys`, `Settings`, `Pairing` |
| `apps/ios/Notifications` | Extension that shows who sent a notification. See `docs/push.md` |
| `apps/ios/Shared` | Avatars, compiled into the app and the extension |
| `apps/ios/contract` | Rust program that writes the contract JSON from the real serde types |
| `apps/ios/release` | Archives, checks, signs and packages a build. See `docs/testflight.md` |

The `HarnessKit` Swift package has no third-party dependencies. The `MangoHarness` app target links
`getsentry/sentry-cocoa` for opt-in crash reporting (active only when `MHSentryDSN` is injected at
release time; completely disabled in local builds).

The project uses Xcode's synchronized folders, so a new file in `MangoHarness` needs no change in
`project.pbxproj`. Controls, tokens, shadows, motion curves, and the Geist type scale are ported
from the desktop BoardUI Rust port (`HarnessPresentation/BoardSpec.swift` and
`MangoHarness/Design/BoardUI/`). Provider marks (`provider-anthropic`, `provider-google`,
`provider-openai`, `provider-opencode`, and `provider-generic`) live in `Assets.xcassets` as
vector SVGs mapped through `HarnessPresentation/ProviderLogo.swift`. The font is Geist, with Geist
Mono for code, numbers and paths: static weights of v1.10.0 in `MangoHarness/Fonts` with their
license, scaled with Dynamic Type.

In debug builds, `-gallery board` and `-gallery providers` (with `-theme light` or `-theme dark`)
open the BoardUI component gallery and provider logo showcase directly.

| Bundle id | Target |
|---|---|
| `app.mango.harness.ios` | The app |
| `app.mango.harness.ios.Notifications` | The notification extension |

## Languages

- The code holds the English text and `Localizable.xcstrings` the Spanish one, with plurals for both.
  A view takes a `LocalizedStringKey` or a `Text`, never a `String`, unless the text comes from the
  state.
- The language is `settings.general.language`. `RootView` puts it in the environment as the locale, so
  a change applies at once. The phone keeps the last one for the time before the first sync.
- Two things follow the phone's language, because iOS draws them: the permission texts
  (`InfoPlist.xcstrings`) and the system's own controls, such as the text selection menu.
- `HarnessPresentation` returns values, not words. The words for them are in `Design/Words.swift`.
- `xcodebuild -exportLocalizations -localizationPath <folder> -exportLanguage es` lists every text
  the compiler found, with the ones that have no translation.

## Build

```sh
cd apps/ios
xcodebuild -project MangoHarness.xcodeproj -scheme MangoHarness \
  -destination 'platform=iOS Simulator,name=iPhone 17e' build
```

A debug build opens any screen on the demo state, without a daemon:

```sh
cargo run --manifest-path contract/Cargo.toml --bin demo -- /tmp/demo
xcrun simctl launch <simulator> app.mango.harness.ios -scene agents-sheet -demo /tmp/demo -theme light -lang en
```

The scene names are the keys of Journey #7 and live in `App/DemoScene.swift`. `-daemon <url>` says
where the images and the browser stream come from.

## Test

On a Mac with Xcode 27:

```sh
cd apps/ios/HarnessKit && swift test
swift format lint -r --configuration ../.swift-format Sources Tests Package.swift
```

`LiveDaemonTests` runs against a real daemon when `MANGO_HARNESS_URL` and `MANGO_HARNESS_TOKEN` are
set, and also pairs and revokes a phone when `MANGO_HARNESS_LINK` holds a fresh pairing link. It adds
and removes a project, so point it at a throwaway daemon.

## Contract with Rust

`HarnessProtocolTests/Contract` holds `messages.json` (every client and server message) and
`reducers.json` (every event with the state of its domain after it). The tests replay the events and
compare each state with the one Rust reached. After a change in `crates/mh-protocol`:

```sh
apps/ios/contract/generate.sh
```

An app and a daemon of different builds talk to each other, so the wire has these rules:

- A new field needs `#[serde(default)]` in Rust and `@Default` or an optional in Swift. Swift ignores
  fields it does not know.
- A new event is fine: an app that does not know it advances its sequence and ignores it, staying
  connected without triggering a full-snapshot resync loop.
- A new server message is fine: an app that does not know it ignores it.
- `set_general`, `set_chief`, `set_rules` and `upsert_project` replace the whole struct, but the daemon
  keeps the stored value of any field the app did not send. An older app never resets a field it does
  not know. An explicit `null` does replace the value, so the app must not send one for a field it
  cannot show.
- A new value in an existing enum (`Status`, `Inspector`, `Theme`...) breaks the snapshot of an older
  app. That needs a new `PROTOCOL_VERSION`.

## Sync

- `Hello` carries a `client_id` kept for the life of the installation and the last `seq` applied.
  `seq` can jump; any larger value is the next event.
- Command ids are saved before they are used and never repeat, because the daemon answers a repeated
  id with the outcome it recorded.
- Chat messages, typed or recorded, go through a queue saved on the phone. They go out in order when
  the link is up. If the reply is lost the same id goes out again, so a message runs once.
- Every other command needs a live link. Offline it fails at once, and if the link drops before the
  reply it ends as `unconfirmed` and is never repeated. An approval names its gate, except for visual
  evidence, which has none.
- A change request, typed or spoken, is saved on the phone per agent until the daemon confirms it, and
  is never sent again by itself. If it fails, the box opens again with the reason, and the note or the
  recording can be sent again or discarded. It carries the gate the owner was looking at: with another
  gate open it cannot be sent until the owner reviews that one. It is deleted with its agent and when
  the phone leaves the daemon. A recording for a gate that closed never becomes a reply: opening the
  box without a gate deletes it. The answer to a recording comes after the transcript, up to 2 minutes
  later, and the rest of the app works meanwhile.
- "Reply" is the same box without a gate, for an agent that ended with nothing to review. A subagent and
  an agent at work have none. If the agent starts again with the box open, what was written stays and can
  be sent when it finishes.
- A voice message the daemon refuses stays in the queue with its reason, also after the app closes, until
  the owner taps "Try again" or "Discard". One that a restart of the daemon cut goes out again with its id.
- A dropped link shows as `offline` only after 3 seconds. Coming back to the foreground probes the
  link for 1.5 seconds and reconnects if it is dead.
- The app says `set_active` after every `Welcome` and when it enters or leaves the foreground. A new
  connection counts as inactive until then.
- The heartbeat waits 30 seconds for a pong, because a pong queues behind the message being sent. The
  daemon also drops a client after 30 seconds without a complete message, which limits one recording
  to what the network can send in that time.
- If the daemon speaks another `protocol`, the app keeps the last state, read only.
- The app is paired with `mangoharness://connect?url=...&code=...`: `POST /v1/pair` trades the code for
  this phone's own token, which lives in the Keychain. A 401 stops the client; the app then forgets
  the token, the cache and the queue, and has to be paired again.
- A pairing link opened from outside the app asks first and names the host, because accepting it drops
  the current daemon and its queue. The question is a `UIAlertController` on the topmost controller, so
  it also shows over a cover or another alert.
- The cache and the queue are left out of backups, so a restored phone never repeats a command id.

## Network exception

The daemon speaks plain http inside the tailnet, which encrypts it. iOS blocks plain http, so
`Info.plist` opens it for two destinations and nothing else:

| `NSExceptionDomains` key | For |
|---|---|
| `100.64.0.0/10` | The tailnet's IPv4 range, which is what the pairing link carries |
| `ts.net` with subdomains | Links with the machine's tailnet name |

`NSAllowsLocalNetworking` does not cover the tailnet. Its IPv6 addresses need no exception. With
`public_url` set to https the exception is not used.

## Live browser

`BrowserStream` follows the stream protocol of the daemon's browser docs: it plays, acknowledges
every picture, and asks for a keyframe after a decode error. VideoToolbox decodes and an
`AVSampleBufferDisplayLayer` shows the picture, once for the page and once for the map.

The screen starts filling the height around the last place where the picture changed, and follows it
until the owner moves the page. Input leaves the phone only while the owner holds control:

| Gesture | With control | Without |
|---|---|---|
| Tap | Click | Nothing |
| Drag | Moves the view, then scrolls the page once the view reaches its edge | Moves the view |
| Hold | Right click, or drag if the finger moves | Nothing |
| Pinch | Zoom | Zoom |
| Double tap | Two clicks | Whole page or zoom |

Leaving the screen gives control back if it was taken there.

## Signing in to a vendor

The vendor returns to a `localhost` address, as on the desktop. While its page is open in the
in-app Safari sheet the app listens on that port, takes the callback and sends
`complete_authorization`. If the owner leaves the app during the sign-in iOS can stop the listener:
when they come back the app says so and offers to start again.

## Connector credentials

`Connect` asks for exactly the fields a server lists in `missing`. The daemon never sends a value, only
names, so the app has no code for any vendor:

- A field in both `credentials` and `missing` is a saved value the server refused. The form says so, and an
  empty field removes the value.
- When the client id and its secret are missing, a token can be given instead. The secret may stay empty.
- The client id and the scopes are readable, everything else is masked.
- The values live only in the open sheet. They are never saved, logged or queued: offline the command
  fails at once. The masked fields say they hold a one-time code, or iOS offers to save them as a
  password.
- The sheet closes when the server connects, asks for a login or is removed. An empty `missing` alone does
  not close it: the daemon empties it while it tries a value, and leaves it empty if the server fails.
- `Add server` takes the same fields, and headers and environment variables by name.

The rules are in `CredentialForm` (`HarnessPresentation`), the sheets in `Settings/CredentialsSheet.swift`.

## Text of the Chief

`Markdown` (`HarnessPresentation`) reads bold, italic, inline code, links, headings, lists and fenced
code. `Chat/MarkdownText.swift` draws them, without boxes. Anything else stays as written, and so do the
owner's messages. The agent screen draws `Agent.answer` with it, whole and before the captures or the diff.

- Links open only `http`, `https` and `mailto`. A web address without marks is a link too.
- While the Chief is writing, a mark that is still open already counts, and one that has just started is
  not shown. In a finished message an unclosed mark is text.
- Bold is `**`. `__` stays as written, because code names use it. A backslash before a mark shows the mark.
- Lists keep the numbers of the text. "Copy" gives the original, quotes show the text without marks.
- Geist has no italic, so `Font.oblique` slants it.

## Crash reporting

The app integrates `sentry-cocoa` (`MangoHarness/App/CrashReporting.swift`) for crash reporting in
TestFlight and App Store builds, with privacy-first defaults:

- Disabled by default: if `MHSentryDSN` in `Info.plist` is empty or unset (local dev, simulator,
  demo scenes, self-builds), the SDK never starts and makes no network requests.
- Crash-only configuration: native crash handler, app hang tracking, watchdog termination tracking,
  and Apple MetricKit diagnostics are enabled; swizzling, session analytics, performance tracing,
  network tracking, screenshots, and view hierarchy capture are all disabled (`sendDefaultPii = false`).
- Before leaving the device, `CrashReportScrubber` (`HarnessPresentation/CrashReportingConfig.swift`)
  clears user/request/server metadata and redacts URLs, pairing links, Tailscale hostnames, IPv4
  addresses, and Bearer tokens.
- Releases identify themselves as `app.mango.harness.ios@<version>+<build>` (`dist = <build>`) so
  Sentry matches uploaded `.dSYM` files automatically.

Where to view crash reports:

- **Sentry**: real-time symbolicated crash reports, app hangs, watchdog kills, and MetricKit
  diagnostics in the configured Sentry iOS project (also queryable via any configured Sentry
  connector or watcher).
- **App Store Connect & Xcode Organizer**: Apple-collected TestFlight crash feedback lives under
  App Store Connect → TestFlight → Feedback (Crashes) and Xcode → Window → Organizer → Crashes.
  Every release archives `MangoHarness-<version>-<build>.dSYMs.zip` alongside the `.ipa` for
  symbolication (e.g. `atos` or manual upload).

## Differences from Journey #7

- No microphone in the journey comment box: that command takes only text.
- The box to request changes has a microphone while nothing is written, with the recording controls of
  the chat (`Chat/Voice.swift`).
- The connect screen explains what the app is and that it needs the owner's own daemon, because
  strangers install the public beta.
- Journeys are listed newest first, like the desktop, and a resolved comment can be opened again.
- "Sitios abiertos" instead of "Sitios con sesión": the state has the open pages, not the cookies.
- "Desconectar" in a connector and "Quitar proyecto" in a project, which the design left out. Both ask
  first. A server the owner added has "Desconectar" in its row too while it is not connected.
