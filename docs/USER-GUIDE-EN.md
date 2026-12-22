# briskmic · User Guide (P2)

## What briskmic does

briskmic connects a computer (Linux x86-64 with PipeWire or Windows 11 x64)
to an Android phone and exposes two independent system audio endpoints:

- **`briskmic Microphone`** (mono, 48 kHz) — a capture input for OBS, browsers
  and calling apps. Audio comes from the phone microphone.
- **`briskmic Speakers`** (stereo L/R, 48 kHz) — a separate playback output for
  a player or mixer. Only audio sent to it plays on the phone.

briskmic never changes system default endpoints and never captures the physical
speaker mix. One direction is active by default; a second direction requires an
explicit action on a verified wired phone route. No account, telemetry or
mandatory internet connection is used.

## Three connection methods

| Method | How it works | Requirements |
| --- | --- | --- |
| **Wi-Fi / local network** | DNS-SD `_briskmic._udp.local.` or manual address over protected QUIC | A shared local segment; on Android 17 the local-network permission |
| **USB with debugging (ADB)** | Two local TCP/TLS channels over `adb reverse` | Android SDK Platform Tools, USB debugging and RSA approval for your own PC |
| **USB without debugging** | System Android USB tethering creates a local IP network; briskmic uses protected QUIC over the direct cable | A data cable, manually enabled USB tethering, and entering the shown PC address on the phone; no ADB and no Wi-Fi |

The app never enables or disables USB tethering, mobile data, debugging or
Wi-Fi itself. It never silently switches transport or networks. Unplugging the
cable stops audio and clears buffers; for a brief outage the client may retry
the same pair and the reverified path for 30 s only, after which an explicit
retry is required.

### USB without debugging: how to connect

1. On the PC choose a saved pair or “New pair”, then **“USB without debugging”**.
   The PC shows a local IPv4 address and port (default `47619`; if busy, a free
   port on the same adapter). The listener binds only the selected verified USB
   adapter.
2. Open the system USB tethering settings on the phone. Menu names vary by
   firmware (usually Settings → Hotspot & network → USB tethering). **Before
   opening those settings briskmic warns:** “USB tethering can give the computer
   access to mobile internet. Other programs may consume data. briskmic needs
   no internet. To avoid usage, turn off mobile data.”
3. Connect a data cable and enable USB tethering manually. On the phone choose
   **“USB without debugging”**: the app automatically shows that USB tethering
   is detected and finds the PC on that USB network. The discovered PC appears
   in a list; with one PC the address is filled automatically, and you can also
   pick it from the list or enter the address shown on the PC manually (a port
   may be appended; outer spaces are trimmed), then enter the eight-digit code.
   Only a direct private/link-local IPv4 address and port 1–65535 are accepted;
   DNS names, URLs, loopback, multicast/broadcast, the phone’s own address,
   out-of-subnet addresses and gateway routes are rejected.
4. After confirmation on the PC both screens show “Connected · audio off”.
   Android 17 asks for `ACCESS_LOCAL_NETWORK` on the first direct network
   request; denial shows an explanation and a Settings action. Revoking the
   permission during transfer stops audio.
5. When finished, turn USB tethering off in the phone settings. The app does
   not do this for you and does not promise that other programs will not use
   mobile data.

If no USB network appears, check the data cable and USB tethering. If the path
is unverified (unknown function type, VPN overlapping the subnet, two adapters
with the same subnet, busy port), the connection does not open and a concrete
reason with retry is shown. The selected interface and direct subnet are
rechecked before binding and against the accepted peer address before
authentication and audio.

## Platforms and current release status

| Platform | Implemented in code | Limits of this run |
| --- | --- | --- |
| **Linux x86-64 (PipeWire)** | Rust/egui client, PipeWire adapter, three transports, profiles, addressable Secret Service slots (`secret-tool`), P1 migration, history/comparison, X11/portal shortcuts, tray, local build | Automated checks and builds pass. Real USB tethering, OBS/player acoustics, PipeWire routing and the manual pilot were not run. The Linux adapter confirms RNDIS (`rndis_host` + interface class `0xE0`) and CDC NCM/ECM (`cdc_ncm` 0x02/0x0D, `cdc_ether` 0x02/0x06) |
| **Windows 11 x64** | P2 source additions (DPAPI slots, USB path, profiles, history, UI) are in the tree | This run was on Linux: Windows-specific code was not compiled or run. A signed system audio component and publisher certificate are still absent. Run on a prepared Windows 11 host |
| **Android 10+ (arm64-v8a)** | Kotlin/Compose, three transports, pair list, Keystore vault with slot AAD, revocation journal, P1 migration, history/compare screens, JNI schema 3 | Debug APK is signed with the debug key; release APK has no release signature. Device installation, permissions, physical USB tethering, acoustics and pilot were not run |

Local test builds are not permission to publish.

## Installation and packages

- **Linux:** the local P2 test archive is in `dist/p2-local/` (see
  `packaging/linux/README.md`); per-user install:
  `PREFIX=$HOME/.local bash packaging/linux/install.sh` (or unpack the archive).
  USB with ADB needs Platform Tools; USB without debugging needs no ADB.
- **Windows:** a release package requires a signed system component and
  publisher signature; only local `TEST-UNSIGNED` artifacts exist in the tree.
  See `packaging/windows/README.md`.
- **Android:** `apps/android/app/build/outputs/apk/debug/app-debug.apk`
  (versionCode 8). Do not grant permissions through `pm grant`: `RECORD_AUDIO`
  is requested only after explicitly pressing “Turn on microphone” in the
  visible app; `ACCESS_LOCAL_NETWORK` only before a network connection.

## Interface, help and settings

- **About** (settings tab on the PC and Android): briskmic icon and name,
  version 0.1.0 · BM1, a short description, components (Rust/egui,
  Kotlin/Compose, BM1/QUIC/TLS, PipeWire or Windows audio), author
  **leocallidus** (https://github.com/leocallidus), created in 2026.
- **Help** is a small offline guide with the basic connection steps and common
  problems (network/VPN, local network permission, audio and profiles, USB
  without debugging). It needs no internet.
- **Find adb on the PC:** in Settings → Connection the button **“Find adb”**
  next to the path field searches `ANDROID_HOME` / `ANDROID_SDK_ROOT`, `PATH`,
  standard Android SDK folders and per-user install paths without running a
  shell. The absolute path is filled in when found; otherwise a hint asks to
  install Platform Tools.
- **Closing the PC window:** Settings → Appearance has **“Minimize to tray
  when closing the window”**, enabled by default. Closing the window leaves
  briskmic in the tray and keeps audio running; turn it off to exit on close.
  The separate “Minimize to tray” button in the window header was removed.
- **Device names:** when Android discovers a PC on the USB network it shows
  the PC hostname (extended V2 UDP announcement; V1 is still sent for
  compatibility), and after the protected HELLO the PC shows the phone model.
  A newly saved pair takes that name by default (phone model on the PC, PC
  hostname on Android) instead of generic “Android”/“PC”; the local alias can
  still be renamed manually.

## Saved pairs (profiles)

Instead of one pair, each client stores up to **16** local records. Open the
list from “Saved pairs” on the PC or phone home screen.

- **Add device / New pair:** a clean attempt with `0 dB`, `80 %`, “Auto”. After
  mutual confirmation the record is saved if “Remember on this device” is on;
  otherwise “Until disconnected” is shown and no secret is written to disk.
  Each side chooses its own local alias; aliases are never sent to the partner.
- **Connect:** only the selected record and its secure slot are loaded; other
  secrets are not read to search for a partner. A key or slot mismatch never
  silently falls back to first pairing.
- **Rename:** changes only the local label (up to 48 visible characters and 192
  UTF-8 bytes; control characters, line breaks and explicit bidi controls are
  rejected). Channel and audio are not restarted. Case- and trim-equivalent
  duplicate names are rejected.
- **Audio settings:** gain, volume and buffer mode belong to the selected pair
  and do not leak to another pair or global preferences. A new pair created
  after deleting an old one with the same name starts from safe defaults.
- **Confirm again:** explicitly opens a new code pairing, creates a new secure
  slot generation and removes the old one after completion.
- **Forget:** immediately closes access in memory, removes the local record,
  settings and secret, survives restart and leaves other pairs untouched. If
  storage cannot complete deletion, “Couldn’t finish removing the pair” is shown
  and cleanup is retried at startup; success is never reported early. Forgetting
  a pair does not delete history.
- **Switching A → B** during an active connection first shows a warning. After
  confirmation old audio, check, buffers and pending requests are closed; if a
  player still owns the virtual output it stays silent until the player releases
  it. Cancel keeps A unchanged. Returning after switching requires explicit
  action and starts silent.

Storage: Linux uses addressable Secret Service slots via `secret-tool` (bounded
hex strings, secrets on stdin, never in process arguments); Windows uses
per-slot DPAPI files of the current user; Android uses AES-GCM in `vault_v2`
wrapped by Android Keystore with AAD binding to slot name and version plus a
revocation journal. A slot container binds slot name, generation and SHA-256;
swapped or corrupted slots are rejected. If storage is unavailable, a warning is
shown and a temporary session without disk persistence is possible.

### Upgrade from P0/P1

On first P2 launch the old single slot and P0/P1 preferences migrate into one
list row with a neutral local name and the previous confirmed audio parameters.
Global theme, language, layout, shortcuts and ADB path remain separate. Repeats
are idempotent; the operation journal and addressable deletion of the old slot
prevent duplicates or resurrection of a revoked pair. A legacy bare 16-byte
secret without a pinned key is not treated as a verified pair: “Confirm the pair
again” is shown and the source is untouched until success. Corrupt or future
files are never overwritten with defaults. Downgrading after migration is not
supported: an old client cannot see the new slot and requires a new pairing.

## Saving summaries, history and A/B comparison

Each client explicitly saves an **anonymous numeric summary** of the current
session or the last completed session. Voice, names, addresses, keys, pair IDs
and raw device timestamps never enter history.

1. In Diagnostics press **“Save session”**. If no valid working positions have
   been counted yet, a reason is shown. An immutable **preview** lists every
   stored field: conditions (version, OS, transport, capture kind, duplex),
   directions, active time, loss, N and delay boundaries, p50/p95/max, RTT,
   jitter, underruns/overruns, last fill/target and target changes. Audio and
   collection continue; stop controls remain available.
2. Press **“Save on this device”** or Cancel. Current transfer is marked “Slice
   up to save”; an interrupted one “Interrupted”. Confirming twice is
   idempotent and creates no duplicate. Reopening the same observed session
   offers “Update slice” after a fresh preview. Unsaved summaries live only in
   memory and disappear when the app closes; there are no automatic copies.
3. **“Saved sessions”** needs neither a connection nor microphone permission:
   local date/time, transport, directions, active duration, completeness,
   transport/direction filters and reset. Newest records first. Limits: up to
   100 records, up to 32 KiB per record, up to 4 MiB per client; old records are
   never deleted without user choice.
4. **A/B comparison:** select two different records (a third prompts to replace
   A or B), swap them, choose a common direction and optionally a measurement
   boundary. Conditions for both observations and a “Metric / A / B / B − A”
   table are shown: delay in ms, loss in **percentage points** with
   numerator/denominator, events per session and per minute, RTT, jitter,
   buffer. The UI never declares a winner from one metric.
5. **“—” and a reason** mean no difference was invented: different boundaries
   (“Between apps” and “Full path”), no common direction, no valid samples or
   denominator, different calculation method, incomplete observation or a
   missing partner final. RTT is never substituted for latency.
6. **Delete one session** confirms the selected row; **“Delete all sessions”**
   states the actual total even when a filter is active. Deletion resets the
   associated selection/preview/cache; trust, profiles, current audio and files
   you exported are unchanged. On partial failure the remaining count and a
   retry are shown.

## Connecting, code and trust

1. On the PC choose a saved pair or “New pair” and a transport, then Connect /
   Get code.
2. On the phone choose the same transport, enter the address (Wi-Fi/new USB)
   and the eight-digit code from the PC, then confirm the pair on the PC. The
   code lives 120 s and is consumed on success; five wrong attempts across the
   whole window trigger a 30 s pause. Changing interfaces does not reset the
   counter.
3. “Connected · audio off” means the channel is verified, but no audio is
   running. A profile or stored secret never starts audio.
4. “Forget” revokes access on that device; the next contact requires new
   pairing. Deleting a pair does not turn off system USB tethering or revoke
   system ADB trust.

## Selecting devices and audio controls

- **OBS/browser/call:** select input **`briskmic Microphone`**. The PC shows
  post-gain/post-limiter level. `briskmic Microphone` and `briskmic Speakers`
  names are never translated.
- **Player:** select output **`briskmic Speakers`**. Only that stream reaches
  the phone; a second player on the physical output keeps playing separately.
- **Microphone** starts only by an explicit tap on the phone in the visible app
  after `RECORD_AUDIO` consent; a PC request only shows a prompt. Gain −12…+24
  dB in 1 dB steps, limiter ceiling −1 dBFS, separate reset.
- **Speakers** are started by the PC user and confirmed by the phone. Stream
  volume 0–100 % (default 80 %); Android media volume is not changed.
- **Mute/pause:** “Mute microphone” and “Pause” close local access immediately,
  clear queues and wait for Android resource-release confirmation; a negative
  response or 1 s timeout closes the link in silence. “Stop all audio” closes
  both directions while keeping the link. Stop controls are available in the
  wizard, pair list, history, comparison, settings and dialogs.
- **Dual direction (duplex)** still requires a separate verified route from the
  local list; that list is empty in this build, so duplex is closed with an
  explanation and single mode remains. Refusing an add keeps the first stream
  alive; losing the route during duplex closes both streams with no hidden
  fallback to the built-in speaker.

## Global shortcuts

Settings → Controls → Global shortcuts provides four actions: mute microphone,
pause speakers, stop all audio, show window. Nothing is registered
automatically; assign, replace, clear, master switch and reset are supported.
Single typing keys, modifier-only combinations, Ctrl+M, F12, Win combinations
and common editing shortcuts are rejected; conflicts show “Shortcut in use”.
A shortcut works while hidden, with history or comparison open, and never starts
Android recording. Windows uses `RegisterHotKey`; Linux Wayland uses XDG Desktop
Portal `GlobalShortcuts`, X11 uses passive `XGrabKey`.

## Language, layouts and accessibility

- Languages: System, Русский, English; numbers use local formatting
  (`0,10 %` / `0.10%`, `−12 дБ` / `−12 dB`).
- Layouts: Standard, Compact, Diagnostics; stored per device. Compact fits
  480×420 (PC) and narrow phones; Diagnostics gives the 60 s graph maximum
  space. New history, comparison and pair screens keep stop controls visible
  and expose labels to assistive technology.
- Desktop preferences use schema 3 (pair audio settings are no longer global);
  schema 1 migrates through verified rules, schema 2 separates global fields
  from pair settings. Corrupt or future files are never overwritten.
- Tab/Shift+Tab/Enter/Space are supported, Escape closes the top dialog, focus
  is visible, contrast and reduced motion are honoured, and microphone states
  differ by more than colour alone.

## Audio checks

- **“Check microphone”:** records up to 5 s into PC memory (max 480 000 bytes)
  while keeping the call path silent. If audio is active, all directions stop
  first. After recording one playback on a physical PC output is allowed; the
  clip is erased after playback, cancel, close, disconnect or 30 s and is never
  written to disk.
- **“Check speakers”:** sends 440 Hz left and 660 Hz right tones with pauses and
  smooth edges (peak −24 dBFS) to the phone. The caption confirms delivery;
  audibility is checked by a human.

## Link loss and recovery

Control probes run every 500 ms; after 2 s without valid exchange directions
stop and buffers clear. For 30 s the client retries the same pair and newly
verified path at 1, 2, 4 then 8 s intervals (“Retry now” is available). Recovery
restores readiness only: audio must be started again. While a player owns
`briskmic Speakers` it stays silent and never moves audio to the physical
output. Manually changing transport or profile closes old grants and starts
over.

## Diagnostics and privacy

“Save diagnostics” previews and writes a file only on explicit action, with no
network access and no overwrite of an existing file. Exporting a report does not
create history; saving a summary does not create a report. The report contains
versions, platform, transport, format, profile, duration, latency/loss/buffer
aggregates, RTT, jitter and stable error codes. Audio, pairing codes, keys,
device/user names, paths, IP/MAC, ADB serials and keystrokes are excluded.
History has no free text or profile link; standalone copies of report files
outside the app are not removed by clearing history.

## Uninstall

- **Linux:** `bash packaging/linux/uninstall.sh` removes briskmic files only;
  preferences/keys stay. Remove trust and history in the app.
- **Windows:** `uninstall.ps1` removes own files/shortcut/HKCU key and own driver
  if installed; user data only with explicit `-RemoveUserData`. Foreign devices
  and shared components are untouched.
- **Android:** uninstall normally; backup and device transfer are excluded for
  briskmic; revoke ADB authorisations separately in developer options.

## Known limitations

- This run did not test physical USB tethering, OBS/player acoustics, two
  PCs/phones, the Windows P2 build, manual accessibility or the pilot. Full P2
  acceptance is not claimed.
- Windows still needs a signed system audio component and publisher
  certificate; the release APK has no release signature.
- The Linux USB network adapter confirms an RNDIS function (`rndis_host`
  and class `0xE0`), as well as CDC NCM/ECM (`cdc_ncm` 0x02/0x0D,
  `cdc_ether` 0x02/0x06); unknown USB–Ethernet dongles need separate
  verification and are shown as unconfirmed.
- Duplex stays policy-closed until a verified acoustic combination exists.

## Troubleshooting

| Symptom | Cause and action |
| --- | --- |
| “No usable USB network appeared” / “Turn on USB tethering on your phone” | Check the data cable and enable system USB tethering manually; the app never changes the mode |
| “Couldn’t verify the USB connection” | Unconfirmed adapter, VPN/subnet overlap or unknown function type; disconnect the extra cable/VPN or choose Wi-Fi/ADB |
| “Enter the computer’s local address” / “The address is outside the verified USB subnet” | Enter the IPv4 (and optional port) shown on the PC without DNS/URL; check the subnet |
| “Allow local network access” | Grant `ACCESS_LOCAL_NETWORK` in Android settings or choose USB with debugging |
| “Could not open a port…” | Port 47619 is busy; use a free port on the same adapter offered by the app or retry |
| “This device doesn’t match the selected pair” | Select the correct pair or confirm it again; there is no automatic partner scanning |
| “Saved pair limit reached” | Delete an unneeded pair (up to 16) or use a temporary session |
| “Couldn’t finish removing the pair” | Retry when secure storage is available; success is not reported before actual deletion |
| “No valid working positions to save yet” | Start audio and wait for real frames; tests/waiting never create a summary |
| “Partial session data” / dashes in comparison | Missing final, different method/boundary/direction, or no samples/denominator — differences are not invented |
| “Free up space in session history” | Delete records in Saved sessions; old records are never evicted automatically |
| “Shortcut in use” | Choose another combination; system and reserved shortcuts are rejected |
| “briskmic audio devices were not found” | The Windows system component is missing/damaged; install the signed package. Physical mix capture is not a substitute |
