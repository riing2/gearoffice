// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (c) ibis inc.
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.
//! The 18 sounds a slide's transition can play (画面切り替えの音: アプライズ… of PowerPoint's list), shipped with the desktop apps as Ogg Vorbis (`sounds/<author>/<id>.ogg`: CC0
//! sounds of Kenney and OpenGameArt's authors and five of ibis inc.'s own; see each folder's README.md and `scripts/transition-sounds/build.py`) and given back as WAV
//! (what PowerPoint embeds in a `.pptx`). The browser version carries none of them (it fetches them when they are needed: `resource-list.txt`).

/// The id of a sound by its name in the menu ("Cash Register" is `cash-register`).
pub fn id_of(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace(' ', "-")
}

/// The Ogg Vorbis file of the sound called `name`, when this build carries it (or, in the browser, when the page has fetched it: `provide`).
pub fn ogg(name: &str) -> Option<std::borrow::Cow<'static, [u8]>> {
    let id = id_of(name);
    if let Some(bytes) = ogg_of_id(&id) {
        return Some(std::borrow::Cow::Borrowed(bytes));
    }
    fetched().lock().ok()?.get(&id).map(|b| std::borrow::Cow::Owned(b.clone()))
}

fn fetched() -> &'static std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>> {
    static FETCHED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>> = std::sync::OnceLock::new();
    FETCHED.get_or_init(Default::default)
}

/// Keep the Ogg Vorbis file `bytes` of the sound `id` that was fetched (the browser version carries none; `ibis_office_shell::resource_list` says where they are).
pub fn provide(id: &str, bytes: Vec<u8>) {
    if let Ok(mut map) = fetched().lock() {
        map.insert(id.to_string(), bytes);
    }
}

macro_rules! sounds {
    ($($id:literal => $path:literal),* $(,)?) => {
        #[cfg(not(target_family = "wasm"))]
        fn ogg_of_id(id: &str) -> Option<&'static [u8]> {
            match id {
                $($id => Some(include_bytes!($path) as &'static [u8]),)*
                _ => None,
            }
        }
        #[cfg(target_family = "wasm")]
        fn ogg_of_id(_: &str) -> Option<&'static [u8]> {
            None
        }
        /// The ids of the sounds (13 CC0 Ogg Vorbis + 5 independently synthesized procedural WAV sounds).
        pub const IDS: &[&str] = &[
            "applause", "arrow", "bomb", "breeze", "camera", "cash-register",
            "chime", "click", "coin", "drum-roll", "explosion", "hammer",
            "laser", "push", "suction", "typewriter", "voltage", "wind",
        ];
    };
}

sounds! {
    "applause" => "../sounds/opengameart/applause.ogg",
    "bomb" => "../sounds/kenney/bomb.ogg",
    "camera" => "../sounds/kenney/camera.ogg",
    "chime" => "../sounds/kenney/chime.ogg",
    "click" => "../sounds/kenney/click.ogg",
    "coin" => "../sounds/kenney/coin.ogg",
    "explosion" => "../sounds/kenney/explosion.ogg",
    "hammer" => "../sounds/kenney/hammer.ogg",
    "laser" => "../sounds/kenney/laser.ogg",
    "push" => "../sounds/kenney/push.ogg",
    "suction" => "../sounds/kenney/suction.ogg",
    "typewriter" => "../sounds/opengameart/typewriter.ogg",
    "voltage" => "../sounds/kenney/voltage.ogg",
}

/// Independently synthesized procedural PCM audio (22,050 Hz mono) for the 5 slide transition
/// sounds previously supplied by upstream `sounds/ibis/*.ogg` (zero upstream audio assets embedded).
fn synthesize_gear_sound(id: &str) -> Option<(Vec<i16>, u32)> {
    const RATE: u32 = 22_050;
    let f_rate = RATE as f32;
    let mut lcg: u32 = 0x5EED_CAFE;
    let mut next_noise = || -> f32 {
        lcg = lcg.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((lcg >> 16) as f32 / 32_768.0) - 1.0
    };
    let samples: Vec<i16> = match id {
        "arrow" => {
            let n = (RATE as f32 * 0.28) as usize;
            let mut lp = 0.0f32;
            (0..n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    let env = (t * std::f32::consts::PI).sin().powf(1.5);
                    let freq = 1_400.0 - 950.0 * t;
                    let tone = (2.0 * std::f32::consts::PI * freq * (i as f32 / f_rate)).sin();
                    lp = lp * 0.85 + next_noise() * 0.15;
                    ((tone * 0.35 + lp * 0.65) * env * 14_000.0) as i16
                })
                .collect()
        }
        "breeze" => {
            let n = (RATE as f32 * 0.65) as usize;
            let mut lp = 0.0f32;
            (0..n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    let env = (t * std::f32::consts::PI).sin();
                    lp = lp * 0.94 + next_noise() * 0.06;
                    (lp * env * 18_000.0) as i16
                })
                .collect()
        }
        "cash-register" => {
            let n = (RATE as f32 * 0.55) as usize;
            (0..n)
                .map(|i| {
                    let sec = i as f32 / f_rate;
                    let env = (-sec * 7.5).exp();
                    let bell = (2.0 * std::f32::consts::PI * 2_093.0 * sec).sin() * 0.6
                        + (2.0 * std::f32::consts::PI * 3_136.0 * sec).sin() * 0.4;
                    (bell * env * 18_000.0) as i16
                })
                .collect()
        }
        "drum-roll" => {
            let n = (RATE as f32 * 0.90) as usize;
            let mut lp = 0.0f32;
            (0..n)
                .map(|i| {
                    let sec = i as f32 / f_rate;
                    let t = i as f32 / n as f32;
                    let pulse = ((sec * 18.0 * std::f32::consts::PI).sin().abs()).powf(0.6);
                    let env = (0.3 + 0.7 * t) * (1.0 - (t * 8.0 - 7.0).clamp(0.0, 1.0));
                    lp = lp * 0.72 + next_noise() * 0.28;
                    let body = (2.0 * std::f32::consts::PI * 165.0 * sec).sin() * 0.35;
                    ((lp * 0.75 + body) * pulse * env * 16_000.0) as i16
                })
                .collect()
        }
        "wind" => {
            let n = (RATE as f32 * 0.85) as usize;
            let mut lp = 0.0f32;
            (0..n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    let env = (t * std::f32::consts::PI).sin().powf(1.2);
                    let alpha = 0.03 + 0.09 * (t * std::f32::consts::PI).sin();
                    lp = lp * (1.0 - alpha) + next_noise() * alpha;
                    (lp * env * 22_000.0) as i16
                })
                .collect()
        }
        _ => return None,
    };
    Some((samples, RATE))
}

/// Ogg Vorbis bytes decoded to 16-bit mono PCM and its sample rate (the channels averaged).
pub fn decode_ogg(bytes: &[u8]) -> Option<(Vec<i16>, u32)> {
    use lewton::inside_ogg::OggStreamReader;
    let mut reader = OggStreamReader::new(std::io::Cursor::new(bytes)).ok()?;
    let channels = usize::from(reader.ident_hdr.audio_channels).max(1);
    let rate = reader.ident_hdr.audio_sample_rate;
    let mut out: Vec<i16> = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl().ok()? {
        for frame in packet.chunks_exact(channels) {
            out.push((frame.iter().map(|&s| i32::from(s)).sum::<i32>() / channels as i32) as i16);
        }
    }
    Some((out, rate))
}

/// A WAV file (RIFF PCM, 16-bit, mono) of `samples` at `rate`.
pub fn wav_bytes(samples: &[i16], rate: u32) -> Vec<u8> {
    let data = samples.len() * 2;
    let mut w = Vec::with_capacity(44 + data);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data as u32).to_le_bytes());
    for s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

/// The sound called `name` as a WAV file, for embedding in a `.pptx` and for the player.
pub fn wav(name: &str) -> Option<Vec<u8>> {
    let id = id_of(name);
    if let Some((samples, rate)) = synthesize_gear_sound(&id) {
        return Some(wav_bytes(&samples, rate));
    }
    let (samples, rate) = decode_ogg(&ogg(name)?)?;
    Some(wav_bytes(&samples, rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_of_the_menu_is_there_as_a_wav_of_a_second_or_so() {
        for name in ["Applause", "Arrow", "Bomb", "Breeze", "Camera", "Cash Register", "Chime", "Click", "Coin", "Drum Roll", "Explosion", "Hammer", "Laser", "Push", "Suction", "Typewriter", "Voltage", "Wind"] {
            #[cfg(not(target_family = "wasm"))]
            {
                let wav = wav(name).unwrap_or_else(|| panic!("{name}"));
                assert_eq!(&wav[..4], b"RIFF");
                let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
                let seconds = (wav.len() - 44) as f64 / (f64::from(rate) * 2.0);
                assert!((0.03..=3.1).contains(&seconds), "{name}: {seconds} s");
                // Not silent.
                assert!(wav[44..].chunks_exact(2).any(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 500), "{name} is silent");
            }
        }
        assert_eq!(IDS.len(), 18);
        assert_eq!(id_of("Cash Register"), "cash-register");
    }
}
