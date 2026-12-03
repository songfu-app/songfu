//! Opening a song in the background: the chart, the lyrics and the song's audio (decoded at the engine's rate; a
//! stemmed feedpak's stems each decoded and mixed as the pack sets them, P20.3), with the loading card meanwhile
//! (port of rsplay/app.py `open_song` / `draw_loading`).

use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use eframe::egui;
use egui::{Align2, Painter, Rect, pos2, vec2};
use qrs_audio::decode::{SongBuffer, decode, to_song_buffer};
use qrs_audio::stems::StemSet;
use qrs_formats::lyrics::Line;
use qrs_formats::{Arrangement, Keys, Package};
use qrs_library::SongEntry;
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::{pixels, px};

use crate::library::{centerx, ipx, snap, trunc_px, txt};

pub struct Loaded {
    pub g: usize,
    pub entry: SongEntry,
    /// The part's key.
    pub part: String,
    pub arr: Arrangement,
    pub lyrics: Vec<Line>,
    pub song: Option<SongBuffer>,
    /// A stemmed feedpak's stems (`song` is their mix as the pack sets it).
    pub stems: Option<std::sync::Arc<StemSet>>,
    pub audio_error: String,
    /// The song's key from all its parts (P49.1: one key signature per song, `keyguess::parts_key`), at sounding pitch.
    pub key: Option<qrs_analysis::keyguess::Key>,
    /// The song's chord chart, when it has one (new in this fork).
    pub chords: Option<qrs_formats::ireal::ChordPart>,
    /// The song's harmony track (feedpak `harmony.json`), drawn over the tab and the staff (new in this fork).
    pub harmony: Option<qrs_formats::harmony::Harmony>,
}

pub struct Loading {
    pub title: String,
    pub started: Instant,
    rx: Receiver<Result<Loaded, String>>,
    /// Screenshot mode's stand-in: the sender kept so it never finishes.
    stub: Option<std::sync::mpsc::Sender<Result<Loaded, String>>>,
}

impl Loading {
    /// Start reading row `g`'s song `e` (part `part`), decoding its audio at `rate` (None: no engine, no audio).
    /// `sound_set`: the instrument sounds a chord chart's backing is played with (none: no backing).
    pub fn start(
        g: usize,
        e: &SongEntry,
        part: &str,
        keys: &Keys,
        rate: Option<u32>,
        sound_set: Option<std::path::PathBuf>,
    ) -> Loading {
        let (tx, rx) = channel();
        let (entry, part_key, keys) = (e.clone(), part.to_string(), keys.clone());
        let title = e.display_title();
        std::thread::Builder::new()
            .name("qrs-open-song".into())
            .spawn(move || {
                let res = (|| -> Result<Loaded, String> {
                    let sk = (!entry.song_key.is_empty()).then_some(entry.song_key.as_str());
                    let mut pkg = Package::open(&entry.path, &keys, sk).map_err(|e| e.to_string())?;
                    let arr = pkg.load(Some(&part_key), 1.0).map_err(|e| e.to_string())?;
                    // the song's key from every part (a part that won't load is left out)
                    let others: Vec<Arrangement> = pkg
                        .arrangements
                        .clone()
                        .iter()
                        .filter(|i| i.key != part_key)
                        .filter_map(|i| pkg.load_info(i, 1.0).ok())
                        .collect();
                    let key = qrs_analysis::keyguess::parts_key(std::iter::once(&arr).chain(others.iter()));
                    // lyrics are a nice-to-have: never block the song on them
                    let lyrics = pkg.load_lyrics().unwrap_or_default();
                    let chords = pkg.chord_part();
                    let harmony = pkg.harmony();
                    let mut audio_error = String::new();
                    // a stemmed feedpak: every stem (one that won't decode falls back to the single-stem path)
                    let mut stems = match (rate, qrs_formats::song_audio::song_stems(&mut pkg)) {
                        (Some(rate), Ok(Some((stems, full)))) => match StemSet::decode(rate, stems, full) {
                            Ok(set) => Some(std::sync::Arc::new(set)),
                            Err(e) => {
                                crate::applog::write(&format!("{}: stems: {e}", entry.path));
                                None
                            }
                        },
                        _ => None,
                    };
                    // a chord chart with no recording: its backing, piano, bass and drums, played with the sound set
                    // (new in this fork, plan item 16)
                    if stems.is_none()
                        && let (Some(rate), Some(part), Some(set)) =
                            (rate, chords.as_ref(), sound_set.as_deref())
                    {
                        stems = backing_stems(part, set, rate).map(std::sync::Arc::new);
                    } else if let (Some(rate), Some(part), Some(set), Some(rec)) = (
                        rate,
                        chords.as_ref().filter(|c| c.on.is_some()),
                        sound_set.as_deref(),
                        stems.as_ref(),
                    ) {
                        // a chart laid on a recording: its backing on the recording's beats, beside the recording's
                        // own stems, switched off (each instrument is played real or synth: the lead sheet's keys)
                        stems = Some(std::sync::Arc::new(with_synth_stems(rec, part, set, rate)));
                    }
                    let song = match rate {
                        None => None,
                        Some(_) if stems.is_some() => stems.as_ref().map(|s| s.mix(&s.default_mix())),
                        Some(rate) => match qrs_formats::song_audio::song_audio(&mut pkg, false) {
                            Ok(Some(enc)) => match decode(&enc)
                                .map_err(|e| e.to_string())
                                .and_then(|pcm| to_song_buffer(pcm, rate).map_err(|e| e.to_string()))
                            {
                                Ok(b) => Some(b),
                                Err(e) => {
                                    audio_error = e;
                                    None
                                }
                            },
                            Ok(None) => {
                                audio_error = "the song has no audio".into();
                                None
                            }
                            Err(e) => {
                                audio_error = e.to_string();
                                None
                            }
                        },
                    };
                    Ok(Loaded {
                        g,
                        entry,
                        part: part_key,
                        arr,
                        lyrics,
                        song,
                        stems,
                        audio_error,
                        key,
                        chords,
                        harmony,
                    })
                })();
                let _ = tx.send(res);
            })
            .ok();
        Loading {
            title,
            started: Instant::now(),
            rx,
            stub: None,
        }
    }

    /// A loading card that never finishes (screenshot mode).
    pub fn stub(title: &str) -> Loading {
        let (tx, rx) = channel();
        Loading {
            title: title.into(),
            started: Instant::now(),
            rx,
            stub: Some(tx),
        }
    }

    pub fn is_stub(&self) -> bool {
        self.stub.is_some()
    }

    /// The result once it's ready.
    pub fn poll(&self) -> Option<Result<Loaded, String>> {
        self.rx.try_recv().ok()
    }

    /// The song's title on a raised card, with three lights taking turns to come on (laid out in the Python app's
    /// whole pixels, as the library).
    pub fn draw(&self, p: &Painter, area: Rect) {
        let th = t();
        let ctx = p.ctx();
        let (w, h) = (ipx(area.width()), ipx(area.height()));
        let tw = text::width(ctx, &self.title, Style::new(22.0, 800, th.text)).min(trunc_px(w * 0.6));
        let (cw, ch) = (px(300.0).max(tw + px(52.0)), px(150.0));
        // card.center = (w // 2, h // 2)
        let card = Rect::from_min_size(
            area.min
                + vec2(
                    pixels((w / 2.0).floor() as f32) - snap(cw / 2.0),
                    pixels((h / 2.0).floor() as f32) - snap(ch / 2.0),
                ),
            vec2(cw, ch),
        );
        paint::raised(p, card, Some(26.0), 8.0, Fill::Base, 0.0);
        let mid = centerx(card);
        txt(
            p,
            &self.title,
            pos2(mid, card.min.y + px(26.0)),
            22.0,
            th.text,
            800,
            Align2::CENTER_TOP,
            Some(card.width() - px(52.0)),
        );
        let lit = (self.started.elapsed().as_secs_f32() * 3.0) as usize % 3;
        for i in 0..3 {
            let c = pos2(mid - px(24.0) + i as f32 * px(24.0), card.min.y + px(80.0));
            if i == lit {
                paint::led(p, c, 12.0, th.accent);
            } else {
                paint::dot(p, c, 6.0, th.unlit);
            }
        }
        txt(
            p,
            "Loading…",
            pos2(mid, card.max.y - px(24.0)),
            14.0,
            th.caption,
            500,
            Align2::CENTER_BOTTOM,
            None,
        );
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
    }
}

/// A chord chart's backing as stems: piano, bass and drums, made with the sound set in `set` (each a few tenths of a
/// second for a chart three choruses long). None when the sound set can't be read.
pub fn backing_stems(
    part: &qrs_formats::ireal::ChordPart,
    set: &std::path::Path,
    rate: u32,
) -> Option<StemSet> {
    let set = crate::sounds::load(set).ok()?;
    let [piano, bass, drums] =
        qrs_audio::backing::stems(part, &set, rate, None, &std::sync::atomic::AtomicBool::new(false))?;
    let frames = piano.len() / 2;
    let stem = |id: &str, name: &str, samples: Vec<i16>| qrs_audio::stems::Stem {
        info: qrs_formats::feedpak::StemInfo {
            id: id.into(),
            name: name.into(),
            file: String::new(),
            default: true,
        },
        samples: std::sync::Arc::new(samples),
    };
    Some(StemSet {
        rate,
        frames,
        stems: vec![
            stem("piano", "Piano", piano),
            stem("bass", "Bass", bass),
            stem("drums", "Drums", drums),
        ],
        full: None,
    })
}

#[cfg(test)]
mod backing_tests {
    use super::*;
    use qrs_formats::ireal::{Chart, ChordPart};

    fn chart() -> Chart {
        Chart {
            title: "Made Up".into(),
            composer: "Tester Ann".into(),
            style: "Medium Swing".into(),
            key: "C".into(),
            comp_style: String::new(),
            bpm: 0,
            repeats: 0,
            // 32 bars: AABA of eight
            progression: "*A{T44C^7 |A-7 |D-7 |G7 |E-7 |A7 |D-7 |G7 }*B[F^7 |F-7 |E-7 |A7 |D-7 |G7 |C^7 |G7 ]*A[C^7 |A-7 |D-7 |G7 |E-7 |A7 |D-7 G7 |C^7 Z".into(),
        }
    }

    #[test]
    fn a_new_tempo_makes_a_backing_of_the_new_length() {
        let dir = std::env::temp_dir().join(format!("qrs-backing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sf2 = dir.join("tiny.sf2");
        std::fs::write(&sf2, qrs_audio::gm::tiny_sf2("Tiny", 0)).unwrap();
        let rate = 22050;
        let mut lengths = Vec::new();
        for bpm in [120.0, 60.0] {
            let p = ChordPart::new(&chart(), bpm, 3).unwrap();
            assert_eq!(p.bars.len(), 96);
            let set = backing_stems(&p, &sf2, rate).unwrap();
            assert_eq!(
                set.stems.iter().map(|s| s.info.name.as_str()).collect::<Vec<_>>(),
                ["Piano", "Bass", "Drums"]
            );
            assert!(set.stems.iter().all(|s| s.samples.len() == 2 * set.frames));
            assert_eq!(set.frames, (p.duration() * rate as f64).ceil() as usize);
            lengths.push(set.frames);
        }
        // half the tempo, twice as long (the two seconds of ring after the end aside)
        let ring = 2 * rate as usize;
        assert!((((lengths[1] - ring) as f64) / ((lengths[0] - ring) as f64) - 2.0).abs() < 0.01);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How long the backing takes with the real sound set (task 3.4).
    /// QRS_SF2=/path/GeneralUser-GS.sf2 cargo test --release -p qrs-app backing_time -- --ignored --nocapture
    #[test]
    #[ignore]
    fn backing_time() {
        let sf2 = std::path::PathBuf::from(std::env::var("QRS_SF2").unwrap());
        let _ = crate::sounds::load(&sf2);
        let p = ChordPart::new(&chart(), 140.0, 3).unwrap();
        let t = std::time::Instant::now();
        let set = backing_stems(&p, &sf2, 48000).unwrap();
        println!(
            "32 bars, 3 choruses, {:.0} s of music: {:.2} s",
            set.frames as f64 / 48000.0,
            t.elapsed().as_secs_f64()
        );
    }
}

/// A recording's stems with a chart's backing beside them, as long as the recording: "Piano (synth)", "Bass
/// (synth)", "Drums (synth)", off at first. The recording's own as they were when the backing can't be made.
pub fn with_synth_stems(
    rec: &StemSet,
    part: &qrs_formats::ireal::ChordPart,
    set: &std::path::Path,
    rate: u32,
) -> StemSet {
    let mut out = rec.clone();
    let Ok(sounds) = crate::sounds::load(set) else {
        return out;
    };
    let Some(three) = qrs_audio::backing::stems(
        part,
        &sounds,
        rate,
        Some(rec.frames),
        &std::sync::atomic::AtomicBool::new(false),
    ) else {
        return out;
    };
    for ((id, name), samples) in SYNTH_STEMS.iter().zip(three) {
        out.stems.push(qrs_audio::stems::Stem {
            info: qrs_formats::feedpak::StemInfo {
                id: id.to_string(),
                name: name.to_string(),
                file: String::new(),
                default: false,
            },
            samples: std::sync::Arc::new(samples),
        });
    }
    out
}

/// The backing's stems beside a recording's: (id, name), piano, bass, drums.
pub const SYNTH_STEMS: [(&str, &str); 3] = [
    ("synth_piano", "Piano (synth)"),
    ("synth_bass", "Bass (synth)"),
    ("synth_drums", "Drums (synth)"),
];

/// A chart laid on a real recording, its backing made beside the recording's stems (task 4.1, by hand).
/// QRS_PACK=copy.feedpak QRS_IREAL_PAGE=page.html QRS_PICK="Giant Steps" QRS_SF2=GeneralUser-GS.sf2
///   cargo test --release -p qrs-app chart_on_a_recording -- --ignored --nocapture
#[cfg(test)]
#[test]
#[ignore]
fn chart_on_a_recording() {
    let env = |k: &str| std::env::var(k).unwrap();
    let pack = std::path::PathBuf::from(env("QRS_PACK"));
    let page = std::fs::read_to_string(env("QRS_IREAL_PAGE")).unwrap();
    let chart = qrs_formats::ireal::read_links(&page)
        .into_iter()
        .flat_map(|l| l.songs)
        .find(|c| c.title == env("QRS_PICK"))
        .unwrap();
    let mut pk = qrs_formats::feedpak::FeedpakPackage::open(&pack).unwrap();
    let beats = pk.found_beats();
    let part = qrs_formats::ireal::ChordPart::on_beats(&chart, &beats, Default::default(), 0).unwrap();
    qrs_formats::ireal::attach_feedpak(&part, &pack).unwrap();
    println!(
        "{} found beats, {} bars laid, {} choruses, from {:.1} s to {:.1} s",
        beats.len(),
        part.bars.len(),
        part.choruses,
        part.bars[0].time,
        part.bars.last().unwrap().time
    );
    let mut pkg = Package::open(pack.to_str().unwrap(), &Keys::default(), None).unwrap();
    let back = pkg.chord_part().unwrap();
    assert_eq!(back.on, Some(Default::default()));
    let (stems, full) = qrs_formats::song_audio::song_stems(&mut pkg).unwrap().unwrap();
    let rec = StemSet::decode(48000, stems, full).unwrap();
    let t = std::time::Instant::now();
    let set = with_synth_stems(&rec, &back, std::path::Path::new(&env("QRS_SF2")), 48000);
    println!("backing beside it in {:.2} s", t.elapsed().as_secs_f64());
    for s in &set.stems {
        println!("  {:<14} {:<16} on: {}", s.info.id, s.info.name, s.info.default);
    }
    assert_eq!(set.stems.len(), rec.stems.len() + 3);
    assert!(set.stems.iter().all(|s| s.samples.len() == 2 * set.frames));
}
