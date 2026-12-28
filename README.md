# open-pod

open-pod aims to re-implement [*POD*](https://en.wikipedia.org/wiki/POD_(video_game)) (Planet of
Death, 1997): using the original's data, it replicates the graphics, menus, game modes,
physics and AI as closely as possible, while adapting it to modern systems.

open-pod is not affiliated with or endorsed by the rights holder of POD. It contains none of the
original game's code or data: it needs a copy of the game to play.
[GOG](https://www.gog.com/game/pod_gold) and the
[Ubisoft Store](https://www.ubisoft.com/games/pod-gold-edition) sell POD Gold. The original
16-track POD works as well.

Disclaimer: open-pod was built with AI assistance. It was initially intended only as a private
experiment, but I thought that others might enjoy the result.

`car-viewer` and `track-viewer` are interactive 3-D viewers for the car models and the tracks.

<p align="center">
  <img src="screenshots/race.jpg" alt="A race on POMPEII"><br>
  <em>POMPEII: the sky reaches the horizon, without the 3dfx version's hard edges</em>
</p>

<table>
  <tr>
    <td width="33%"><img src="screenshots/flare.jpg" alt="The lens flare on VEITLAND"></td>
    <td width="33%"><img src="screenshots/graphics.jpg" alt="The graphics options"></td>
    <td width="33%"><img src="screenshots/split.jpg" alt="Split screen, side by side"></td>
  </tr>
  <tr>
    <td align="center"><em>The lens flare on VEITLAND</em></td>
    <td align="center"><em>The graphics options</em></td>
    <td align="center"><em>Split screen, side by side</em></td>
  </tr>
</table>

## Improvements over the original

- **Platforms:** a native 64-bit program for Linux, Windows and macOS, written in Rust on
  raylib.
- **Frame-rate-independent physics:** the original runs one physics step per frame, so the
  game runs too fast at high frame rates. The port steps the physics at a fixed rate, the
  original's pace, whatever the frame rate. The same inputs give the same race at 60 or 240 Hz.
- **Display:** windowed, borderless or fullscreen at any resolution, with V-Sync and an
  optional frame limit. Frames between physics ticks are interpolated.
- **Graphics styles:** Software (the MMX version's files), 3dfx, or Optimized (the richer
  file of each). The 3dfx sky's hard edges are faded out, and faulty car shadows in the data
  are corrected. Distant parts of the track are not cut off at the far plane (3dfx, Optimized),
  and every car leaves skid marks and tyre smoke, not only the players'.
- **Network:** a new rollback implementation for LAN and peer-to-peer internet play.
  Internet games use the public servers of [iroh](https://www.iroh.computer) (run by n0) to
  connect, and to pass the encrypted game traffic on when no direct connection is possible.
- **Split screen:** side by side in addition to top / bottom, for better use of widescreen
  monitors.
- **Sound:** no skipped, cut-off or crackling sounds, and lower latency.
- **Controls:** two players can share one keyboard; analogue gamepad support.

## Installation

### 1. Get the binaries

Download them from the [releases](https://github.com/wberger/open-pod/releases):

| System | Package | Contents |
|---|---|---|
| Linux | `open-pod-x86_64.AppImage` | one file; needs glibc 2.35+ (Ubuntu 22.04 or newer) |
| Linux | `open-pod-linux-x86_64.tar.gz` | the same program as a plain file, licences |
| Windows | `open-pod-windows-x86_64.zip` | `open-pod.exe`, FFmpeg's DLLs, licences |
| macOS | `open-pod-macos-arm64.zip` | `open-pod.app` with FFmpeg's libraries; Apple Silicon, macOS 11 or newer |

To build them yourself, see [Building](#building).

### 2. Put them in the game's folder

Copy the AppImage, the archive's contents or `open-pod.app` into the original game's folder,
beside `DATA`:

```text
POD GOLD/
├── DATA/                     the original data (needs BINARY/ inside)
├── Track02.mp3               race music (GOG, Ubisoft); Track02.wav or .flac work too
├── PODX3Dfx.exe              the original, not used
└── open-pod-x86_64.AppImage  or open-pod, open-pod.exe + *.dll, open-pod.app
```

Make the AppImage executable: `chmod +x open-pod-x86_64.AppImage`.

On macOS, the app is not notarized by Apple. Before the first start, run
`xattr -dr com.apple.quarantine open-pod.app` in the game's folder. Otherwise macOS refuses to
open it until allowed under System Settings → Privacy & Security, then runs it from a temporary
copy that does not find `DATA` beside it.

If `DATA` is somewhere else, a setup wizard at the first start asks for the game's folder and
keeps the choice. Or pass `--data /path/to/DATA`, or set `OPEN_POD_DATA_DIR`.

**From a disc image:** with only a POD disc image (`.cue` and `.bin`), start the game anywhere and
choose "A disc image" in the wizard, then its `.cue` file. The game copies `DATA` and the music
(the CD's audio track, as `Track02.flac`) into a folder you choose, beside the program by default.
No mounting needed. Or start with `--import /path/to/POD.cue`. A disc made into an image with any
ripping tool works the same.

**From GOG's installer:** choose "GOG's installer" in the wizard, then `setup_pod_….exe`. The game
unpacks `DATA` and `Track02.mp3` without installing, the same way. Or start with
`--import /path/to/setup_pod_….exe`. Each installer holds one language (English, French or
German).

### 3. Start

Run the AppImage, `open-pod`, `open-pod.exe` or `open-pod.app`. The first start is
borderless at the monitor's resolution with V-Sync on. The logo and intro play first; Escape
skips them.

## Controls

| Key | Player 1 | Player 2 |
|---|---|---|
| Accelerate, brake | Up, Down | I, K |
| Steer | Left, Right | J, L |
| Gear up, down | A, Z (the key left of X) | U, O |
| Next camera | F2 | Insert |

| Key | Action |
|---|---|
| Esc / pad Start | pause |
| Backspace | put player 1's car back on the track |
| F3 to F9 | HUD: rev counter, dial, radar, damage, ranking, time panel, track map (after `MAP`) |
| Ctrl+F / V, Ctrl+G / B | move the camera forward / back, up / down (one view only) |
| Ctrl+E, Ctrl+R | watch the next racer, in view 1 or view 2 (not online) |
| Ctrl+Y | restart the race (not online) |
| F1 (menus) | key chart |

The gearbox is automatic unless the car menu sets it to manual. To reverse, stop and then
change down. Gamepads with an SDL mapping (Xbox, PlayStation and the like) work in the menus
right away. To drive with one, bind it under Options → Controls.

## Configuration

### In the game

- **Options:** difficulty, damage, number of opponents, player names, music and effects
  volume, stereo, Dolby surround, and the intro.
- **Options → Controls:** six actions for each of two players. Choose an action, then press
  a key, a gamepad button or trigger, or push a stick. Escape cancels.
- **Options → Graphics:** BACK discards changes, OK applies them.

  | Row | Values |
  |---|---|
  | Mode | windowed, borderless, exclusive fullscreen |
  | Resolution | common sizes up to the monitor's |
  | Antialiasing | MSAA 4× (the default), off; from the next start |
  | V-Sync | on, off |
  | FPS limit | none, 60, 120, 240 |
  | Style | Software (the MMX version's files), 3dfx (the Voodoo version's), Optimized (the richer file of each) |
  | Split | horizontal (top / bottom), vertical (side by side, the default) |
  | Car choice | turning 3-D model (the default) or portrait |

  A style is offered only if its files are present for every track and car.

### Save folder

Settings, controls, records, ghosts, setups and championship saves are kept outside the
game's folder:

| System | Folder |
|---|---|
| Linux | `~/.local/share/open-pod/` |
| Windows | `%APPDATA%\open-pod\` |
| macOS | `~/Library/Application Support/open-pod/` |

You can change it with `--save-dir DIR` or `OPEN_POD_SAVE_DIR`.

| File | Contents |
|---|---|
| `settings.toml` | options, graphics, last track, car, cameras, unlocked mirrored tracks, the `DATA` folder chosen at the first start |
| `controls.toml` | key and gamepad bindings |
| `RECORDS/`, `FANTOME/`, `Params/`, `ChShip/` | best times, ghosts, car setups, championship saves |
| `Export/`, `Load/` | exported ghosts, ghosts to import |
| `BINARY/SCRIPTS/` | the car lists after a car swap |

The menus write `settings.toml` and `controls.toml`. You can edit them by hand while the game
is closed. A broken `settings.toml` falls back to the defaults.

## Game modes

### One player

**Main menu → One Player**, then one of these:

- **Single Race:** choose a track (or its mirror, once unlocked) and a car, then race against
  up to seven computer drivers. **Settings** on the car menu opens the car's setup: five
  values within a budget, saved per car. **Test** drives the setup alone on the test track.
- **Time Attack:** alone on the track.
  - **Three laps:** the best total.
  - **Free practice:** laps without an end.
  - **Ghost:** race a recorded best lap.

  The records and ghosts are saved per track and difficulty. Ghosts can be exported and
  imported.
- **Championships:**
  - **Simple:** the first 16 tracks.
  - **Custom:** up to 16 tracks of your choice.
  - **Random:** random tracks, random cars, or both.

  Points or times add up over the races, and damage carries from race to race. A simple or
  custom championship can be saved after races 4, 8 and 12, or after every race with
  `championship_saves = "every_race"` in `settings.toml`. Winning a simple championship
  unlocks that difficulty's mirrored tracks.

Between cars, **car swap** exchanges a slot for a bonus car.

**Records** on the main menu shows each track's best times.

After two minutes without input on the main menu, a demo race of computer drivers starts.

### Multi player

**Main menu → Multi Player** offers three switches; SPLIT combines with either of the others.

- **SPLIT:** two players on one screen, top / bottom or side by side (Options → Graphics).
- **NETWORK:** a LAN game. The port box beside it must be the same on every machine.
- **INTERNET:** a game across the internet, joined with a session key passed by the clipboard.

OK opens the **lobby**, where the host sets up the game:

| Choice | Meaning |
|---|---|
| SINGLE | one race; pick a track, ADD it, REVERSE to mirror it |
| CHPSHIP | a championship: NORMAL, RANDOM (TRACKS, CARS, BOTH) or CUSTOM; POINTS ranks by points or time |
| DUEL | the humans alone, no computer drivers |
| levels | difficulty and damage |

Then **CONTINUE**, and each player chooses a car.

**Split screen:** player 1 chooses a car, then player 2. Each player has their own camera,
HUD and controls. Championship saves are not available.

**Network (LAN):**

1. Every machine needs the same version of the game, and the 3dfx data (`.BL4`, `.BV4`) must
   be identical on all of them.
2. Host: NETWORK → OK → type a session name → **CREATE**.
3. The others: NETWORK → OK. The session appears in the list; click it to join.
4. In the lobby, players tick ready, chat by typing a message (click names to pick the
   recipients), and form teams by typing the same word. The host can kick a machine and set
   the car menu's countdown.
5. When the countdown reaches 0, the car shown races.

**Internet:**

1. Host: INTERNET → OK → **CREATE**. Within ten seconds the session key is copied to the
   clipboard, as the lobby says. Send it to the others, e.g. by chat. COPY AGAIN copies it
   once more.
2. The others copy the key and open INTERNET → OK. The game reads the clipboard and shows the
   key; click it to join.

Connections go peer to peer through NATs where possible, and through relays otherwise.

**Teams** (network, by typed words): 2+2, 3+3, 2+2+2, 4+4 or 2+2+2+2. With teams, no computer
drivers race, and championships rank the teams too.

Up to eight humans in all, two per machine with SPLIT. A machine that leaves, or is silent
for 5 s, has its players retired. Escape leaves the race and the session.

## Cheats

Type them during a race:

| Code | Effect |
|---|---|
| `RACE`*n* | end the race, with racer *n* first |
| `CHAMP`*n* | as `RACE`*n*, and the championship ends |
| `HOLIGAN` / `GARAG` | wreck / repair every car |
| `CRASH` | no damage, no collisions |
| `RETRO` | rear-view mirror |
| `MAP`, `LABEL` | F9 steps the map; names over the cars |
| `SCRSHOTS` | F12 saves a screenshot to the save folder |
| Tab, `FOX`*n* | racer *n*'s headlights on or off |
| `BONZAI` | the HUD's debug keys |

`RETRO`, `MAP` and `LABEL` work in one view only. Network races take only `MAP` and `LABEL`.

or in the menus:

| Code | Effect |
|---|---|
| `MIROR` | the mirrored tracks, for this session |
| `ROCKET` | setup budget 400 (on the setup screen) |
| `DURAL` | chromed car and a strong setup (on the setup screen) |
| `VALAY` | damage can be turned off at every difficulty (on the options) |
| `DFMSAVE` | a championship can be saved after any race (on the standings) |

## Troubleshooting

| Problem | Remedy |
|---|---|
| "POD data directory not found" | Put the program beside `DATA`, or use `--data` / `OPEN_POD_DATA_DIR`. `DATA` must contain `BINARY/`. Without `--data`, the setup wizard asks instead. |
| Import: "already holds DATA" | The import never overwrites: choose an empty folder. |
| Linux: the AppImage does not start | Install FUSE 2 (`libfuse2`), or run `./open-pod-x86_64.AppImage --appimage-extract-and-run`, or take the `.tar.gz`. Older than glibc 2.35: not supported. |
| No race music | `Track02.mp3`, `Track02.wav` or `Track02.flac` must be in the folder holding `DATA`. Without it, the music volume is hidden in the options. |
| Texts in another language than the system's | A GOG copy has only its own language's texts, POD has no English. Others fall back to English. |
| A style missing in Graphics | Its files (`.BL3`/`.BV3` or `.BL4`/`.BV4`) are incomplete. |
| Windows: HDR off, or colors too saturated | Exclusive fullscreen bypasses the desktop. Choose borderless. If it persists on NVIDIA, set "Vulkan/OpenGL present method" to "Prefer layered on DXGI Swapchain" in its control panel. |
| Stutter, or frames shown unevenly | Keep V-Sync on with the FPS limit at none, or at a divisor of the monitor's rate (60 at 120 Hz). |
| LAN: sessions do not show | Open UDP ports 1616 and 1617 (or your port and the next) in each machine's firewall, e.g. `sudo ufw allow 1616:1617/udp`. All machines need the same port. |
| LAN: "The host's game data differs from yours" | The `.BL4` / `.BV4` files differ. Copy the host's `DATA`. |
| "Network play needs the 3dfx data" | Only the Software files are present; network races run on the 3dfx files. |
| Internet: no session key appears | Copy the whole key. Bring the game window into focus, since the clipboard is read only then. |
| A gamepad does nothing in the race | Bind it under Options → Controls. No pad is bound by default. |
| Controls reset to defaults | `controls.toml` was unreadable (unknown key or action, or a race key like F2 bound). The log says why. |
| Settings look wrong | Delete `settings.toml` in the save folder; the defaults return. |

**Logs** go to the terminal (Linux) or the console window (Windows). On macOS, start
`open-pod.app/Contents/MacOS/open-pod` from the Terminal to see them. For more detail, set
`RUST_LOG=debug`.

## Building

### Requirements

* Rust ≥ 1.93 (edition 2024)
* CMake, a C compiler, clang/libclang and the X11/Wayland development headers. `raylib-sys`
  builds raylib from source.
* The FFmpeg 9 development libraries (`libavcodec`, `libavformat`, `libswscale`,
  `libswresample`, `pkg-config`) for the game's films, its music and a disc image's import
  (FLAC).
* The original game's `DATA` folder, which is **not** part of the repository (the GOG and
  Ubisoft releases have it). Put `open-pod` beside it, or point `OPEN_POD_DATA_DIR` or `--data`
  at it.

### Commands

```sh
cargo build --workspace
cargo test --workspace                       # real-data tests are skipped without game data
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check

cargo run --release -p open-pod              # the logo, the intro, the menus
cargo run --release -p open-pod -- --help    # all options

cargo run -p car-viewer                      # first car, BV3 (software renderer assets)
cargo run -p car-viewer -- --help            # all options

cargo run -p track-viewer                    # first track, BL3, view behind the grid
cargo run -p track-viewer -- --help          # all options
```

### Car viewer controls

| Input | Action |
|---|---|
| Right / Left | next / previous car |
| D | cycle damage state (intact, damaged, wrecked) |
| L | cycle detail (full model, LOD 1, LOD 2) |
| M | switch renderer (Software, 3dfx) |
| W / S | toggle wheels / shadow |
| F | toggle wireframe |
| G | toggle grid and axes |
| I | toggle info panel |
| R | reset camera |
| left drag / right drag / wheel | orbit / pan / zoom |

### Track viewer controls

| Input | Action |
|---|---|
| PgDn / PgUp | next / previous track |
| V / K | forward–reverse direction / AI-line difficulty |
| M / N | switch renderer / sky style |
| 1 / 2 | toggle road / decorations |
| 3 / 4 / 5 | toggle sky / pause animations / game view (field of view; Software: fog and far plane) |
| G / B / L / Z | toggle starting grid / beacons / AI lines / repair zones |
| F / I | toggle wireframe / info panel |
| R / T | start view / top view |
| W A S D, Q / E | fly; down / up (Shift faster, Ctrl slower) |
| drag / wheel | look around / jump forward |

### Layout

```
crates/open-pod-math     16.16 fixed-point types
crates/open-pod-pbdf     PBDF container (cipher, offset table), binary reader and writer
crates/open-pod-formats  pure parsers of the data formats
crates/open-pod-data     access to the game's DATA directory
crates/open-pod-mesh     render-agnostic geometry: meshes, texture atlas, car and track scenes
crates/open-pod-physics  car physics, collisions, race timing and AI, bit for bit
crates/open-pod-options  the driver's controls and the race's options
crates/open-pod-audio    the game's sounds and a mixer
crates/open-pod-input    bindings of keys and pads to driving actions
crates/open-pod-hud      the in-race HUD, as text draws
crates/open-pod-frame    what the front end draws, and the split screen's layout
crates/open-pod-menu     the front end: the original menus as draws
crates/open-pod-video    the game's films through FFmpeg
crates/open-pod-codec    sound through FFmpeg: the films' and the music's; CD audio to FLAC
crates/open-pod-disc     CD images without mounting: cue sheet, ISO 9660, CD audio
crates/open-pod-net      network races: messages, the UDP link, lockstep with rollback
crates/open-pod-iroh     network races over the internet through iroh
crates/open-pod-render   raylib adapter: GPU upload, cameras, drawing
crates/open-pod-device   raylib adapter: the audio output
apps/game                the game (open-pod)
apps/car-viewer          the car viewer
apps/track-viewer        the track viewer
```

## Acknowledgements

Thanks to [Nico Bendlin](https://nicode.net/) for his early documentation of the POD data formats.
Decades ago, it gave me the idea of re-implementing POD.

Huge thanks also to [Syroot](https://gitlab.com/Syroot). After I had given up my first prototype,
their repositories, documenting the data formats in even more detail, revived my interest and
helped this project greatly.

Their work for the POD community is awesome.

## Reporting issues

Open an [issue](https://github.com/wberger/open-pod/issues/new/choose) and fill in the form:
the version (`--version`), system, game data, graphics style, steps to reproduce and the log
(with `RUST_LOG=debug`). One problem per issue; try the latest release first.

## Contributing

`main` holds the releases, `develop` the next one. Branch features off `develop` and open pull
requests against it. CI runs fmt, clippy, the tests and `cargo deny` on every push and pull
request; a push to `main` releases the workspace version, with its notes from
[CHANGELOG.md](CHANGELOG.md).

## Licence

GPL-3.0-or-later; see [LICENSE](LICENSE) and [NOTICE](NOTICE).
