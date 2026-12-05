// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests against the original films. They look for the data as `open-pod-data`'s tests do, and pass
//! with a notice when it is absent.

use std::path::PathBuf;

use open_pod_data::{DirSource, GameData, locate_data_dir};
use open_pod_video::{Decoded, Film, Music};

const RATE: u32 = 48_000;
/// `INTROPOD.AVI`'s second sound track.
const FRENCH: usize = 1;

fn film_path(name: &str) -> Option<PathBuf> {
    let Some(root) = locate_data_dir(None) else {
        eprintln!("POD data not found; skipping real-data test");
        return None;
    };
    Some(GameData::new(DirSource::new(root)).film_path(name).unwrap())
}

/// The last picture's time and the sound's length in milliseconds.
fn decode_all(film: &mut Film) -> (u32, usize) {
    let (mut last, mut sound) = (0, 0);
    while let Some(decoded) = film.decode().unwrap() {
        match decoded {
            Decoded::Picture(picture) => {
                assert_eq!(picture.rgba.len(), film.width() * film.height() * 4);
                assert!(picture.milliseconds >= last);
                last = picture.milliseconds;
            }
            Decoded::Sound(frames) => sound += frames.len() / 2,
        }
    }
    (last, sound * 1000 / RATE as usize)
}

/// The logo: one 640×480 picture for 2 s, silent.
#[test]
fn the_logo_is_silent() {
    let Some(path) = film_path("logo.avi") else {
        return;
    };
    let mut film = Film::open(&path, 0, RATE).unwrap();
    assert_eq!((film.width(), film.height()), (640, 480));
    assert!(!film.has_sound());
    assert_eq!(film.milliseconds(), 2002);
    assert_eq!(decode_all(&mut film), (0, 0));
}

/// The lost championship's outro: 5.2 s of pictures and sound.
#[test]
fn an_outro_has_pictures_and_sound() {
    let Some(path) = film_path("finpod2.avi") else {
        return;
    };
    let mut film = Film::open(&path, 0, RATE).unwrap();
    assert_eq!((film.width(), film.height()), (320, 240));
    assert!((5100..5300).contains(&film.milliseconds()));
    let (last, sound) = decode_all(&mut film);
    assert!((5000..5200).contains(&last), "{last}");
    assert!((5100..5300).contains(&sound), "{sound}");
}

/// The intro speaks the chosen language; a track it lacks gives the first.
#[test]
fn the_intro_speaks_the_chosen_language() {
    let Some(path) = film_path("intropod.avi") else {
        return;
    };
    let film = Film::open(&path, FRENCH, RATE).unwrap();
    assert!(film.sound_name().unwrap().starts_with("FRENCH"));
    assert_eq!((film.width(), film.height()), (320, 208));

    let film = Film::open(&path, 9, RATE).unwrap();
    assert!(film.sound_name().unwrap().starts_with("ENGLISH"));
}

/// The intro's B-frames show in order: from 47 s to 59 s no picture is closer to the one after
/// next than to the next, as when `FFmpeg`'s decoding order jumps back and forth.
#[test]
fn the_intro_runs_forward() {
    const FROM_MS: u32 = 1170 * 40;
    const TO_MS: u32 = 1470 * 40;
    let Some(path) = film_path("intropod.avi") else {
        return;
    };
    let mut film = Film::open(&path, 0, RATE).unwrap();
    let mut shown = Vec::new();
    while let Some(decoded) = film.decode().unwrap() {
        if let Decoded::Picture(picture) = decoded {
            if picture.milliseconds > TO_MS {
                break;
            }
            if picture.milliseconds >= FROM_MS {
                // Grey, every 4th pixel of every 4th row.
                let width = film.width() * 4;
                shown.push(
                    picture
                        .rgba
                        .chunks(width)
                        .step_by(4)
                        .flat_map(|row| row.chunks(16).map(|p| i32::from(p[1])))
                        .collect::<Vec<_>>(),
                );
            }
        }
    }
    let distance = |a: &[i32], b: &[i32]| {
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<i32>() as f32 / a.len() as f32
    };
    let jumps = shown
        .windows(3)
        .filter(|w| {
            let next = distance(&w[0], &w[1]);
            next > 2.0 && distance(&w[0], &w[2]) < next
        })
        .count();
    assert_eq!(jumps, 0);
}

/// The intro's first two B-frame groups, from 45 s, show every frame: none left out. (A group
/// cut short by an intra frame, as the next, loses its packed inter picture in `FFmpeg`.)
#[test]
fn the_intro_shows_every_frame() {
    const FRAME_MS: u32 = 40;
    const FROM_MS: u32 = 1131 * FRAME_MS;
    const TO_MS: u32 = 1160 * FRAME_MS;
    let Some(path) = film_path("intropod.avi") else {
        return;
    };
    let mut film = Film::open(&path, 0, RATE).unwrap();
    let mut times = Vec::new();
    while let Some(decoded) = film.decode().unwrap() {
        if let Decoded::Picture(picture) = decoded {
            if picture.milliseconds > TO_MS {
                break;
            }
            if picture.milliseconds >= FROM_MS {
                times.push(picture.milliseconds);
            }
        }
    }
    times.dedup();
    let expected: Vec<_> = (FROM_MS..=TO_MS).step_by(FRAME_MS as usize).collect();
    assert_eq!(times, expected);
}

/// The picture shown at `ms` in a full decode.
fn shown_at(film: &mut Film, ms: u32) -> Vec<u8> {
    let mut shown = Vec::new();
    while let Some(decoded) = film.decode().unwrap() {
        if let Decoded::Picture(picture) = decoded {
            if picture.milliseconds > ms {
                break;
            }
            shown = picture.rgba;
        }
    }
    shown
}

/// A film stopped holds its last but one frame: the intro's is the POD plate, 5979 of 5981 at 25
/// per second; the same picture the film shows then.
#[test]
fn a_stopped_film_holds_its_last_but_one_frame() {
    const PLATE_MS: u32 = 5979 * 40;
    for (name, at) in [("finpod2.avi", None), ("intropod.avi", Some(PLATE_MS))] {
        let Some(path) = film_path(name) else {
            return;
        };
        let mut film = Film::open(&path, 0, RATE).unwrap();
        // Some pictures decoded already, as when Escape stops it.
        for _ in 0..50 {
            film.decode().unwrap();
        }
        let closing = film.closing_picture().unwrap().expect("a picture");
        if let Some(at) = at {
            assert_eq!(closing.milliseconds, at);
        }
        let mut full = Film::open(&path, 0, RATE).unwrap();
        assert!(
            shown_at(&mut full, closing.milliseconds) == closing.rgba,
            "{name}"
        );
    }
}

/// The GOG release's game folder in this repository, which has `Track02.mp3`.
const GOG_DATA: &str = "context/POD2_0_GOG/DATA";

fn music_path() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    let found = cwd
        .ancestors()
        .map(|dir| dir.join(GOG_DATA))
        .find(|dir| dir.is_dir())
        .and_then(|dir| GameData::new(DirSource::new(dir)).music_path());
    if found.is_none() {
        eprintln!("GOG data not found; skipping real-data test");
    }
    found
}

/// GOG's `Track02.mp3` decodes to stereo at the output's rate: its first 10 s.
#[test]
fn the_gog_music_decodes() {
    let Some(path) = music_path() else { return };
    let mut music = Music::open(&path, RATE).unwrap();
    let mut frames = 0;
    let mut loudest: f32 = 0.0;
    while frames < RATE as usize * 10 {
        let Some(sound) = music.decode().unwrap() else {
            panic!("ended after {frames} frames");
        };
        frames += sound.len() / 2;
        loudest = sound.iter().fold(loudest, |l, s| l.max(s.abs()));
    }
    assert!(loudest > 0.1, "{loudest}");
}
