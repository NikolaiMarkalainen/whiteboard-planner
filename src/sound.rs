//! Little sounds, made from scratch so that there are no audio files to carry around.

use std::f32::consts::TAU;
use std::sync::OnceLock;

const RATE: usize = 44100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// The duck is squeezed.
    Squeak,
    /// The duck fills up with air again.
    Wheeze,
    Pin,
    Paper,
    Pen,
    Tick,
    Stamp,
}

const COUNT: usize = 7;

#[derive(Default)]
pub struct Sounds {
    pub muted: bool,
    #[cfg(test)]
    pub played: Vec<Sound>,
}

impl Sounds {
    pub fn play(&mut self, sound: Sound) {
        if self.muted {
            return;
        }
        #[cfg(test)]
        self.played.push(sound);
        #[cfg(not(test))]
        system::play(wave(sound));
    }
}

/// The sound as a WAV file: a 44 byte header, then 16 bit samples.
fn wave(sound: Sound) -> &'static [u8] {
    static WAVES: [OnceLock<Vec<u8>>; COUNT] = [const { OnceLock::new() }; COUNT];
    WAVES[sound as usize].get_or_init(|| {
        let samples = samples(sound);
        let size = samples.len() as u32 * 2;
        let mut out = vec![];
        out.extend(b"RIFF");
        out.extend((36 + size).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes()); // Uncompressed.
        out.extend(1u16.to_le_bytes()); // Mono.
        out.extend((RATE as u32).to_le_bytes());
        out.extend((RATE as u32 * 2).to_le_bytes());
        out.extend(2u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend(size.to_le_bytes());
        for s in samples {
            out.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        out
    })
}

/// Hiss between -1 and 1, the same every time.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Lets through what is around one pitch. `width` is how much, as a part of the pitch.
#[derive(Default)]
struct Band {
    low: f32,
    band: f32,
}

impl Band {
    fn pass(&mut self, input: f32, pitch: f32, width: f32) -> f32 {
        let f = 2.0 * (std::f32::consts::PI * pitch / RATE as f32).sin();
        self.low += f * self.band;
        let high = input - self.low - width * self.band;
        self.band += f * high;
        self.band * width
    }
}

fn samples(sound: Sound) -> Vec<f32> {
    let (seconds, loudness) = match sound {
        Sound::Squeak => (0.26, 0.50),
        Sound::Wheeze => (0.20, 0.22),
        Sound::Pin => (0.09, 0.45),
        Sound::Paper => (0.16, 0.22),
        Sound::Pen => (0.17, 0.12),
        Sound::Tick => (0.20, 0.20),
        Sound::Stamp => (0.24, 0.70),
    };
    let count = (seconds * RATE as f32) as usize;
    let mut noise = Noise(0x9E37_79B9);
    let (mut a, mut b) = (Band::default(), Band::default());
    let mut phase = 0.0;
    // Rises from nothing and falls back to it, peaking at `peak`.
    let bump = |t: f32, from: f32, peak: f32, to: f32| {
        let up = ((t - from) / (peak - from)).clamp(0.0, 1.0);
        let down = ((to - t) / (to - peak)).clamp(0.0, 1.0);
        up.min(down)
    };
    let sound = (0..count).map(|i| {
        let time = i as f32 / RATE as f32;
        let t = i as f32 / count as f32;
        let hiss = noise.next();
        match sound {
            Sound::Squeak | Sound::Wheeze => {
                // A reed in a rubber belly: the pitch jumps up as air rushes out, and
                // sags as it runs out. Filling up again is lower and breathier.
                let (pitch, reed, air) = match sound {
                    Sound::Squeak => {
                        let rise = 1.0 - (-t * 14.0).exp();
                        (620.0 + 560.0 * rise - 300.0 * t * t, 0.30, 0.10)
                    }
                    _ => (430.0 + 190.0 * (t * 3.0).sin(), 0.12, 0.16),
                };
                let flutter = 1.0 + 0.018 * (time * TAU * 38.0).sin();
                phase = (phase + pitch * flutter / RATE as f32).fract();
                let tone: f32 = (1..=7)
                    .map(|n| {
                        let n = n as f32;
                        (phase * n * TAU).sin() / n.powf(0.9)
                    })
                    .sum();
                let breath = a.pass(hiss, 2600.0, 0.6);
                let loud = bump(t, 0.0, 0.08, 1.0).powf(0.7);
                (tone * reed + breath * air * 3.0) * loud
            }
            Sound::Pin => {
                // The click of the plastic head, and the cork giving way under it.
                let click = a.pass(hiss, 3400.0, 0.35) * (-time * 420.0).exp() * 2.6;
                let cork = (time * TAU * (190.0 - 500.0 * time)).sin() * (-time * 62.0).exp();
                click + cork * 0.55
            }
            Sound::Paper => {
                let crackle = if b.pass(hiss, 90.0, 0.8).abs() > 0.02 {
                    1.0
                } else {
                    0.45
                };
                a.pass(hiss, 3000.0 + 1800.0 * t, 0.9) * bump(t, 0.0, 0.3, 1.0) * crackle * 0.5
            }
            Sound::Pen => {
                let grain = 0.65 + 0.35 * b.pass(hiss, 55.0, 0.5).signum();
                a.pass(hiss, 3600.0, 0.55) * bump(t, 0.0, 0.25, 1.0) * grain * 0.34
            }
            Sound::Tick => {
                // Two quick strokes, the second longer and going up.
                let first = bump(t, 0.0, 0.10, 0.26);
                let second = bump(t, 0.36, 0.55, 1.0) * 1.2;
                let pitch = if t < 0.3 { 2700.0 } else { 3000.0 + 1500.0 * t };
                a.pass(hiss, pitch, 0.5) * (first + second) * 0.5
            }
            Sound::Stamp => {
                let thud = (time * TAU * (118.0 - 160.0 * time)).sin() * (-time * 20.0).exp();
                let slap = a.pass(hiss, 1300.0, 0.9) * (-time * 95.0).exp();
                thud * 0.85 + slap * 1.3
            }
        }
    });
    let mut sound: Vec<f32> = sound.collect();
    let peak = sound.iter().fold(0.0, |m: f32, s| m.max(s.abs()));
    sound.iter_mut().for_each(|s| *s *= loudness / peak);
    // Ending abruptly would click.
    let fade = RATE / 200;
    for i in 0..fade {
        sound[count - 1 - i] *= i as f32 / fade as f32;
    }
    sound
}

#[cfg(all(windows, not(test)))]
mod system {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn PlaySoundW(sound: *const u8, module: *mut std::ffi::c_void, flags: u32) -> i32;
    }

    pub fn play(wave: &'static [u8]) {
        const ASYNC: u32 = 0x1;
        const NO_DEFAULT: u32 = 0x2;
        const MEMORY: u32 = 0x4;
        // SAFETY: `wave` is a complete WAV file, and lives as long as the program, as it
        // must when playing in the background.
        unsafe {
            PlaySoundW(
                wave.as_ptr(),
                std::ptr::null_mut(),
                ASYNC | NO_DEFAULT | MEMORY,
            );
        }
    }
}

#[cfg(all(not(windows), not(test)))]
mod system {
    use std::io::{ErrorKind, Write as _};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Hands the sound to a player that comes with the desktop. Linking a sound library
    /// instead would make the program need it just to start.
    pub fn play(wave: &'static [u8]) {
        static PLAYING: AtomicUsize = AtomicUsize::new(0);
        const PLAYERS: [(&str, &[&str]); 2] = [
            (
                "pacat",
                &[
                    "--playback",
                    "--client-name=Whiteboard Planner",
                    "--format=s16le",
                    "--rate=44100",
                    "--channels=1",
                    "--latency-msec=30",
                ],
            ),
            (
                "aplay",
                &["-q", "-t", "raw", "-f", "S16_LE", "-r", "44100", "-c", "1"],
            ),
        ];
        if PLAYING.fetch_add(1, Ordering::Relaxed) >= 5 {
            PLAYING.fetch_sub(1, Ordering::Relaxed);
            return;
        }
        std::thread::spawn(move || {
            for (player, options) in PLAYERS {
                let child = Command::new(player)
                    .args(options)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                match child {
                    Err(e) if e.kind() == ErrorKind::NotFound => continue,
                    Err(_) => break,
                    Ok(mut child) => {
                        if let Some(mut input) = child.stdin.take() {
                            let _ = input.write_all(&wave[44..]);
                        }
                        let _ = child.wait();
                        break;
                    }
                }
            }
            PLAYING.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Sound; COUNT] = [
        Sound::Squeak,
        Sound::Wheeze,
        Sound::Pin,
        Sound::Paper,
        Sound::Pen,
        Sound::Tick,
        Sound::Stamp,
    ];

    #[test]
    fn sounds_are_audible_without_clipping_and_end_quietly() {
        for sound in ALL {
            let samples = samples(sound);
            let peak = samples.iter().fold(0.0, |m: f32, s| m.max(s.abs()));
            assert!((0.1..=0.75).contains(&peak), "{sound:?} peaks at {peak}");
            assert!(samples.last().unwrap().abs() < 0.01, "{sound:?}");
            assert_eq!(wave(sound).len(), 44 + 2 * samples.len());
        }
    }

    /// Writes the sounds as files to listen to: `SOUNDS=/some/folder`
    #[test]
    #[ignore]
    fn write_sounds() {
        if let Ok(dir) = std::env::var("SOUNDS") {
            for sound in ALL {
                let file = format!("{sound:?}.wav").to_lowercase();
                std::fs::write(std::path::Path::new(&dir).join(file), wave(sound)).unwrap();
            }
        }
    }
}
