# open-pod

A re-implementation of *POD* (Planet of Death, 1997) in Rust: the original menus, races against
the computer drivers with the original physics and AI, split screen and network races.

open-pod is not affiliated with or endorsed by the rights holder of POD. It contains none of the
original game's code or data: it needs a copy of the game to play.

Disclaimer: open-pod was built with AI assistance.

`car-viewer` and `track-viewer` are interactive 3-D viewers for the car models and the tracks.

## Requirements

* Rust ≥ 1.88 (edition 2024)
* CMake, a C compiler, clang/libclang and the X11/Wayland development headers. `raylib-sys`
  builds raylib from source.
* The FFmpeg 9 development libraries (`libavcodec`, `libavformat`, `libswscale`,
  `libswresample`, `pkg-config`) for the game's films.
* The original game's `DATA` folder, which is **not** part of the repository (the GOG release
  has it). Put `open-pod` beside it, or point `OPEN_POD_DATA_DIR` or `--data` at it.

## Commands

```sh
cargo build --workspace
cargo test --workspace                       # real-data tests are skipped without game data
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check

cargo run --release -p open-pod              # the logo, the intro, the menus
cargo run --release -p open-pod -- --race    # AV1 on BELTANE at once, normal, 7 opponents, 3 laps
cargo run --release -p open-pod -- --race --track SKYRACE
cargo run --release -p open-pod -- --help    # all options

cargo run -p car-viewer                      # first car, BV3 (software renderer assets)
cargo run -p car-viewer -- --car ALIEN --variant bv4
cargo run -p car-viewer -- --data /path/to/DATA --car TRUCK --screenshot truck.png

cargo run -p track-viewer                    # first track, BL3, view behind the grid
cargo run -p track-viewer -- --track CANYON --variant bl4 --reverse
cargo run -p track-viewer -- --track ALDERON --overview --screenshot alderon.png
```

## Game options

| Option | Default | |
|---|---|---|
| `--race` | | skip the menus and race with the options below |
| `--track NAME` | `BELTANE` | track file name; with the menus, the first one chosen |
| `--car NAME` | `AV1` | car file name; with the menus, the first one chosen |
| `--difficulty easy\|normal\|hard` | `normal` | |
| `--damage off\|global\|local` | `local` | |
| `--opponents N` | `7` | 0–7 |
| `--laps N` | `3` | 1–9; with the menus, the track's |
| `--language en\|fr\|de\|es\|it` | `en` | menu pictures and HUD texts; mph in English, km/h otherwise |
| `--data DIR` | | the game's `DATA` directory |
| `--fps HZ`, `--no-vsync` | none, vsync | frame limit; the physics does not depend on it |

## Game controls

| Key | Action |
|---|---|
| Up, Down | accelerate, brake |
| Left, Right | steer |
| A, Z | gear up, gear down |
| F2 | next camera |
| Insert | split screen: player 2's next camera |
| F3 … F9 | HUD: rev counter, dial, radar, damage, ranking, time panel, track map |
| Backspace | back on the track |
| Esc | pause |

The controls screen (Options → Controls) rebinds the keys and pads.

## Car viewer controls

| Input | Action |
|---|---|
| Right / Left | next / previous car |
| D | cycle damage state (intact, damaged, wrecked) |
| L | cycle detail (full model, LOD 1, LOD 2) |
| W / S | toggle wheels / shadow |
| F | toggle wireframe |
| G | toggle grid and axes |
| I | toggle info panel |
| R | reset camera |
| left drag / right drag / wheel | orbit / pan / zoom |

## Track viewer controls

| Input | Action |
|---|---|
| PgDn / PgUp | next / previous track |
| V / K | forward–reverse direction / AI-line difficulty |
| 1 / 2 | toggle road / decorations |
| 3 / 4 / 5 | toggle sky / pause animations / game view (fog and far plane) |
| G / B / L / Z | toggle starting grid / beacons / AI lines / repair zones |
| F / I | toggle wireframe / info panel |
| R / T | start view / top view |
| W A S D, Q / E | fly; down / up (Shift faster, Ctrl slower) |
| drag / wheel | look around / jump forward |

## Layout

```
crates/open-pod-math     16.16 fixed-point types
crates/open-pod-pbdf     PBDF container (cipher, offset table), binary reader and writer
crates/open-pod-formats  pure parsers of the data formats
crates/open-pod-data     access to the game's DATA directory
crates/open-pod-mesh     render-agnostic geometry: meshes, texture atlas, car and track scenes
crates/open-pod-physics  car physics, collisions, race timing and AI, bit for bit
crates/open-pod-audio    the game's sounds and a mixer
crates/open-pod-input    bindings of keys and pads to driving actions
crates/open-pod-hud      the in-race HUD, as text draws
crates/open-pod-frame    what the front end draws, and the split screen's layout
crates/open-pod-menu     the front end: the original menus as draws
crates/open-pod-video    the game's films through FFmpeg
crates/open-pod-net      network races: messages, the UDP link, lockstep
crates/open-pod-iroh     network races over the internet through iroh
crates/open-pod-render   raylib adapter: GPU upload, cameras, drawing
apps/game                the game (open-pod)
apps/car-viewer          the car viewer
apps/track-viewer        the track viewer
```

## Contributing

`main` holds the releases, `develop` the next one. Branch features off `develop` and open pull
requests against it. CI runs fmt, clippy, the tests and `cargo deny` on every push and pull
request; a push to `main` releases the workspace version.

## Licence

GPL-3.0-or-later; see [LICENSE](LICENSE) and [NOTICE](NOTICE).
