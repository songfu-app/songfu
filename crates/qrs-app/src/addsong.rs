//! Add a song from an audio file (new in this fork): the file is decoded (which is the check that it is audio, and
//! gives its length), then written into the songs folder as a feedpak with one play-along part
//! (`qrs_library::audio_pack`). No model and no network. The work is on a thread of its own: an MP3 of a few minutes
//! decodes in about a second, a long FLAC takes longer, and the pages keep drawing meanwhile.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use qrs_formats::song_audio::{Codec, EncodedAudio};
use qrs_library::audio_pack::{self, AddError};

use crate::state::AppState;

/// A song being made from an audio file.
pub struct Adding {
    /// The file's name, for what's said about it.
    pub name: String,
    done: Arc<Mutex<Option<Result<PathBuf, String>>>>,
}

impl Adding {
    /// What came of it, once: the new pack's folder, or why not.
    pub fn poll(&self) -> Option<Result<PathBuf, String>> {
        self.done.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// The folder new songs go to: the first songs folder you added (else the first one searched); with none yet, a
/// `songs` folder in quickRS's data folder, added to the library.
pub fn songs_dir(st: &mut AppState) -> Result<PathBuf, String> {
    if let Some(d) = st
        .config
        .added_dirs()
        .into_iter()
        .chain(st.dirs.iter().cloned())
        .find(|d| d.is_dir())
    {
        return Ok(d);
    }
    let songs = st.data.root.join("songs");
    std::fs::create_dir_all(&songs).map_err(|e| format!("couldn't make {}: {e}", songs.display()))?;
    st.add_folder(&songs)?;
    Ok(songs)
}

/// Decode the file and write its song into `songs_dir`. Returns the pack's folder.
pub fn add(file: &Path, songs_dir: &Path) -> Result<PathBuf, String> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if audio_pack::audio_ext(file).is_none() {
        return Err(AddError::NotAudio(name).to_string());
    }
    // (said before the decode: a song that's there already needn't be read again)
    let dest = audio_pack::pack_path(file, songs_dir);
    if dest.exists() {
        return Err(AddError::AlreadyThere(dest).to_string());
    }
    let data = std::fs::read(file).map_err(|e| format!("couldn't read {name}: {e}"))?;
    let codec = match Codec::sniff(&data) {
        Codec::Unknown => Codec::from_name(&name),
        c => c,
    };
    let audio = EncodedAudio {
        data,
        codec,
        origin: name.clone(),
    };
    let pcm = qrs_audio::decode::decode(&audio)
        .map_err(|e| format!("{name} couldn't be read as audio, so no song was made ({e})"))?;
    let duration = pcm.duration();
    if duration < 0.5 {
        return Err(format!("{name} has no audio to play, so no song was made"));
    }
    audio_pack::write_audio_pack(file, songs_dir, duration).map_err(|e| e.to_string())
}

/// Start making a song from `file`, on its own thread.
pub fn start(file: PathBuf, songs_dir: PathBuf, ctx: eframe::egui::Context) -> Adding {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let done = Arc::new(Mutex::new(None));
    let out = done.clone();
    std::thread::spawn(move || {
        let r = add(&file, &songs_dir);
        *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        ctx.request_repaint();
    });
    Adding { name, done }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A 440 Hz tone as a 16-bit mono WAV.
    pub(crate) fn wav(seconds: f64) -> Vec<u8> {
        let rate = 22_050u32;
        let n = (seconds * rate as f64) as u32;
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + n * 2).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes()); // PCM
        out.extend(1u16.to_le_bytes()); // mono
        out.extend(rate.to_le_bytes());
        out.extend((rate * 2).to_le_bytes());
        out.extend(2u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend((n * 2).to_le_bytes());
        for i in 0..n {
            let v = (f64::sin(i as f64 * 440.0 * std::f64::consts::TAU / rate as f64) * 8000.0) as i16;
            out.extend(v.to_le_bytes());
        }
        out
    }

    #[test]
    fn an_audio_file_becomes_a_song_and_a_file_that_is_not_audio_does_not() {
        let dir = std::env::temp_dir().join(format!("qrs-addsong-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (inbox, songs) = (dir.join("inbox"), dir.join("songs"));
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::create_dir_all(&songs).unwrap();

        let file = inbox.join("Example Artist - Test Tone.wav");
        std::fs::write(&file, wav(2.0)).unwrap();
        let pack = add(&file, &songs).unwrap();
        assert_eq!(
            pack.file_name().unwrap().to_string_lossy(),
            "Example Artist - Test Tone.feedpak"
        );
        let manifest = std::fs::read_to_string(pack.join("manifest.yaml")).unwrap();
        assert!(manifest.contains("duration: 2.000"), "{manifest}");
        assert!(pack.join("stems/full.wav").is_file());
        // quickRS opens it and its audio is the stem
        let entries = qrs_library::scan::read_entries(&pack, &qrs_formats::Keys::default());
        assert!(entries.len() == 1 && entries[0].playable() && entries[0].playalong());

        // again: it's there already, and nothing changed
        let again = add(&file, &songs).unwrap_err();
        assert!(again.contains("already"), "{again}");

        // a text file with an audio ending: said so, nothing written
        let fake = inbox.join("Not Music.mp3");
        std::fs::write(&fake, b"this is a text file with the wrong ending").unwrap();
        let e = add(&fake, &songs).unwrap_err();
        assert!(e.contains("couldn't be read as audio"), "{e}");
        // another kind of file altogether
        let doc = inbox.join("notes.pdf");
        std::fs::write(&doc, b"%PDF").unwrap();
        assert!(add(&doc, &songs).unwrap_err().contains("isn't an audio file"));
        let left: Vec<String> = std::fs::read_dir(&songs)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["Example Artist - Test Tone.feedpak"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A check by hand on real files: `QRS_ADD_FILES="a.mp3:b.flac" cargo test -p qrs-app add_real -- --ignored
    /// --nocapture`. Each is added to a scratch songs folder, read back by the library, and the folder removed.
    #[test]
    #[ignore]
    fn add_real_files_named_in_the_environment() {
        let files = std::env::var("QRS_ADD_FILES").expect("set QRS_ADD_FILES");
        let songs = std::env::temp_dir().join(format!("qrs-addsong-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&songs);
        std::fs::create_dir_all(&songs).unwrap();
        for f in files.split(':').filter(|f| !f.is_empty()) {
            let t = std::time::Instant::now();
            let pack = add(Path::new(f), &songs).unwrap_or_else(|e| panic!("{f}: {e}"));
            let e = &qrs_library::scan::read_entries(&pack, &qrs_formats::Keys::default())[0];
            println!(
                "{}: {:.1} s of audio, added in {:.1} s, playable {}",
                pack.file_name().unwrap().to_string_lossy(),
                e.length,
                t.elapsed().as_secs_f64(),
                e.playable() && e.playalong()
            );
            assert!(e.playable() && e.playalong() && e.length > 1.0);
        }
        let _ = std::fs::remove_dir_all(&songs);
    }
}
