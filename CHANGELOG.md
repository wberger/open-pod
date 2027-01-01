# Changelog

Each release's section is its release notes on GitHub.

## Unreleased

**Network and internet games need this version on every machine.**

### Packages

* The AppImage updates itself through AppImageUpdate and app managers (zsync update
  information, a `.zsync` file with each release), and carries AppStream metadata: a description
  and screenshots for the AppImage catalog and software centres.

### Controls

* The screensaver and screen lock no longer start while the game runs, e.g. racing with a
  gamepad.
* Gamepad rumble on hits, landings, bumps and repairs, as the original's force-feedback build,
  while the car's body scrapes the road, and while its tyres smoke.
  `rumble = "off"` in `settings.toml` turns it off; Shift+F switches it during a race. Linux and
  Windows.

### Race

* No false "wrong way" sign: on SKYRACE's lane under the upper road, and right after the lap
  line, e.g. on DOWNTOWN. The car's place on the track is followed as in the original.

### Graphics

* Faster sky on slow graphics: the sky and the background are drawn only where they can show.

## 1.4.0

Plays from a POD disc image or GOG's installer: a setup wizard imports the game's data and music,
no mounting or installing needed. Also new: an antialiasing option and smoother frame pacing with
V-Sync, bug fixes, performance improvements.

**Network and internet games need this version on every machine:** 1.4.0 can't play with 1.3.0 or older.

### Setup

* Without the game's data, a setup wizard asks for the game's folder, a disc image or GOG's
  installer, or quits. It replaces the folder dialog.
* Disc images (a cue sheet with its `.bin` files) are read directly, without mounting: `DATA` is
  copied from the ISO 9660 data track, and the CD-DA audio track is encoded to FLAC
  (`Track02.flac`). The target folder is chosen, beside the program by default. Progress is shown;
  Escape cancels. A folder that already holds `DATA` is refused.
* GOG's installer (`setup_pod_….exe`, Inno Setup, any language) is extracted the same way, without
  running it: `DATA` and `Track02.mp3`.
* `--import FILE` (`.cue` or `.exe`) opens the wizard at the import.
* The race music also plays from `Track02.flac`.

### Graphics

* Options → Graphics: antialiasing, 4× MSAA (the default) or off, applied at the next start. Off
  lowers the GPU load.
* Delta-time snapping: with V-Sync, measured frame times are rounded to whole refresh intervals,
  so the interpolated motion stays even when frame timing jitters near the GPU's limit. Variable
  refresh rates (G-Sync, FreeSync) are not snapped.
* Loading screen: the progress bar advances per loaded asset, as in the original, instead of by
  time. On slow machines it showed no progress.
* Lower CPU time per frame: unchanged shader uniforms are no longer sent, uniform locations are
  cached, skid mark and smoke meshes are uploaded only when they change, and text drawing no
  longer copies its glyph keys.

### Race

* Ranking: a car crossing the line no longer leads for a moment. Its lap counted before its
  position on the driving graph wrapped to the new lap; that position now counts as past the
  line, as in the original.

## 1.3.0

Adds an attract mode, which starts automatically when the game is left idle on the main menu. Also
new: bug fixes and performance improvements.

**Network and internet games need this version on every machine:** 1.3.0 can't play with 1.2.6 or older.

### Attract mode

* After two minutes on the main menu, a demo race of computer drivers starts. Further waits show
  the credits, then the records. Any key or click ends the demo race.

### Race

* An overtake shows in the ranking at once, also when a car falls back.
* Computer drivers take hidden shortcuts only once they are open.
* Computer drivers no longer shift into reverse during the countdown.

### Menus

* A name typed into an empty setup slot replaces the "...".
* Championship: going back from the next track to the standings no longer counts a race too many.
* The mouse no longer highlights the track and car previews, where keys and gamepad got stuck.
* `settings.toml`: `championship_saves = "every_race"` offers Save after every race of a simple
  or custom championship, not only after races 4, 8 and 12.

### Camera and graphics

* A car put back on the track has the camera behind it at once.
* `RETRO`: the scenery no longer hides parts of the rear-view mirror.
* Split screen is side by side by default.
* Computer drivers' cars leave skid marks and tyre smoke too, not only the players'.
* 3dfx and Optimized styles: distant parts of the track are no longer cut off at the far plane.
  This does *not* resolve pop-in, as the rendering still follows the original's track sector
  visibility rules to avoid severe rendering issues.
* The cars' shadows flicker less on the road.
* 3dfx and Optimized styles: mirroring floors and walls reflect the cars (`SEWER`, `PLANT21`,
  `LOON`, `SPIN`), as in the original's 3dfx version.

### Performance

* Cars and objects are lit on the graphics card, and what is out of view is not drawn. The graphics
  stay the same, apart from tiny differences in the light.
* Network races no longer lose about 2 ms once a second to a check that all machines agree.

## 1.2.6

Internet games are easier to join. Also new: the `FOX` cheat, and smaller fixes.

### Network

* The session key is explained on screen. The host's lobby says when the key is in the
  clipboard, and COPY AGAIN copies it once more. The others see one panel instead of the 8
  slots: it asks for the key, then shows it; a click joins.

### Graphics

* 3dfx and Optimized styles: no distance fog, as in the original's 3dfx version.
* 3dfx and Optimized styles: faces between light and shade blend as on a Voodoo card.
* Objects beside the track catch the light by the camera's angle, as in the original. In split
  screen, each view is lit for its own camera.
* Headlights cheat: Tab, then `FOX` and a racer's number, turns that racer's
  headlights on or off.

### Camera

* The chase camera starts at the original's distance and height.

### Menus

* `MIROR` makes the mirror button and the lobby's REVERSE usable at once, not only after the
  screen is opened again.

## 1.2.5

open-pod now runs on Macs with Apple Silicon. Linux gets a second package, a plain archive.

### macOS

* `open-pod-macos-arm64.zip` holds `open-pod.app`, for macOS 11 or newer. Apple has not notarized
  it: the README has the command needed before the first start.

### Linux

* `open-pod-linux-x86_64.tar.gz` holds the program as a plain file, for systems on which the
  AppImage does not start.
* FFmpeg is now part of the program. Virus scanners took its small `libavformat.so` for a trojan.
  Some also flag AppImage's own official launcher, a false positive too: the archive does not
  have it.

## 1.2.4

Windows: borderless keeps HDR and its colors on NVIDIA cards too.

### Graphics

* Windows: borderless is 2 pixels larger than the monitor. At exactly its size, NVIDIA's driver
  could still take the display exclusively: HDR turned off, or the colors were too saturated.

## 1.2.3

With the data of POD's first release, pressing and releasing the throttle now sound as in the
original.

### First release

* The throttle's sounds play: one when pressed, one when released, pitched by the engine speed.
  The Gold edition's data lacks them, so it sounds as before.

## 1.2.2

Windows: borderless no longer takes the display exclusively, which turned HDR off. It is now the
first start's mode.

### Graphics

* Windows: borderless is a plain window over the whole monitor, leaving the display mode and HDR
  to the desktop. Exclusive fullscreen still changes the display mode: with HDR, choose
  borderless.
* The first start is borderless instead of exclusive fullscreen. A saved mode stays: change it in
  the graphics options.

## 1.2.1

POD's first release, with 16 tracks, now plays: it stopped after the intro. Without a language
set, the game takes the system's.

### First release

* Its menus load: their headers are shorter than the Gold edition's.
* The multiplayer screen opens: it lacks Gold's GAME SERVICE button.
* Car lists saved with the Gold edition, naming cars the first release lacks, give way to the
  shipped ones.

### Language

* Without a language set, the system's, else English, else the first one installed.

## 1.2.0

The tracks now behave as in the original: hidden shortcuts open, every track sound plays, and
animated objects move as they should. After the finish line, a computer driver takes your car.
The chase camera in MINE stays behind the car. The graphics options explain each style and
preview it on three tracks. Text and the lens flare no longer show thin lines at their edges.

### Tracks

* The tracks' events run as in the original, in one interpreter for every event chain.
* Hidden shortcuts open when a track reveals them; computer drivers then take them.
* After the finish line, a computer driver drives your car on.
* Every track sound plays: speakers, sounds at beacons, the echo a track sets for your car.
* Animated objects follow their own events and placements.

### Camera

* MINE: the chase camera sat on the car, then between its wheels. A camera mode now sets the
  height and distance a track's free restores, as in the original.

### Graphics

* Graphics options: captions above and below the preview name each style's look and assets.
* The preview shows POMPEII, DOWNTOWN and VEITLAND in turn: the sky, the panorama, the lens
  flare.
* With anti-aliasing, the edges of letters, pictures and lens-flare sprites took the texels next
  to them: thin lines beside letters, square outlines around the flare. They are gone.
* German: captions and options without dashes.

### Project

* Issue forms for bug reports and feature requests.
