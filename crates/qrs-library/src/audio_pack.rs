//! A song from an audio file (new in this fork; no Python source): the file becomes a folder feedpak with the audio
//! as its `full` stem and one part with nothing charted, a play-along (`PartEntry::playalong`). No model and no
//! network: the song plays with its loops and speed, and a tab can come later.
//!
//! The audio is copied in as it is, not re-encoded. The feedpak spec lets a stem be MP3, FLAC, Ogg or WAV (§5.3.2);
//! only Ogg and WAV are formats every reader must decode, so a pack made from an MP3 plays here and in readers
//! that decode MP3, and says so in its manifest's own terms (the file's extension).
//!
//! The title and artist come from the file's name ("Artist - Title.mp3"); tags are not read here.

use std::path::{Path, PathBuf};

use crate::feedpak_export::file_name;

/// The audio a song can be made from, by file ending: what quickRS decodes.
pub const AUDIO_EXTS: [&str; 6] = ["mp3", "flac", "wav", "wave", "ogg", "oga"];

/// The id and file of the part with nothing charted.
pub const PLAYALONG_ID: &str = "playalong";

#[derive(Clone, Debug, PartialEq)]
pub enum AddError {
    /// Not a kind of audio file a song can be made from (its ending).
    NotAudio(String),
    /// A song of this name is in the songs folder already.
    AlreadyThere(PathBuf),
    Io(String),
}

impl std::fmt::Display for AddError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AddError::NotAudio(name) => write!(
                f,
                "{name} isn't an audio file quickRS can make a song from (MP3, FLAC, WAV or Ogg)"
            ),
            AddError::AlreadyThere(p) => write!(
                f,
                "{} is in your songs folder already",
                p.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default()
            ),
            AddError::Io(e) => write!(f, "{e}"),
        }
    }
}

/// The file's ending when it's audio a song can be made from ("mp3"), lower case.
pub fn audio_ext(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    AUDIO_EXTS.contains(&ext.as_str()).then_some(ext)
}

/// (title, artist) from a file's name without its ending: "Artist - Title", a leading track number dropped
/// ("03 - Title", "03. Title"), underscores as spaces, and a video site's id in square brackets at the end left
/// out. No " - ": the whole name is the title and the artist is empty.
pub fn names_from_file(stem: &str) -> (String, String) {
    let mut s = stem.to_string();
    // "... [dQw4w9WgXcQ]": an 11-character id a downloader appended (taken off before underscores become
    // spaces: an id may hold one of its own)
    if let Some(i) = s.rfind('[')
        && s.trim_end().ends_with(']')
        && s.trim_end().len() - i == 13
        && s[i + 1..s.trim_end().len() - 1]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        s.truncate(i);
    }
    let s = s.replace('_', " ");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    // a leading track number: "03 - Title", "03. Title" (a band's own number, "3 Doors Down", has neither)
    let digits = s.chars().take_while(char::is_ascii_digit).count();
    let rest = s[digits..].trim_start();
    let s = if (1..=3).contains(&digits) && (rest.starts_with("- ") || rest.starts_with(". ")) {
        rest[2..].trim_start().to_string()
    } else {
        s
    };
    match s.split_once(" - ") {
        Some((artist, title)) if !artist.trim().is_empty() && !title.trim().is_empty() => {
            (title.trim().to_string(), artist.trim().to_string())
        }
        _ => (s.trim().to_string(), String::new()),
    }
}

/// A YAML double-quoted string.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The manifest of a song made from one audio file.
pub fn manifest(title: &str, artist: &str, duration: f64, stem_file: &str) -> String {
    format!(
        "feedpak_version: \"1.0.0\"\n\
         title: {}\n\
         artist: {}\n\
         duration: {:.3}\n\
         arrangements:\n\
         \x20 - id: {PLAYALONG_ID}\n\
         \x20   name: Play along\n\
         \x20   file: arrangements/{PLAYALONG_ID}.json\n\
         \x20   tuning: [0, 0, 0, 0, 0, 0]\n\
         \x20   capo: 0\n\
         stems:\n\
         \x20 - id: full\n\
         \x20   file: {stem_file}\n\
         \x20   default: true\n",
        quoted(title),
        quoted(artist),
        duration.max(0.0),
    )
}

/// The part with nothing charted.
pub const PLAYALONG_CHART: &str = "{\"name\": \"Play along\", \"tuning\": [0, 0, 0, 0, 0, 0], \"capo\": 0, \
                                   \"notes\": [], \"chords\": [], \"anchors\": [], \"handshapes\": [], \
                                   \"templates\": []}\n";

/// Where a song made from `file` goes in `songs_dir`: "Artist - Title.feedpak".
pub fn pack_path(file: &Path, songs_dir: &Path) -> PathBuf {
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (title, artist) = names_from_file(&stem);
    songs_dir.join(format!("{}.feedpak", file_name(&artist, &title)))
}

/// Make a song from an audio file: a folder feedpak in `songs_dir` with the audio copied in as its `full` stem and
/// one play-along part. `duration` is the audio's length in seconds, from decoding it (which is also the check that
/// it is audio). Nothing is overwritten: a song of that name already there is an error. Returns the pack's folder.
pub fn write_audio_pack(file: &Path, songs_dir: &Path, duration: f64) -> Result<PathBuf, AddError> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = audio_ext(file).ok_or_else(|| AddError::NotAudio(name.clone()))?;
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (title, artist) = names_from_file(&stem);
    let title = if title.is_empty() {
        "Untitled".to_string()
    } else {
        title
    };
    let shown_artist = if artist.is_empty() {
        "Unknown Artist".to_string()
    } else {
        artist.clone()
    };
    let dest = pack_path(file, songs_dir);
    if dest.exists() {
        return Err(AddError::AlreadyThere(dest));
    }
    let io = |e: std::io::Error| AddError::Io(e.to_string());
    // built beside its place under a hidden name, then renamed: the library never reads half a song
    let part = songs_dir.join(format!(
        ".{}.part",
        dest.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
    ));
    let _ = std::fs::remove_dir_all(&part);
    let build = || -> Result<(), std::io::Error> {
        std::fs::create_dir_all(part.join("arrangements"))?;
        std::fs::create_dir_all(part.join("stems"))?;
        // (.wave and .oga under the endings every reader knows)
        let stem_ext = match ext.as_str() {
            "wave" => "wav",
            "oga" => "ogg",
            e => e,
        };
        let stem_file = format!("stems/full.{stem_ext}");
        std::fs::copy(file, part.join(&stem_file))?;
        std::fs::write(
            part.join(format!("arrangements/{PLAYALONG_ID}.json")),
            PLAYALONG_CHART,
        )?;
        std::fs::write(
            part.join("manifest.yaml"),
            manifest(&title, &shown_artist, duration, &stem_file),
        )?;
        std::fs::rename(&part, &dest)
    };
    build().map_err(|e| {
        let _ = std::fs::remove_dir_all(&part);
        io(e)
    })?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_and_artist_come_from_the_files_name() {
        let n = |s: &str| names_from_file(s);
        assert_eq!(
            n("Kevin MacLeod - Funkorama"),
            ("Funkorama".into(), "Kevin MacLeod".into())
        );
        assert_eq!(n("Funkorama"), ("Funkorama".into(), String::new()));
        // a downloader's leftovers: underscores, and the video's id in brackets
        assert_eq!(
            n("Some_Band_-_A_Song_Title [dQw4w9WgXcQ]"),
            ("A Song Title".into(), "Some Band".into())
        );
        // (an id with an underscore of its own is still an id)
        assert_eq!(
            n("Some_Band_-_A_Song_Title [KwIC6B_dvW4]"),
            ("A Song Title".into(), "Some Band".into())
        );
        // a track number in front
        assert_eq!(n("03 - Blue in Green"), ("Blue in Green".into(), String::new()));
        assert_eq!(n("03. Artist - Title"), ("Title".into(), "Artist".into()));
        // a title that has its own " - " keeps what follows the first one
        assert_eq!(
            n("Artist - Part One - Part Two"),
            ("Part One - Part Two".into(), "Artist".into())
        );
        // brackets that aren't an id stay
        assert_eq!(n("Song [live]"), ("Song [live]".into(), String::new()));
        // a band whose name starts with a number keeps it
        assert_eq!(
            n("3 Doors Down - Kryptonite"),
            ("Kryptonite".into(), "3 Doors Down".into())
        );
        // a name that is only a number is a title
        assert_eq!(n("1999"), ("1999".into(), String::new()));
    }

    #[test]
    // the source file's name holds `"` and `:`, which Windows does not allow in a file name, so it cannot exist there
    #[cfg_attr(windows, ignore = "Windows file names cannot hold \" or :")]
    fn a_song_is_made_from_an_audio_file_and_never_written_twice() {
        let dir = std::env::temp_dir().join(format!("qrs-audio-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (inbox, songs) = (dir.join("inbox"), dir.join("songs"));
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::create_dir_all(&songs).unwrap();
        let file = inbox.join("Example Artist - A \"Quoted\": Title.mp3");
        std::fs::write(&file, b"not really audio, the caller checks that").unwrap();

        let pack = write_audio_pack(&file, &songs, 123.4567).unwrap();
        assert_eq!(
            pack.file_name().unwrap().to_string_lossy(),
            "Example Artist - A 'Quoted' - Title.feedpak"
        );
        let manifest = std::fs::read_to_string(pack.join("manifest.yaml")).unwrap();
        assert!(
            manifest.contains("title: \"A \\\"Quoted\\\": Title\""),
            "{manifest}"
        );
        assert!(manifest.contains("artist: \"Example Artist\""));
        assert!(manifest.contains("duration: 123.457"));
        assert!(manifest.contains("file: stems/full.mp3"));
        assert_eq!(
            std::fs::read(pack.join("stems/full.mp3")).unwrap(),
            std::fs::read(&file).unwrap(),
            "the audio is copied as it is"
        );
        assert!(pack.join("arrangements/playalong.json").is_file());
        // nothing half-made is left beside it
        let left: Vec<String> = std::fs::read_dir(&songs)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left.len(), 1, "{left:?}");

        // the library lists it as a playable play-along
        let lib = crate::scan::Library::new();
        lib.scan(
            &qrs_formats::Keys::default(),
            std::slice::from_ref(&songs),
            &dir.join("library.json"),
        );
        let all = lib.snapshot();
        assert_eq!(all.len(), 1);
        assert!(all[0].playable() && all[0].playalong(), "{:?}", all[0].error);
        assert_eq!(
            (all[0].title.as_str(), all[0].artist.as_str()),
            ("A \"Quoted\": Title", "Example Artist")
        );
        assert!((all[0].length - 123.457).abs() < 1e-6);

        // the same file again: kept as it is, and said so
        let again = write_audio_pack(&file, &songs, 1.0);
        assert_eq!(again, Err(AddError::AlreadyThere(pack.clone())));
        assert!(
            std::fs::read_to_string(pack.join("manifest.yaml"))
                .unwrap()
                .contains("123.457")
        );

        // not audio by its ending: nothing written
        let text = inbox.join("notes.txt");
        std::fs::write(&text, b"hello").unwrap();
        assert!(
            matches!(write_audio_pack(&text, &songs, 1.0), Err(AddError::NotAudio(n)) if n == "notes.txt")
        );
        // no artist in the name: the manifest still has one
        let lone = inbox.join("Just A Title.flac");
        std::fs::write(&lone, b"x").unwrap();
        let p = write_audio_pack(&lone, &songs, 2.0).unwrap();
        assert_eq!(
            p.file_name().unwrap().to_string_lossy(),
            "Unknown Artist - Just A Title.feedpak"
        );
        assert!(
            std::fs::read_to_string(p.join("manifest.yaml"))
                .unwrap()
                .contains("artist: \"Unknown Artist\"")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
