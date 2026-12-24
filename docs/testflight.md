# TestFlight

How to make a build of the iPhone app, and the texts App Store Connect asks for. The app is
`app.mango.harness.ios`, team `JV42856K58`.

## Make a build

On a Mac with Xcode 27, from the repository:

```sh
apps/ios/release/release.py \
  --version 0.0.1 --build 1 --out <new folder> \
  --certificate <distribution.p12> --certificate-password <file> \
  --profile <app.mobileprovision> \
  --asc-key <AuthKey.p8> --asc-env <file with ASC_KEY_ID and ASC_ISSUER_ID> \
  --sentry-dsn <file with https DSN> \
  --sentry-env <file with SENTRY_ORG, SENTRY_PROJECT, SENTRY_AUTH_TOKEN>
```

- It archives without signing, verifies `dSYMs` are present, checks the archived app, signs the
  extensions first and the app last, makes the ipa and `MangoHarness-<version>-<build>.dSYMs.zip`,
  has App Store Connect validate the ipa, and (when `--sentry-env` is provided) uploads the dSYMs
  to Sentry with `sentry-cli debug-files upload`. It never uploads the ipa to TestFlight.
- `--sentry-dsn` is optional; its single-line `https://` DSN is passed to `xcodebuild` through a
  temporary `.xcconfig` (`MH_SENTRY_DSN`, escaping `//`) so it never enters the repository or
  `xcodebuild` command-line arguments. Without it, crash reporting stays off in the built app.
- `--sentry-env` is optional; its credentials travel only in the `sentry-cli` subprocess environment
  and are never printed. `sentry-cli` must be on `PATH` when `--sentry-env` is passed.
- Every key, password and profile is a path. The script never prints them, and signs with a keychain of
  its own. It adds that keychain to the search list, because `codesign` looks nowhere else, and at the
  end, also after an error, it restores the list and deletes the keychain.
- The password file holds only the password.
- Repeat `--profile` once per bundle id. The entitlements come from each profile, except
  `keychain-access-groups`: with its wildcard the app would keep its token in a group no other build
  uses.
- `--names <file>` adds more names that must not be in the app, one per line. Use it for names that
  should not be in this repository either.
- Without `--asc-key` and `--asc-env` the ipa is not validated with Apple.
- `--build` must be higher than the last one uploaded for the same version.

The build stops if any of these fails. The first two are checked before the archive:

| Check | Where |
|---|---|
| The app icon is not the provisional one | asset catalog |
| `aps-environment` is `production` and the profile is not for development | profile |
| The version is the one of the Cargo workspace, in the app and its extensions | `Info.plist` |
| Export compliance key set, iPhone only, privacy manifest present | archived app |
| Plain http allowed only for the tailnet | `Info.plist` |
| Every text of the code is in the String Catalog, in English and Spanish | compiler output, catalogs |
| Every dynamic `UIColor` provider in `MangoHarness` and `Shared` is `nonisolated` | Swift sources |
| `MangoHarness.app.dSYM` DWARF binary is present for symbolication | archive `dSYMs/` |
| No demo data, private names or local addresses | every file of the archived app, and the sources |
| The certificate belongs to the profile, and the signature carries its entitlements | signed app |

The sources are searched too because Swift can hide a short text inside the instructions of the binary.

The tests run anywhere, with stand-ins for Apple's tools:

```sh
python3 -m unittest discover -s apps/ios/release -p '*_test.py'
```

## Beta description

### English

> Mango Harness is the iPhone companion of your own Mango Harness daemon, the program that runs your
> coding agents on your computer or server.
>
> Talk to Chief, your main agent, by text or voice. See what every agent is doing, read its changes,
> approve or ask for changes, and watch its browser live. Your phone and your desktop always show the
> same conversation, the same agents and the same settings.
>
> You need a Mango Harness daemon that your phone can reach through Tailscale or an https address. There
> is no account: you pair the phone with a code from your desktop, and your conversations go only to your
> daemon.

### Español

> Mango Harness es la app de iPhone que acompaña a tu propio daemon de Mango Harness, el programa que
> ejecuta tus agentes de código en tu computadora o servidor.
>
> Habla con Chief, tu agente principal, por texto o por voz. Mira qué hace cada agente, lee sus cambios,
> apruébalos o pide otros, y sigue su navegador en vivo. Tu teléfono y tu escritorio siempre muestran la
> misma conversación, los mismos agentes y los mismos ajustes.
>
> Necesitas un daemon de Mango Harness al que tu teléfono llegue por Tailscale o por una dirección
> https. No hay cuentas: vinculas el teléfono con un código desde tu escritorio, y tus conversaciones
> solo van a tu daemon.

## What to test

For 0.0.1.

### English

> - Pair the phone: on your desktop open Settings, General, Connect phone, and scan the code.
> - Send Chief a message and a voice message. Reply to one of its messages, and edit one of yours.
> - Turn on airplane mode, write a message, and turn it off. It should be sent once.
> - Open an agent that waits for you, read its changes, and approve it or ask for changes.
> - Open an agent that finished, read its last answer and reply to it.
> - Open the browser of an agent, zoom in, take control and give it back.
> - Open a journey, tap a point of a capture and leave a comment.
> - Change the theme and the language in Settings. Your desktop should change too.
>
> Tell us if a text is cut off or in the wrong language, if the phone and the desktop show different
> things, or if the app stays offline when it should not.

### Español

> - Vincula el teléfono: en tu escritorio abre Settings, General, Conectar móvil, y escanea el código.
> - Envía a Chief un mensaje y una nota de voz. Responde a uno de sus mensajes y edita uno tuyo.
> - Activa el modo avión, escribe un mensaje y desactívalo. Debe enviarse una sola vez.
> - Abre un agente que te espera, lee sus cambios, y apruébalos o pide otros.
> - Abre un agente que terminó, lee su última respuesta y respóndele.
> - Abre el navegador de un agente, acércate, toma el control y devuélvelo.
> - Abre un journey, toca un punto de una captura y deja un comentario.
> - Cambia el tema y el idioma en Settings. Tu escritorio también debe cambiar.
>
> Cuéntanos si un texto sale cortado o en otro idioma, si el teléfono y el escritorio muestran cosas
> distintas, o si la app se queda sin conexión cuando no debería.

## Review notes

### English

> Mango Harness is a client for software the user hosts. It connects to the user's own Mango Harness
> daemon, a program that runs coding agents on their computer or server. We run no central server and
> there are no accounts, so there is no login to give you.
>
> The first screen explains this and offers two ways to pair: scan the code the daemon's desktop app
> shows, or paste the same link. Without a daemon the app stays on that screen.
>
> - Camera: only to scan the pairing code.
> - Microphone: only while the user records a voice message for their agent.
> - Local network: only when the daemon's address is on the same network.
> - Connecting a tool, such as an issue tracker, opens that vendor's own sign-in page in Safari's view.
> - Plain http is allowed only for 100.64.0.0/10 and ts.net, the addresses of the user's private
>   Tailscale network, which already encrypts the traffic.
> - Encryption: only what iOS provides.
> - The app sells nothing and has no ads, analytics or tracking. When built with crash reporting
>   enabled, it sends anonymous crash diagnostics only (not linked to the user, no PII, no
>   conversation content).

### Español

> Mango Harness es un cliente para un programa que aloja el propio usuario. Se conecta a su daemon de
> Mango Harness, que ejecuta agentes de código en su computadora o servidor. No tenemos un servidor
> central ni cuentas, así que no hay un acceso que podamos darles.
>
> La primera pantalla lo explica y ofrece dos formas de vincular: escanear el código que muestra la app
> de escritorio del daemon, o pegar el mismo enlace. Sin un daemon la app se queda en esa pantalla.
>
> - Cámara: solo para escanear el código.
> - Micrófono: solo mientras el usuario graba un mensaje de voz para su agente.
> - Red local: solo cuando la dirección del daemon está en la misma red.
> - Al conectar una herramienta, como un gestor de tareas, se abre la página de acceso de ese proveedor en
>   la vista de Safari.
> - Solo se permite http sin cifrar para 100.64.0.0/10 y ts.net, las direcciones de la red privada de
>   Tailscale del usuario, que ya cifra el tráfico.
> - Cifrado: solo el que ofrece iOS.
> - La app no vende nada y no tiene anuncios, analíticas ni rastreo. Cuando se compila con reporte de
>   crashes habilitado, solo envía diagnósticos anónimos de fallos (sin vínculo al usuario, sin PII y
>   sin contenido de conversaciones).
