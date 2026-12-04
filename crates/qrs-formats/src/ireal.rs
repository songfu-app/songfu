//! iReal Pro chord charts (new in this fork, plan item 16): the `irealbook://` and `irealb://` links iReal Pro shares
//! songs and playlists in, read into charts, and a chart's form spelled out bar by bar.
//!
//! Written from iReal Pro's own description of the format (https://www.irealpro.com/ireal-pro-custom-chord-chart-protocol/).
//! The `irealb://` links its app shares hide the chords: they start with `1r34LbKcu7` and are scrambled in blocks of 50
//! characters. That rule is not on the page; it is the one the MIT readers `ireal-reader` and `pyRealParser` undo,
//! written here again from its description.
//!
//! - `read_links(text)`: every link in some text (a page, a paste), each a playlist of one song or many.
//! - `parse_progression(text)`: a chart's chords as written, into bars with their marks.
//! - `spell(bars)`: the form played through once, repeats, endings, segno, coda and D.C. taken, into bars in order.

/// A chord as written: its root, its quality as iReal spells it ("-7", "^7#11", "7b9"), and a bass note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    /// "C", "F#", "Bb". An empty root is "N.C.".
    pub root: String,
    pub quality: String,
    pub bass: Option<String>,
}

impl Chord {
    pub fn no_chord() -> Chord {
        Chord {
            root: String::new(),
            quality: String::new(),
            bass: None,
        }
    }

    pub fn is_no_chord(&self) -> bool {
        self.root.is_empty()
    }

    /// As iReal writes it: "C-7/Bb", or "n" for no chord.
    pub fn text(&self) -> String {
        if self.is_no_chord() {
            return "n".into();
        }
        match &self.bass {
            Some(b) => format!("{}{}/{}", self.root, self.quality, b),
            None => format!("{}{}", self.root, self.quality),
        }
    }

    /// As a person reads it: "C-7" becomes "Cm7", "^7" "maj7", "h7" "m7b5", "o7" "dim7", "N.C." for no chord.
    pub fn display(&self) -> String {
        if self.is_no_chord() {
            return "N.C.".into();
        }
        let q = self.quality.as_str();
        let q = match q {
            "^" => "maj".to_string(),
            "-" => "m".to_string(),
            "h" => "m7b5".to_string(),
            "o" => "dim".to_string(),
            _ => q
                .replacen("-^", "m(maj)", 1)
                .replacen("min", "m", 1)
                .replacen('^', "maj", 1)
                .replacen('-', "m", 1)
                .replacen("h7", "m7b5", 1)
                .replacen("h9", "m9b5", 1)
                .replacen("o7", "dim7", 1)
                .replacen('o', "dim", 1),
        };
        match &self.bass {
            Some(b) => format!("{}{}/{}", self.root, q, b),
            None => format!("{}{}", self.root, q),
        }
    }

    /// Moved by `semis` half steps, spelled with sharps or flats as `flats` says.
    pub fn transposed(&self, semis: i32, flats: bool) -> Chord {
        if self.is_no_chord() || semis.rem_euclid(12) == 0 {
            return self.clone();
        }
        let mv = |n: &str| note_name(note_number(n).map_or(0, |p| p + semis), flats);
        Chord {
            root: mv(&self.root),
            quality: self.quality.clone(),
            bass: self.bass.as_deref().map(mv),
        }
    }
}

/// A note name's pitch class (C = 0): "C", "C#", "Db" ... "B". None for anything else.
pub fn note_number(name: &str) -> Option<i32> {
    let mut c = name.chars();
    let base = match c.next()? {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let acc: i32 = match c.next() {
        None => 0,
        Some('#') => 1,
        Some('b') => -1,
        Some(_) => return None,
    };
    if c.next().is_some() {
        return None;
    }
    Some((base + acc).rem_euclid(12))
}

/// A pitch class's name, with sharps or flats.
pub fn note_name(pc: i32, flats: bool) -> String {
    const SHARP: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    const FLAT: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
    let i = pc.rem_euclid(12) as usize;
    if flats { FLAT[i] } else { SHARP[i] }.to_string()
}

/// Whether a key is written with flats ("F", "Bb", "D-", "C-") rather than sharps ("G", "E", "A-").
pub fn key_uses_flats(key: &str) -> bool {
    let minor = key.ends_with('-');
    let root = key.trim_end_matches('-');
    let Some(pc) = note_number(root) else { return true };
    // the major key it shares its signature with
    let major = if minor { (pc + 3) % 12 } else { pc };
    root.contains('b') || matches!(major, 5 | 10 | 3 | 8 | 1 | 6) || (major == 0 && !root.contains('#'))
}

/// A key ("F", "D-") moved `semis` half steps, spelled as the key it lands on is usually written.
pub fn transpose_key(key: &str, semis: i32) -> String {
    let minor = key.ends_with('-');
    let root = key.trim_end_matches('-');
    match note_number(root) {
        Some(_) if semis.rem_euclid(12) == 0 => key.to_string(),
        Some(pc) => {
            let moved = pc + semis;
            let m = if minor { "-" } else { "" };
            let flats = key_uses_flats(&format!("{}{m}", note_name(moved, true)));
            format!("{}{m}", note_name(moved, flats))
        }
        None => key.to_string(),
    }
}

/// An iReal quality as a token of the feedpak spec's shared chord-quality vocabulary (section 6.3.1: "maj", "m",
/// "maj7", "m7", "7", "m7b5", "dim", "aug", "sus2", "sus4", "6", "9", ...): "" and "^" "maj", "-7" "m7", "^7"
/// "maj7", "h7" "m7b5", "o7" "dim7", "sus" "sus4", "-^7" "mmaj7". The vocabulary is open: a quality it has no
/// word for keeps its own alterations, its symbols written as words ("^7#11" "maj7#11", "-b6" "mb6").
pub fn harmony_quality(q: &str) -> String {
    match q {
        "" | "^" => return "maj".into(),
        "2" => return "add9".into(), // (iReal's "2": a triad with the 2nd added)
        "maj(add4)" => return "add4".into(),
        "min(add4)" => return "madd4".into(),
        "7susadd3" => return "7sus4add3".into(),
        _ => {}
    }
    let mut out = q.replace(['(', ')'], "");
    for (from, to) in [
        ("-^", "mmaj"),
        ("min^", "mmaj"),
        ("min", "m"),
        ("-", "m"),
        ("^", "maj"),
        ("h7", "m7b5"),
        ("h9", "m9b5"),
        ("h", "m7b5"),
        ("o7", "dim7"),
        ("o", "dim"),
        ("+", "aug"),
    ] {
        if let Some(rest) = out.strip_prefix(from) {
            out = format!("{to}{rest}");
            break;
        }
    }
    // "sus" alone is a suspended 4th
    let mut s = String::new();
    let mut rest = out.as_str();
    while let Some(i) = rest.find("sus") {
        s.push_str(&rest[..i + 3]);
        rest = &rest[i + 3..];
        if !rest.starts_with(|c: char| c.is_ascii_digit()) {
            s.push('4');
        }
    }
    s.push_str(rest);
    if s.is_empty() { "maj".into() } else { s }
}

/// A bar as written, with its marks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bar {
    /// Its chords and the beat each starts on (0 = the bar's first).
    pub chords: Vec<(f32, Chord)>,
    /// Beats in it, and the note a beat is (4/4: (4, 4); 6/8: (6, 8)).
    pub time: (u8, u8),
    /// A rehearsal mark: "A", "B", "Verse", "Intro".
    pub section: Option<String>,
    /// It opens a repeat ({) / closes one (}); it starts a numbered ending (N1: 1; N0, an ending with no number: 0).
    pub open_repeat: bool,
    pub close_repeat: bool,
    pub ending: Option<u8>,
    pub segno: bool,
    pub coda: bool,
    pub fermata: bool,
    /// It ends the chart (Z).
    pub last: bool,
    /// Staff text under it ("D.C. al Fine", "Solo Section:", "8x").
    pub text: Vec<String>,
    /// It said "repeat the bar before" (x) or "the two bars before" (r): its chords were taken from them.
    pub repeat: u8,
}

impl Bar {
    fn has_text(&self, t: &str) -> bool {
        self.text.iter().any(|x| x.trim().eq_ignore_ascii_case(t))
    }
    /// How many times its repeat is played when it closes one: "<3x>" in the repeat says, else twice.
    fn times_text(&self) -> Option<u32> {
        self.text.iter().find_map(|t| {
            let t = t.trim();
            t.strip_suffix('x')
                .or_else(|| t.strip_suffix('X'))
                .and_then(|n| n.trim().parse::<u32>().ok())
                .filter(|n| (1..=99).contains(n))
        })
    }
}

/// A chart read from a link.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub title: String,
    /// As iReal keeps it, last name first ("Coltrane John").
    pub composer: String,
    /// "Medium Swing", "Bossa Nova", "Ballad".
    pub style: String,
    /// "Eb", "C-" (a minor key ends in "-").
    pub key: String,
    /// The accompaniment style iReal Pro's player uses (often empty: the style's own).
    pub comp_style: String,
    /// Beats a minute (0: the style's own).
    pub bpm: u32,
    /// How many times the form is played (0: iReal's default).
    pub repeats: u32,
    /// The chords as iReal wrote them, unscrambled.
    pub progression: String,
}

impl Chart {
    /// The composer as a person writes it: "Coltrane John" becomes "John Coltrane".
    pub fn composer_display(&self) -> String {
        let c = self.composer.trim();
        match c.split_once(' ') {
            Some((last, first)) if !first.contains(' ') && !c.contains(',') => format!("{first} {last}"),
            _ => c.to_string(),
        }
    }

    /// The title as a person writes it: "Girl From Ipanema, The" becomes "The Girl From Ipanema".
    pub fn title_display(&self) -> String {
        let t = self.title.trim();
        for art in [", The", ", A", ", An"] {
            if let Some(rest) = t.strip_suffix(art) {
                return format!("{} {rest}", &art[2..]);
            }
        }
        t.to_string()
    }

    /// Its bars as written.
    pub fn bars(&self) -> Result<Vec<Bar>, String> {
        parse_progression(&self.progression)
    }
}

/// A song a link held that couldn't be read, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub title: String,
    pub why: String,
}

/// What one link held: a playlist's name (a link of one song has none) and its songs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    pub name: Option<String>,
    pub songs: Vec<Chart>,
    pub refused: Vec<Refused>,
}

/// The start of a scrambled chord progression.
const MAGIC: &str = "1r34LbKcu7";

/// Every iReal Pro link in `text` (a web page, a paste, a saved file), each read into a playlist. A link that holds
/// nothing readable is left out; songs that can't be read are listed in their playlist's `refused`.
pub fn read_links(text: &str) -> Vec<Playlist> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("irealb") {
        let tail = &rest[i..];
        // irealb:// or irealbook://
        let after = if let Some(t) = tail.strip_prefix("irealbook://") {
            Some((t, false))
        } else {
            tail.strip_prefix("irealb://").map(|t| (t, true))
        };
        let Some((body, scrambled)) = after else {
            rest = &tail[6..];
            continue;
        };
        // a link in quotes (a page's href) ends at its quote; one pasted bare ends at the line's end or a bracket
        // (a bare plain link can have spaces in it: iReal Pro's own example has)
        let quote = rest[..i].chars().last().filter(|c| *c == '"' || *c == '\'');
        let end = match quote {
            Some(q) => body.find(q),
            None => {
                body.find(|c: char| c == '"' || c == '\'' || c == '<' || c == '>' || c == '\n' || c == '\r')
            }
        }
        .unwrap_or(body.len());
        let raw = &body[..end];
        let decoded = percent_decode(&html_unescape(raw));
        let list = if scrambled {
            read_scrambled(&decoded)
        } else {
            read_plain(&decoded)
        };
        if !list.songs.is_empty() || !list.refused.is_empty() {
            out.push(list);
        }
        rest = &body[end..];
    }
    out
}

/// `irealbook://Title=Composer=Style=Key=n=Chords`, songs one after the other, the playlist's name last.
fn read_plain(s: &str) -> Playlist {
    let fields: Vec<&str> = s.split('=').collect();
    let mut list = Playlist::default();
    let mut chunks = fields.chunks(6);
    for c in chunks.by_ref() {
        if c.len() < 6 {
            let name = c.join("=");
            if !name.trim().is_empty() {
                list.name = Some(name.trim().to_string());
            }
            break;
        }
        let chart = Chart {
            title: c[0].trim().to_string(),
            composer: c[1].trim().to_string(),
            style: c[2].trim().to_string(),
            key: c[3].trim().to_string(),
            comp_style: String::new(),
            bpm: 0,
            repeats: 0,
            progression: c[5].to_string(),
        };
        take(&mut list, chart);
    }
    list
}

/// `irealb://`: songs separated by "===", each "Title=Composer=?=Style=Key=?=1r34LbKcu7...=Comp=Bpm=Repeats", the
/// playlist's name last.
fn read_scrambled(s: &str) -> Playlist {
    let mut list = Playlist::default();
    let parts: Vec<&str> = s.split("===").collect();
    for (i, part) in parts.iter().enumerate() {
        let fields: Vec<&str> = part.split('=').collect();
        let Some(m) = fields.iter().position(|f| f.starts_with(MAGIC)) else {
            // the last part, with no chords, is the playlist's name
            if i == parts.len() - 1 && !part.trim().is_empty() && !part.contains('=') {
                list.name = Some(part.trim().to_string());
            } else if !part.trim().is_empty() {
                list.refused.push(Refused {
                    title: fields.first().map(|t| t.trim().to_string()).unwrap_or_default(),
                    why: "no chords in it".into(),
                });
            }
            continue;
        };
        let f = |k: usize| fields.get(k).map(|x| x.trim().to_string()).unwrap_or_default();
        // before the chords: title, composer, (unused), style, key, (unused); some links leave the unused ones out
        let (style, key) = if m >= 5 { (f(3), f(4)) } else { (f(2), f(3)) };
        let chart = Chart {
            title: f(0),
            composer: f(1),
            style,
            key,
            comp_style: f(m + 1),
            bpm: f(m + 2).parse().unwrap_or(0),
            repeats: f(m + 3).parse().unwrap_or(0),
            progression: unscramble(&fields[m][MAGIC.len()..]),
        };
        take(&mut list, chart);
    }
    list
}

/// A song is kept when its chords read into bars; else it's refused, with why.
fn take(list: &mut Playlist, chart: Chart) {
    let title = if chart.title.is_empty() {
        "(no title)".to_string()
    } else {
        chart.title.clone()
    };
    match chart.bars() {
        Ok(_) if chart.title.trim().is_empty() => list.refused.push(Refused {
            title,
            why: "it has no title".into(),
        }),
        Ok(_) => list.songs.push(chart),
        Err(why) => list.refused.push(Refused { title, why }),
    }
}

/// Undo the scrambling of an `irealb://` progression (after its `1r34LbKcu7`): each whole block of 50 characters
/// with 2 or more characters after it has its characters 0-4 swapped with 49-45 and 10-23 with 39-26; the rest is
/// as it is. Then the short forms are written out: "XyQ" is three empty cells, "LZ" a bar line, "Kcl" a repeated bar.
pub fn unscramble(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut i = 0;
    while chars.len() - i > 50 {
        let block = &chars[i..i + 50];
        i += 50;
        if chars.len() - i < 2 {
            out.extend_from_slice(block);
        } else {
            let mut b = block.to_vec();
            for k in (0..5).chain(10..24) {
                b[k] = block[49 - k];
                b[49 - k] = block[k];
            }
            out.extend(b);
        }
    }
    out.extend_from_slice(&chars[i..]);
    let s: String = out.into_iter().collect();
    s.replace("XyQ", "   ").replace("LZ", " |").replace("Kcl", "| x")
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = ((b[i + 1] as char).to_digit(16), (b[i + 2] as char).to_digit(16))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

// -- the chords, as written ------------------------------------------------------------------------------------------

/// One thing in a bar, as written: a chord, an empty cell (a space), no chord (n), or the chord before again (p).
#[derive(Clone, Debug, PartialEq)]
enum Cell {
    Chord(Chord),
    Empty,
    Same,
}

/// Read a chart's chords into its bars as written. `Err` says what couldn't be read.
pub fn parse_progression(text: &str) -> Result<Vec<Bar>, String> {
    let s: Vec<char> = text.chars().collect();
    let mut bars: Vec<Bar> = Vec::new();
    let mut cur = Bar {
        time: (4, 4),
        ..Default::default()
    };
    let mut cells: Vec<Cell> = Vec::new();
    let mut time = (4u8, 4u8);
    let mut unknown: Vec<char> = Vec::new();
    let mut i = 0;
    // close the bar being written, if it has anything in it
    fn finish(bars: &mut Vec<Bar>, cur: &mut Bar, cells: &mut Vec<Cell>, time: (u8, u8)) {
        // nothing but empty cells between two bar lines is the chart's layout, not a bar (except the bar after an
        // "r", which the r fills): its closing marks go on the bar before, the rest on the bar after
        let nothing = cells.iter().all(|c| *c == Cell::Empty) && cur.repeat == 0;
        let after_r = bars.last().is_some_and(|b| b.repeat == 2) && !cells.is_empty();
        if nothing && !after_r {
            if let Some(prev) = bars.last_mut() {
                prev.close_repeat |= cur.close_repeat;
                prev.last |= cur.last;
                if cur.fermata && cur.section.is_none() {
                    prev.fermata = true;
                }
            }
            let keep = Bar {
                time,
                section: cur.section.take(),
                ending: cur.ending.take(),
                segno: cur.segno,
                coda: cur.coda,
                text: std::mem::take(&mut cur.text),
                open_repeat: cur.open_repeat,
                ..Default::default()
            };
            *cur = keep;
            cells.clear();
            return;
        }
        // the cells into chords on beats: each cell an equal share of the bar
        let n = cells.len().max(1) as f32;
        let beats = cur.time.0 as f32;
        let mut last: Option<Chord> = bars
            .iter()
            .rev()
            .flat_map(|b| b.chords.last())
            .map(|(_, c)| c.clone())
            .next();
        for (k, c) in cells.iter().enumerate() {
            let at = k as f32 * beats / n;
            match c {
                Cell::Chord(ch) => {
                    cur.chords.push((at, ch.clone()));
                    last = Some(ch.clone());
                }
                Cell::Same => {
                    if let Some(l) = &last {
                        cur.chords.push((at, l.clone()));
                    }
                }
                Cell::Empty => {}
            }
        }
        bars.push(std::mem::replace(
            cur,
            Bar {
                time,
                ..Default::default()
            },
        ));
        cells.clear();
    }
    while i < s.len() {
        let c = s[i];
        match c {
            '|' | '[' | ']' | '{' | '}' | 'Z' => {
                match c {
                    '}' => cur.close_repeat = true,
                    'Z' => cur.last = true,
                    _ => {}
                }
                finish(&mut bars, &mut cur, &mut cells, time);
                if c == '{' {
                    cur.open_repeat = true;
                }
                // (a closing mark carried onto a bar that hasn't started is the bar before's: done in finish)
                cur.close_repeat = false;
                cur.last = false;
                i += 1;
            }
            'T' if i + 2 < s.len() && s[i + 1].is_ascii_digit() && s[i + 2].is_ascii_digit() => {
                let (a, b) = (
                    s[i + 1].to_digit(10).unwrap_or(4) as u8,
                    s[i + 2].to_digit(10).unwrap_or(4) as u8,
                );
                // T12 is 12/8
                time = if (a, b) == (1, 2) { (12, 8) } else { (a, b) };
                cur.time = time;
                i += 3;
            }
            '*' if i + 1 < s.len() => {
                cur.section = Some(match s[i + 1] {
                    'V' => "Verse".to_string(),
                    'i' => "Intro".to_string(),
                    x => x.to_string(),
                });
                i += 2;
            }
            'S' => {
                cur.segno = true;
                i += 1;
            }
            'Q' => {
                cur.coda = true;
                i += 1;
            }
            'f' => {
                cur.fermata = true;
                i += 1;
            }
            'N' if i + 1 < s.len() && s[i + 1].is_ascii_digit() => {
                cur.ending = s[i + 1].to_digit(10).map(|d| d as u8);
                i += 2;
            }
            '<' => {
                let end = s[i..]
                    .iter()
                    .position(|&x| x == '>')
                    .map(|p| i + p)
                    .unwrap_or(s.len());
                let mut t: String = s[i + 1..end.min(s.len())].iter().collect();
                // "<*36text>": raised text; the height is left out
                if t.starts_with('*') && t.len() >= 3 && t[1..3].chars().all(|d| d.is_ascii_digit()) {
                    t = t[3..].to_string();
                }
                if !t.trim().is_empty() {
                    cur.text.push(t.trim().to_string());
                }
                i = end + 1;
            }
            'Y' | 's' | 'l' | ',' | 'U' => i += 1,
            ' ' => {
                cells.push(Cell::Empty);
                i += 1;
            }
            'x' => {
                cur.repeat = 1;
                i += 1;
            }
            'r' => {
                cur.repeat = 2;
                i += 1;
            }
            'n' => {
                cells.push(Cell::Chord(Chord::no_chord()));
                i += 1;
            }
            'p' => {
                cells.push(Cell::Same);
                i += 1;
            }
            '(' => {
                // an alternate chord, shown small above: left out
                let end = s[i..]
                    .iter()
                    .position(|&x| x == ')')
                    .map(|p| i + p)
                    .unwrap_or(s.len());
                i = end + 1;
            }
            'A'..='G' | 'W' => {
                let (chord, used) = read_chord(&s[i..]);
                match chord {
                    Some(ch) => cells.push(Cell::Chord(ch)),
                    // "W": a chord with its root not shown (an inversion over the chord before): the chord before
                    None => cells.push(Cell::Same),
                }
                i += used.max(1);
            }
            _ => {
                unknown.push(c);
                i += 1;
            }
        }
    }
    finish(&mut bars, &mut cur, &mut cells, time);
    if bars.is_empty() {
        return Err("it has no bars".into());
    }
    if unknown.len() > 3 {
        let mut u = unknown.clone();
        u.sort_unstable();
        u.dedup();
        let shown: String = u.iter().take(6).collect();
        return Err(format!(
            "{} symbols this app doesn't know ({shown})",
            unknown.len()
        ));
    }
    // x: the bar before again; r: the two bars before again (written across two bars, the second left empty)
    let mut k = 0;
    while k < bars.len() {
        match bars[k].repeat {
            1 if k >= 1 && bars[k].chords.is_empty() => bars[k].chords = bars[k - 1].chords.clone(),
            2 if k >= 2 && bars[k].chords.is_empty() => {
                let (a, b) = (bars[k - 2].chords.clone(), bars[k - 1].chords.clone());
                bars[k].chords = a;
                if let Some(next) = bars.get_mut(k + 1)
                    && next.chords.is_empty()
                    && next.repeat == 0
                {
                    next.chords = b;
                }
            }
            _ => {}
        }
        k += 1;
    }
    Ok(bars)
}

/// A chord at the start of `s`: (the chord, characters used). "W/C" (no root shown) gives None.
fn read_chord(s: &[char]) -> (Option<Chord>, usize) {
    let mut i = 0;
    let mut root = String::new();
    let hidden = s[0] == 'W';
    root.push(s[0]);
    i += 1;
    if i < s.len() && (s[i] == '#' || s[i] == 'b') {
        root.push(s[i]);
        i += 1;
    }
    let stop = |c: char| {
        matches!(
            c,
            ' ' | ','
                | '|'
                | '['
                | ']'
                | '{'
                | '}'
                | 'Z'
                | '/'
                | '('
                | '<'
                | 'T'
                | 'N'
                | 'Q'
                | 'S'
                | 'Y'
                | 'n'
                | 'p'
                | 'x'
                | 'r'
                | 'f'
                | 'l'
                | 's'
                | 'U'
                | '*'
        )
    };
    let mut quality = String::new();
    // a quality written out by the chart's author between asterisks ("C*-^*"): kept as it is
    if i < s.len() && s[i] == '*' {
        if let Some(end) = s[i + 1..].iter().position(|&c| c == '*') {
            quality.extend(&s[i + 1..i + 1 + end]);
            i += end + 2;
        }
    }
    // the quality: anything up to a divider. A few qualities hold letters that are symbols elsewhere ("sus", "alt",
    // "add", "maj", "min"): read whole.
    while i < s.len() {
        let c = s[i];
        let rest: String = s[i..s.len().min(i + 3)].iter().collect();
        if ["sus", "alt", "add", "maj", "min"].contains(&rest.as_str()) {
            quality.push_str(&rest);
            i += 3;
            continue;
        }
        if stop(c) {
            break;
        }
        quality.push(c);
        i += 1;
    }
    let mut bass = None;
    if i < s.len() && s[i] == '/' {
        let mut b = String::new();
        let mut j = i + 1;
        if j < s.len() && ('A'..='G').contains(&s[j]) {
            b.push(s[j]);
            j += 1;
            if j < s.len() && (s[j] == '#' || s[j] == 'b') {
                b.push(s[j]);
                j += 1;
            }
            bass = Some(b);
            i = j;
        }
    }
    if hidden {
        return (None, i);
    }
    (Some(Chord { root, quality, bass }), i)
}

// -- the form, spelled out -------------------------------------------------------------------------------------------

/// A bar as it is played: which written bar it is, and its chords (an empty list holds the chord before).
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    /// The bar as written (an index into the chart's bars).
    pub written: usize,
    pub chords: Vec<(f32, Chord)>,
    pub time: (u8, u8),
    pub section: Option<String>,
}

/// The form played through once: repeats played their number of times with their endings in turn, then D.C. or
/// D.S. taken once (al Coda: on to the coda at the "to coda" sign; al Fine: ending at Fine), with no repeats
/// played again after it and the last ending taken.
pub fn spell(bars: &[Bar]) -> Vec<Played> {
    let mut out = Vec::new();
    let n = bars.len();
    if n == 0 {
        return out;
    }
    let segno = bars.iter().position(|b| b.segno);
    // the bars of an ending group that starts after bar i: up to (not into) a new repeat with no ending of its own
    let group_end = |i: usize| -> usize {
        (i + 1..n)
            .find(|&k| bars[k].open_repeat && bars[k].ending.is_none())
            .unwrap_or(n)
    };
    // the passes a repeat is played: what its text says, else as many as its endings (twice at least)
    let times_of = |start: usize, close: usize| -> u32 {
        let said = bars[start..=close].iter().find_map(|b| b.times_text());
        let endings = bars[start..group_end(close)]
            .iter()
            .filter_map(|b| b.ending)
            .max()
            .unwrap_or(0) as u32;
        said.unwrap_or_else(|| endings.max(2))
    };
    // how many times each repeat has sent the walk back (each only its number of times: no endless loop)
    let mut taken: std::collections::HashMap<usize, u32> = Default::default();
    let mut i = 0usize;
    let mut repeat_start = 0usize;
    let mut pass = 1u32;
    let mut jumped = false;
    let mut to_coda = false;
    let mut fine = false;
    let mut coda_done = false;
    while i < n && out.len() < 4000 {
        let b = &bars[i];
        // an ending that isn't this pass's: on to the one that is, in the same group (after D.C./D.S., the last)
        if let Some(e) = b.ending.filter(|e| *e > 0) {
            let end = group_end(i);
            let next = if jumped {
                (i + 1..end)
                    .filter(|&k| bars[k].ending.is_some_and(|y| y > e))
                    .max_by_key(|&k| (bars[k].ending, std::cmp::Reverse(k)))
            } else if e as u32 != pass {
                (i + 1..end).find(|&k| bars[k].ending == Some(pass as u8))
            } else {
                None
            };
            if let Some(k) = next {
                i = k;
                continue;
            }
        }
        // a repeat starts here (a new one, not the one being played again)
        if b.open_repeat && !jumped && i != repeat_start {
            repeat_start = i;
            pass = 1;
        }
        out.push(Played {
            written: i,
            chords: b.chords.clone(),
            time: b.time,
            section: b.section.clone(),
        });
        // after D.C./D.S. al Fine: the end at Fine
        if jumped && fine && b.has_text("Fine") {
            break;
        }
        // after D.C./D.S. al Coda: at the "to coda" sign, on to the coda (the next coda sign after it)
        if jumped && to_coda && b.coda && !coda_done {
            if let Some(k) = (i + 1..n).find(|&k| bars[k].coda) {
                coda_done = true;
                i = k;
                continue;
            }
        }
        // the end of a repeat, while it has passes to go
        if b.close_repeat && !jumped {
            // (counted per repeat, so a later ending's own repeat sign carries on from the pass it is)
            let times = times_of(repeat_start, i);
            let t = taken.entry(repeat_start).or_insert(0);
            if *t + 1 < times {
                *t += 1;
                pass = *t + 1;
                i = repeat_start;
                continue;
            }
        }
        // D.C. / D.S., once
        if !jumped
            && let Some(t) = b
                .text
                .iter()
                .find(|t| t.starts_with("D.C.") || t.starts_with("D.S."))
        {
            jumped = true;
            to_coda = t.contains("Coda");
            fine = t.contains("Fine");
            i = if t.starts_with("D.S.") {
                segno.unwrap_or(0)
            } else {
                0
            };
            pass = 1;
            continue;
        }
        // the final bar line ends it, unless a coda is still to come after it
        if b.last && !(to_coda && !coda_done) {
            break;
        }
        i += 1;
    }
    out
}

/// Starting tempos by style, when a chart has none of its own (its tempo is 0 in all of iReal's own sets).
pub fn style_tempo(style: &str) -> u32 {
    let s = style.to_lowercase();
    let table: [(&str, u32); 18] = [
        ("up tempo swing", 240),
        ("medium up swing", 190),
        ("medium swing", 140),
        ("slow swing", 90),
        ("ballad", 70),
        ("bossa", 130),
        ("samba", 180),
        ("latin", 150),
        ("afro", 160),
        ("waltz", 150),
        ("jazz waltz", 150),
        ("even 8", 120),
        ("rock", 120),
        ("funk", 100),
        ("pop", 110),
        ("shuffle", 120),
        ("bebop", 260),
        ("gypsy", 180),
    ];
    table
        .iter()
        .find(|(k, _)| s.contains(k))
        .map(|(_, t)| *t)
        .unwrap_or(if s.contains("swing") { 140 } else { 120 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chords(b: &Bar) -> Vec<(f32, String)> {
        b.chords.iter().map(|(t, c)| (*t, c.text())).collect()
    }

    /// iReal Pro's own example, from its protocol page.
    const WALKIN: &str = "irealbook://A Walkin Thing=Carter Benny=Medium Swing=D-=n={*AT44D- D-/C |Bh7, Bb7(A7b9) |D-/A G-7 |D-/F sEh,A7,|Y|lD- D-/C |Bh7, Bb7(A7b9) |D-/A G-7 |N1D-/F sEh,A7} Y|N2sD-,G-,lD- ][*BC-7 F7 |Bb^7 |C-7 F7 |Bb^7 n ||C-7 F7 |Bb^7 |B-7 E7 |A7,p,p,p,][*AD- D-/C |Bh7, Bb7(A7b9) |D-/A G-7 |D-/F sEh,A7,||lD- D-/C |Bh7, Bb7(A7b9) |D-/A G-7 |D-/F sEh,A7Z";

    #[test]
    fn the_protocol_pages_example_reads() {
        let lists = read_links(&format!("<a href=\"{WALKIN}\">A Walkin Thing</a>"));
        assert_eq!(lists.len(), 1);
        let c = &lists[0].songs[0];
        assert_eq!(
            (
                c.title.as_str(),
                c.composer_display().as_str(),
                c.style.as_str(),
                c.key.as_str()
            ),
            ("A Walkin Thing", "Benny Carter", "Medium Swing", "D-")
        );
        let bars = c.bars().unwrap();
        // A (8 bars, the 8th two endings), B (8), A (8): 25 bars written
        assert_eq!(bars.len(), 25);
        assert_eq!(bars[0].section.as_deref(), Some("A"));
        assert!(bars[0].open_repeat);
        assert_eq!(chords(&bars[0]), [(0.0, "D-".into()), (2.0, "D-/C".into())]);
        // "Bh7, Bb7(A7b9) ": the alternate chord left out
        assert_eq!(chords(&bars[1]), [(0.0, "Bh7".into()), (2.0, "Bb7".into())]);
        // "D-/F sEh,A7,": three chords' cells and a space: the last two on beats 2 and 3
        assert_eq!(
            chords(&bars[3]),
            [(0.0, "D-/F".into()), (2.0, "Eh".into()), (3.0, "A7".into())]
        );
        assert_eq!((bars[7].ending, bars[7].close_repeat), (Some(1), true));
        assert_eq!(bars[8].ending, Some(2));
        assert_eq!(bars[9].section.as_deref(), Some("B"));
        // "A7,p,p,p,": the chord on each beat
        let a7 = &bars[16];
        assert_eq!(a7.chords.len(), 4);
        assert!(a7.chords.iter().all(|(_, c)| c.text() == "A7"));
        // "Bb^7 n ": no chord on beat 3
        assert_eq!(chords(&bars[12]), [(0.0, "Bb^7".into()), (2.0, "n".into())]);
        assert!(bars[24].last);
        // spelled out: the A twice with its two endings, B, A: 32 bars
        let form = spell(&bars);
        assert_eq!(form.len(), 32);
        let written: Vec<usize> = form.iter().map(|p| p.written).collect();
        assert_eq!(&written[..9], &[0, 1, 2, 3, 4, 5, 6, 7, 0]);
        assert_eq!(&written[8..17], &[0, 1, 2, 3, 4, 5, 6, 8, 9]);
    }

    /// The 26-2 link Nate gave on 2026-12-01, its chords as decoded that day.
    const TWENTY_SIX_TWO: &str = "irealb://26%2D2=Coltrane%20John==Medium%20Up%20Swing=F==1r34LbKcu7ZL7bD4F%5E7%20ZL7F%207%2DCZL7C%207A%5EZL7E%207%5EbDZL7bABb%5E7%204T%5BA%2A%207%5EAZA7LZD%5EbDZL7bA%207%5EF%5BA%5D%2A%207C%207%2DGZL7G%207%2D7%20E7L%207%5EbGC%5BB%2A%5D%2D7%20F7FZL7C%207%5EAZL7E%20%5E7bDZL7bA%207%5EbBZL%5E7XyQCZL7C7%5EbD%7CLZE%2D7A%7CQyX7%2DbE%7CQyX7b%5EBZL7F%207%5EDZL7A%20b7XyQ7F%207%2DBZL7F%2D7%20C7L7C%207%5EAZL7E%207%5EDbZL7bA%207%5EF%5BA%2A%5D%20ZC%2D7%20G%7CQyXb%5E7%20Ab7LZDb%5E7%20E7LZA%5E7%20C7LZF%5E7%20%20%20Z==0=0===";

    #[test]
    fn a_scrambled_link_reads_as_decoded() {
        let lists = read_links(TWENTY_SIX_TWO);
        assert_eq!(lists.len(), 1);
        let l = &lists[0];
        assert_eq!((l.songs.len(), l.refused.len(), l.name.clone()), (1, 0, None));
        let c = &l.songs[0];
        assert_eq!(
            (
                c.title.as_str(),
                c.composer_display().as_str(),
                c.style.as_str(),
                c.key.as_str(),
                c.bpm
            ),
            ("26-2", "John Coltrane", "Medium Up Swing", "F", 0)
        );
        assert!(
            c.progression
                .starts_with("*A[T44F^7 Ab7 |Db^7 E7 |A^7 C7 |C-7 F7 |"),
            "{}",
            c.progression
        );
        let bars = c.bars().unwrap();
        // AABA, eight bars each
        assert_eq!(bars.len(), 32);
        let sections: Vec<Option<&str>> = bars.iter().step_by(8).map(|b| b.section.as_deref()).collect();
        assert_eq!(sections, [Some("A"), Some("A"), Some("B"), Some("A")]);
        assert_eq!(chords(&bars[0]), [(0.0, "F^7".into()), (2.0, "Ab7".into())]);
        assert_eq!(spell(&bars).len(), 32);
    }

    #[test]
    fn a_playlist_keeps_its_name_and_reads_round_a_broken_song() {
        // two made-up songs and one with no bars, in the plain form, the playlist's name last
        let link = "irealbook://Made Up One=Tester Ann=Ballad=C=n=[T44C^7 |A-7 |D-7 |G7 Z=Broken=Tester Bo=Ballad=C=n=   =Made Up Two=Tester Cy=Bossa Nova=F=n=[T44F^7 |G-7 C7 Z=My Set";
        let lists = read_links(link);
        assert_eq!(lists.len(), 1);
        let l = &lists[0];
        assert_eq!(l.name.as_deref(), Some("My Set"));
        let titles: Vec<&str> = l.songs.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["Made Up One", "Made Up Two"]);
        assert_eq!(
            l.refused,
            [Refused {
                title: "Broken".into(),
                why: "it has no bars".into()
            }]
        );
    }

    #[test]
    fn unscrambling_swaps_within_whole_blocks_only() {
        let block: String = (0..50).map(|i| char::from(b'!' + i as u8)).collect();
        // a block with fewer than 2 characters after it is left as it is
        assert_eq!(unscramble(&format!("{block}x")), format!("{block}x"));
        let u = unscramble(&format!("{block}xy"));
        let b: Vec<char> = block.chars().collect();
        let got: Vec<char> = u.chars().collect();
        assert_eq!(got[0], b[49]);
        assert_eq!(got[49], b[0]);
        assert_eq!(got[5], b[5]); // 5-9 and 24-25 stay
        assert_eq!(got[10], b[39]);
        assert_eq!(got[24], b[24]);
        assert_eq!(&u[50..], "xy");
        assert_eq!(unscramble("C^7XyQLZKcl"), "C^7    || x");
    }

    fn bars(p: &str) -> Vec<Bar> {
        parse_progression(p).unwrap()
    }

    #[test]
    fn every_symbol_on_the_protocol_page() {
        // bar lines, the time signatures, a final bar
        let b = bars("T34{C |A- }[T68D- |T12G7 Z");
        assert_eq!(
            b.iter().map(|x| x.time).collect::<Vec<_>>(),
            [(3, 4), (3, 4), (6, 8), (12, 8)]
        );
        assert!(b[0].open_repeat && b[1].close_repeat && b[3].last);
        // rehearsal marks, segno, coda, fermata
        let b = bars("*A[C |*BA- |*CSD- |*DG7 |*VC |*iC Q|fC Z");
        let marks: Vec<Option<&str>> = b.iter().map(|x| x.section.as_deref()).collect();
        assert_eq!(
            marks,
            [
                Some("A"),
                Some("B"),
                Some("C"),
                Some("D"),
                Some("Verse"),
                Some("Intro"),
                None
            ]
        );
        assert!(b[2].segno && b[5].coda && b[6].fermata);
        // endings, N0 too
        let b = bars("{C |N1D- }N2G7 |N0C Z");
        assert_eq!(
            b.iter().map(|x| x.ending).collect::<Vec<_>>(),
            [None, Some(1), Some(2), Some(0)]
        );
        // staff text, raised, and a repeat count
        let b = bars("[T44<*74Solo Section:>C |<D.C. al Fine>A- |<8x>D- Z");
        assert_eq!(b[0].text, ["Solo Section:"]);
        assert_eq!(b[1].text, ["D.C. al Fine"]);
        assert_eq!(b[2].times_text(), Some(8));
        // vertical space and chord size marks are ignored
        assert_eq!(bars("[C |Y|YYsD-,lG7 Z").len(), 2);
        // every root, a root and a quality, inversions
        for root in [
            "C", "C#", "Db", "D", "D#", "Eb", "E", "F", "F#", "Gb", "G", "G#", "Ab", "A", "A#", "Bb", "B",
        ] {
            let b = bars(&format!("[{root}-7/{root} Z"));
            assert_eq!(
                b[0].chords[0].1,
                Chord {
                    root: root.into(),
                    quality: "-7".into(),
                    bass: Some(root.into())
                }
            );
        }
        // every quality on the page
        let qualities = "5, 2, add9, +, o, h, sus, ^, -, ^7, -7, 7, 7sus, h7, o7, ^9, ^13, 6, 69, ^7#11, ^9#11, ^7#5, -6, -69, -^7, -^9, -9, -11, -7b5, h9, -b6, -#5, 9, 7b9, 7#9, 7#11, 7b5, 7#5, 9#11, 9b5, 9#5, 7b13, 7#9#5, 7#9b5, 7#9#11, 7b9#11, 7b9b5, 7b9#5, 7b9#9, 7b9b13, 7alt, 13, 13#11, 13b9, 13#9, 7b9sus, 7susadd3, 9sus, 13sus, 7b13sus, 11, min13, min^11, min^13, maj13#11, maj7b5, maj7#9, min7b6, min9b6, maj(add4), min(add4), 7(add13)";
        for q in qualities.split(", ") {
            // (the three with brackets: the bracket is read as an alternate chord, so only what's before it stays)
            let want = q.split('(').next().unwrap();
            let b = bars(&format!("[C{q} |G7 Z"));
            assert_eq!(b[0].chords[0].1.quality, want, "quality {q}");
            assert_eq!(b[1].chords[0].1.text(), "G7", "after {q}");
        }
        // no chord, the repeat signs, the slash
        let b = bars("[T44C | x | x |D-7 |G7 | r| |C7ppF7|n Z");
        assert_eq!(b.len(), 9);
        assert_eq!(b[1].chords, b[0].chords);
        assert_eq!(b[2].chords, b[0].chords);
        assert_eq!(chords(&b[5]), chords(&b[3]));
        assert_eq!(chords(&b[6]), chords(&b[4]));
        assert_eq!(
            chords(&b[7]),
            [
                (0.0, "C7".into()),
                (1.0, "C7".into()),
                (2.0, "C7".into()),
                (3.0, "F7".into())
            ]
        );
        assert!(b[8].chords[0].1.is_no_chord());
    }

    fn written(p: &str) -> Vec<usize> {
        spell(&bars(p)).iter().map(|x| x.written).collect()
    }

    #[test]
    fn the_form_is_spelled_out() {
        // a repeat with two endings: 0 1 2(N1) 0 1 3(N2) 4
        assert_eq!(written("{C |D- |N1E- }N2F |G7 Z"), [0, 1, 2, 0, 1, 3, 4]);
        // a repeat played three times, said in its text
        assert_eq!(written("{<3x>C |D- }E- Z"), [0, 1, 0, 1, 0, 1, 2]);
        // three endings
        assert_eq!(written("{C |N1D }N2E }N3F Z"), [0, 1, 0, 2, 0, 3]);
        // D.C. al Fine: back to the start, the end at Fine
        assert_eq!(written("[C |<Fine>D |E |<D.C. al Fine>F Z"), [0, 1, 2, 3, 0, 1]);
        // D.S. al Coda: back to the segno, at the "to coda" sign on to the coda
        assert_eq!(
            written("[C |SD |E Q|<D.S. al Coda>F ]QG |A Z"),
            [0, 1, 2, 3, 1, 2, 4, 5]
        );
        // after D.C. the repeats aren't played again and the last ending is taken
        assert_eq!(
            written("{C |N1D }N2E |<Fine>F |<D.C. al Fine>G Z"),
            [0, 1, 0, 2, 3, 4, 0, 2, 3]
        );
        // two repeat groups each with two endings: each played twice, the endings found in their own group
        assert_eq!(written("{C |N1D }N2E |{F |N1G }N2A Z"), [0, 1, 0, 2, 3, 4, 3, 5]);
        // an ending that opens a repeat of its own (a vamp to end on)
        assert_eq!(written("{C |N1D }{N2E }"), [0, 1, 0, 2, 2]);
        // a custom quality between asterisks
        assert_eq!(bars("[C*-^* |D Z")[0].chords[0].1.quality, "-^");
        // a one-bar repeat
        let b = bars("[C | x |D Z");
        let s = spell(&b);
        assert_eq!(s.len(), 3);
        assert_eq!(s[1].chords, s[0].chords);
    }

    #[test]
    fn chords_are_spelled_and_transposed() {
        let c = Chord {
            root: "Bb".into(),
            quality: "-7".into(),
            bass: Some("Ab".into()),
        };
        assert_eq!(c.display(), "Bbm7/Ab");
        assert_eq!(c.transposed(2, false).text(), "C-7/A#");
        assert_eq!(c.transposed(2, true).text(), "C-7/Bb");
        assert_eq!(c.transposed(-1, true).text(), "A-7/G");
        let q = |q: &str| {
            Chord {
                root: "C".into(),
                quality: q.into(),
                bass: None,
            }
            .display()
        };
        assert_eq!(
            [q("^7"), q("h7"), q("o7"), q("-"), q("^"), q("7alt")],
            ["Cmaj7", "Cm7b5", "Cdim7", "Cm", "Cmaj", "C7alt"]
        );
        assert!(key_uses_flats("F") && key_uses_flats("Eb") && key_uses_flats("D-") && key_uses_flats("C"));
        // (C and A minor have neither: their chords are written with flats, Bb7 rather than A#7)
        assert!(key_uses_flats("A-"));
        assert!(!key_uses_flats("G") && !key_uses_flats("E") && !key_uses_flats("E-"));
        assert_eq!(
            Chart {
                title: "Girl From Ipanema, The".into(),
                composer: String::new(),
                style: String::new(),
                key: String::new(),
                comp_style: String::new(),
                bpm: 0,
                repeats: 0,
                progression: String::new()
            }
            .title_display(),
            "The Girl From Ipanema"
        );
        assert_eq!(
            (
                style_tempo("Medium Swing"),
                style_tempo("Ballad"),
                style_tempo("Up Tempo Swing"),
                style_tempo("Bossa Nova")
            ),
            (140, 70, 240, 130)
        );
    }
}

/// The check against iReal Pro's own sets (task 1.5): every link on a saved copy of its playlists page, read, with
/// the songs refused and why. The page is kept outside the repository.
/// QRS_IREAL_PAGE=/path/main-playlists.html cargo test -p qrs-formats ireal_sets -- --ignored --nocapture
#[cfg(test)]
#[test]
#[ignore]
fn ireal_sets() {
    let page = std::fs::read_to_string(std::env::var("QRS_IREAL_PAGE").unwrap()).unwrap();
    let lists = read_links(&page);
    let mut why: std::collections::BTreeMap<String, usize> = Default::default();
    for l in &lists {
        let bars: usize = l.songs.iter().map(|c| spell(&c.bars().unwrap()).len()).sum();
        let empty = l
            .songs
            .iter()
            .filter(|c| spell(&c.bars().unwrap()).is_empty())
            .count();
        println!(
            "{:<40} {:>5} read  {:>3} refused  {:>6} bars spelled out  {} with none",
            l.name.as_deref().unwrap_or("(no name)"),
            l.songs.len(),
            l.refused.len(),
            bars,
            empty
        );
        for r in &l.refused {
            *why.entry(r.why.clone()).or_default() += 1;
        }
    }
    for (w, n) in &why {
        println!("  {n:>4}  {w}");
    }
}

#[cfg(test)]
#[test]
#[ignore]
fn ireal_outliers() {
    let page = std::fs::read_to_string(std::env::var("QRS_IREAL_PAGE").unwrap()).unwrap();
    for l in read_links(&page) {
        for r in &l.refused {
            println!("REFUSED {} : {}", r.title, r.why);
        }
        let mut shown = 0;
        for c in &l.songs {
            let b = c.bars().unwrap();
            let s = spell(&b);
            if s.len() > 3 * b.len() + 16 && shown < 3 {
                shown += 1;
                println!(
                    "{} | {} written {} spelled | {}",
                    l.name.as_deref().unwrap_or(""),
                    c.title,
                    b.len(),
                    s.len()
                );
                println!("   {}", &c.progression.chars().take(400).collect::<String>());
            }
        }
    }
}

// -- a chart as a feedpak part ---------------------------------------------------------------------------------------

/// A bar of a chord-chart part, on the song's clock.
#[derive(Clone, Debug, PartialEq)]
pub struct PartBar {
    /// Seconds from the song's start.
    pub time: f64,
    pub beats: u8,
    /// The note a beat is (4: a quarter, 8: an eighth).
    pub unit: u8,
    /// The bar as written in the chart.
    pub written: usize,
    /// The chorus it's in, from 1.
    pub chorus: u32,
    pub section: Option<String>,
    /// Its chords and when each starts, in seconds (empty: the chord before goes on).
    pub chords: Vec<(f64, Chord)>,
}

/// A chord chart as a feedpak part (`"type": "chords"`, its file `chords.json`): the chart as iReal wrote it, and
/// its form spelled out, chorus after chorus, on a clock of `bpm` quarter notes a minute.
#[derive(Clone, Debug, PartialEq)]
pub struct ChordPart {
    pub chart: Chart,
    pub bpm: f64,
    pub choruses: u32,
    /// Seconds of count-in before the first bar (one bar's worth, so the first chord isn't at 0).
    pub lead_in: f64,
    pub bars: Vec<PartBar>,
    /// Set when the chart is laid on a recording: where it starts, and the half steps it's moved.
    pub on: Option<Pairing>,
}

/// A chart laid on a recording (new in this fork): its first bar on the recording's found bar `start_bar` (from 0),
/// moved `transpose` half steps (the chords as written are kept).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pairing {
    pub start_bar: usize,
    pub transpose: i32,
}

impl ChordPart {
    /// The chart laid on a recording's bars: `beats` are its found beats (time, a bar starts there), and bar k of
    /// the form, chorus after chorus, falls on found bar k + `start_bar`. Bars past the recording's last are left
    /// out, and so are the recording's bars after the last chorus. Each chord lands where its beat is in the found
    /// bar, between the found beats.
    pub fn on_beats(
        chart: &Chart,
        beats: &[(f64, bool)],
        on: Pairing,
        choruses: u32,
    ) -> Result<ChordPart, String> {
        let form = spell(&chart.bars()?);
        if form.is_empty() {
            return Err("its form has no bars".into());
        }
        // the found bars: each a list of its beats' times
        let mut found: Vec<Vec<f64>> = Vec::new();
        for &(t, down) in beats {
            if down || found.is_empty() {
                if !down && found.is_empty() {
                    continue; // (beats before the first bar: a pickup)
                }
                found.push(vec![t]);
            } else if let Some(b) = found.last_mut() {
                b.push(t);
            }
        }
        if found.len() <= on.start_bar {
            return Err("the recording has no bars there (find its beats first)".into());
        }
        let gaps: Vec<f64> = beats
            .windows(2)
            .map(|w| w[1].0 - w[0].0)
            .filter(|d| *d > 0.05)
            .collect();
        let mut sorted = gaps.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let beat = sorted.get(sorted.len() / 2).copied().unwrap_or(0.5);
        // no number of choruses: as many as the recording has bars for
        let choruses = if choruses == 0 {
            (found.len() - on.start_bar).div_ceil(form.len()).max(1) as u32
        } else {
            choruses
        };
        let mut bars = Vec::new();
        let seq = (1..=choruses.max(1)).flat_map(|c| form.iter().map(move |p| (c, p)));
        for (k, (chorus, p)) in seq.enumerate() {
            let idx = on.start_bar + k;
            let Some(fb) = found.get(idx) else { break };
            let next_start = found
                .get(idx + 1)
                .map(|n| n[0])
                .unwrap_or(fb[fb.len() - 1] + beat);
            // where beat b of the written bar is: between the found beats
            let at = |b: f32| -> f64 {
                let i = (b.floor() as usize).min(fb.len() - 1);
                let here = fb[i];
                let next = fb.get(i + 1).copied().unwrap_or(next_start);
                here + (b as f64 - i as f64).clamp(0.0, 1.0) * (next - here)
            };
            // (a written bar of 4 on a found bar of 4: beat for beat; else the beats scaled to fit)
            let scale = fb.len() as f32 / p.time.0.max(1) as f32;
            bars.push(PartBar {
                time: fb[0],
                beats: fb.len().min(255) as u8,
                unit: p.time.1,
                written: p.written,
                chorus,
                section: p.section.clone(),
                chords: p.chords.iter().map(|(b, c)| (at(b * scale), c.clone())).collect(),
            });
        }
        Ok(ChordPart {
            chart: chart.clone(),
            bpm: 60.0 / beat.max(0.05),
            choruses: bars.last().map_or(1, |b: &PartBar| b.chorus),
            lead_in: bars.first().map_or(0.0, |b| b.time),
            bars,
            on: Some(on),
        })
    }

    /// The chords as they sound: moved by the pairing's half steps (spelled with flats).
    pub fn sounding(&self) -> ChordPart {
        let tr = self.on.map_or(0, |p| p.transpose);
        let mut p = self.clone();
        if tr != 0 {
            for b in &mut p.bars {
                for (_, c) in &mut b.chords {
                    *c = c.transposed(tr, true);
                }
            }
        }
        p
    }

    /// The key the chords sound in: the chart's, moved by the pairing's half steps.
    pub fn sounding_key(&self) -> String {
        transpose_key(&self.chart.key, self.on.map_or(0, |p| p.transpose))
    }

    /// The chords as the song's harmony track (feedpak spec section 7.8, new in this fork): one event where the
    /// chord changes, at the time the part has it (on a recording: chart bar k on found bar k + the start), the
    /// chords as they sound, spelled in the key they sound in, repeats played through. N.C. is an event with no
    /// root. `beats`: the recording's found beats (time, a bar starts there); the bars after the last chorus get one
    /// N.C. event, at the first found bar after it.
    pub fn harmony(&self, beats: &[(f64, bool)]) -> crate::harmony::Harmony {
        use crate::harmony::{Event, FROM_CHART, Harmony};
        let tr = self.on.map_or(0, |p| p.transpose);
        let key = self.sounding_key();
        let flats = key_uses_flats(&key);
        let mut events: Vec<Event> = Vec::new();
        for (t, c) in self.bars.iter().flat_map(|b| b.chords.iter()) {
            let e = if c.is_no_chord() {
                Event::no_chord(*t)
            } else {
                let c = c.transposed(tr, flats);
                Event {
                    t: *t,
                    bass: c.bass.clone().filter(|b| *b != c.root),
                    quality: harmony_quality(&c.quality),
                    root: Some(c.root),
                }
            };
            // (only where the chord changes; nothing to say before the first chord)
            let same = match events.last() {
                Some(l) => l.same_chord(&e),
                None => e.is_no_chord(),
            };
            if !same {
                events.push(e);
            }
        }
        if let Some(last) = self.bars.last()
            && let Some(&(t, _)) = beats.iter().find(|(t, down)| *down && *t > last.time + 1e-6)
            && events.last().is_some_and(|e| !e.is_no_chord())
        {
            events.push(Event::no_chord(t));
        }
        let key = match key.strip_suffix('-') {
            Some(root) => format!("{root}m"),
            None => key,
        };
        Harmony {
            events,
            key: Some(key),
            source: Some(FROM_CHART.into()),
        }
    }

    /// The chart spelled out `choruses` times at `bpm`, after a bar's lead-in.
    pub fn new(chart: &Chart, bpm: f64, choruses: u32) -> Result<ChordPart, String> {
        let written = chart.bars()?;
        let form = spell(&written);
        if form.is_empty() {
            return Err("its form has no bars".into());
        }
        let bpm = if bpm > 10.0 {
            bpm
        } else {
            style_tempo(&chart.style) as f64
        };
        let quarter = 60.0 / bpm;
        let beat_len = |unit: u8| quarter * 4.0 / unit.max(1) as f64;
        let first = form[0].time;
        let lead_in = first.0 as f64 * beat_len(first.1);
        let mut t = lead_in;
        let mut bars = Vec::new();
        for chorus in 1..=choruses.max(1) {
            for p in &form {
                let bl = beat_len(p.time.1);
                bars.push(PartBar {
                    time: t,
                    beats: p.time.0,
                    unit: p.time.1,
                    written: p.written,
                    chorus,
                    section: p.section.clone(),
                    chords: p
                        .chords
                        .iter()
                        .map(|(b, c)| (t + *b as f64 * bl, c.clone()))
                        .collect(),
                });
                t += p.time.0 as f64 * bl;
            }
        }
        Ok(ChordPart {
            chart: chart.clone(),
            bpm,
            choruses: choruses.max(1),
            lead_in,
            bars,
            on: None,
        })
    }

    /// The song's length: its bars and two seconds after.
    pub fn duration(&self) -> f64 {
        self.bars
            .last()
            .map(|b| b.time + b.beats as f64 * 60.0 / self.bpm * 4.0 / b.unit.max(1) as f64)
            .unwrap_or(0.0)
            + 2.0
    }

    /// The bar playing at song time `t` (None before the first and after the last).
    pub fn bar_at(&self, t: f64) -> Option<usize> {
        let i = self.bars.partition_point(|b| b.time <= t);
        (i > 0 && t < self.duration() - 2.0).then(|| i - 1)
    }

    /// The chord sounding at song time `t`: the last one started at or before it.
    pub fn chord_at(&self, t: f64) -> Option<&Chord> {
        self.bars
            .iter()
            .take_while(|b| b.time <= t)
            .flat_map(|b| b.chords.iter())
            .take_while(|(ct, _)| *ct <= t)
            .last()
            .map(|(_, c)| c)
    }

    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::json;
        let c = &self.chart;
        json!({
            "version": 1,
            "source": "ireal",
            "title": c.title,
            "composer": c.composer,
            "style": c.style,
            "key": c.key,
            "comp_style": c.comp_style,
            "chart_bpm": c.bpm,
            "chart_repeats": c.repeats,
            // the chart as iReal wrote it, so a better reader can read it again
            "progression": c.progression,
            "bpm": self.bpm,
            "choruses": self.choruses,
            "lead_in": self.lead_in,
            "paired": self.on.map(|o| json!({"start_bar": o.start_bar, "transpose": o.transpose})),
            "bars": self.bars.iter().map(|b| {
                let mut m = json!({
                    "time": (b.time * 1000.0).round() / 1000.0,
                    "ts": [b.beats, b.unit],
                    "written": b.written,
                    "chorus": b.chorus,
                    "chords": b.chords.iter().map(|(t, ch)| json!({
                        "time": (t * 1000.0).round() / 1000.0,
                        "chord": ch.text(),
                    })).collect::<Vec<_>>(),
                });
                if let Some(s) = &b.section {
                    m["section"] = json!(s);
                }
                m
            }).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &serde_json::Value) -> Result<ChordPart, String> {
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let n = |k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
        let chart = Chart {
            title: s("title"),
            composer: s("composer"),
            style: s("style"),
            key: s("key"),
            comp_style: s("comp_style"),
            bpm: n("chart_bpm") as u32,
            repeats: n("chart_repeats") as u32,
            progression: s("progression"),
        };
        let mut bars = Vec::new();
        for b in v
            .get("bars")
            .and_then(|x| x.as_array())
            .ok_or("chords.json has no bars")?
        {
            let ts = b.get("ts").and_then(|x| x.as_array());
            let tsn = |i: usize, d: u8| {
                ts.and_then(|a| a.get(i))
                    .and_then(|x| x.as_u64())
                    .map_or(d, |x| x as u8)
            };
            let mut chords = Vec::new();
            for c in b.get("chords").and_then(|x| x.as_array()).into_iter().flatten() {
                let text = c.get("chord").and_then(|x| x.as_str()).unwrap_or_default();
                let t = c.get("time").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let ch = if text == "n" {
                    Chord::no_chord()
                } else {
                    let cs: Vec<char> = text.chars().collect();
                    match cs.first() {
                        Some('A'..='G') => match read_chord(&cs) {
                            (Some(ch), _) => ch,
                            _ => continue,
                        },
                        _ => continue,
                    }
                };
                chords.push((t, ch));
            }
            bars.push(PartBar {
                time: b.get("time").and_then(|x| x.as_f64()).unwrap_or(0.0),
                beats: tsn(0, 4),
                unit: tsn(1, 4),
                written: b.get("written").and_then(|x| x.as_u64()).unwrap_or(0) as usize,
                chorus: b.get("chorus").and_then(|x| x.as_u64()).unwrap_or(1) as u32,
                section: b.get("section").and_then(|x| x.as_str()).map(str::to_string),
                chords,
            });
        }
        let on = v.get("paired").filter(|x| x.is_object()).map(|x| Pairing {
            start_bar: x.get("start_bar").and_then(|y| y.as_u64()).unwrap_or(0) as usize,
            transpose: x.get("transpose").and_then(|y| y.as_i64()).unwrap_or(0) as i32,
        });
        Ok(ChordPart {
            on,
            chart,
            bpm: n("bpm").max(1.0),
            choruses: n("choruses").max(1.0) as u32,
            lead_in: n("lead_in"),
            bars,
        })
    }

    /// The song's timeline (`song_timeline.json`): every beat, each bar's first numbered, and a section at each
    /// rehearsal mark.
    pub fn timeline_json(&self) -> serde_json::Value {
        use serde_json::json;
        let quarter = 60.0 / self.bpm;
        let mut beats = Vec::new();
        // the lead-in's beats (no bar number: they come before bar 1)
        let first = self.bars.first().map_or((4, 4), |b| (b.beats, b.unit));
        let bl0 = quarter * 4.0 / first.1.max(1) as f64;
        for k in 0..first.0 {
            beats.push(json!({"time": (k as f64 * bl0 * 1000.0).round() / 1000.0, "measure": -1}));
        }
        let mut sections = Vec::new();
        for (i, b) in self.bars.iter().enumerate() {
            let bl = quarter * 4.0 / b.unit.max(1) as f64;
            for k in 0..b.beats {
                let t = ((b.time + k as f64 * bl) * 1000.0).round() / 1000.0;
                beats.push(json!({"time": t, "measure": if k == 0 { (i + 1) as i64 } else { -1 }}));
            }
            let mark = b
                .section
                .clone()
                .or_else(|| (i == 0 || b.chorus != self.bars[i - 1].chorus).then(|| "A".to_string()));
            if let Some(name) = mark {
                let name = if b.chorus > 1 && (i == 0 || b.chorus != self.bars[i - 1].chorus) {
                    format!("Chorus {}", b.chorus)
                } else {
                    name
                };
                sections.push(json!({"name": name, "number": sections.len() + 1, "time": b.time}));
            }
        }
        json!({
            "version": 1,
            "tempos": [{"time": 0.0, "bpm": self.bpm}],
            "time_signatures": [{"time": 0.0, "ts": [first.0, first.1]}],
            "beats": beats,
            "sections": sections,
        })
    }
}

/// A file name made safe from a title: letters, digits, spaces and a few marks kept.
fn safe_name(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_'(),.&".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let t = t.trim().trim_matches('.').to_string();
    if t.is_empty() {
        "Chart".into()
    } else {
        t.chars().take(80).collect()
    }
}

/// The folder a chart is written to in `dir`: "Title - Composer (chords).feedpak".
pub fn feedpak_path(chart: &Chart, dir: &std::path::Path) -> std::path::PathBuf {
    let who = chart.composer_display();
    let name = if who.is_empty() {
        format!("{} (chords).feedpak", safe_name(&chart.title_display()))
    } else {
        format!(
            "{} - {} (chords).feedpak",
            safe_name(&chart.title_display()),
            safe_name(&who)
        )
    };
    dir.join(name)
}

/// Write a chord-chart song into `dir` as a feedpak folder: its manifest, the part (`chords.json`) and the
/// timeline. Refuses when the folder is there already (the song is in the library).
pub fn write_feedpak(part: &ChordPart, dir: &std::path::Path) -> Result<std::path::PathBuf, String> {
    use serde_json::json;
    let path = feedpak_path(&part.chart, dir);
    if path.exists() {
        return Err(format!(
            "{} is in your library already",
            part.chart.title_display()
        ));
    }
    let c = &part.chart;
    let manifest = json!({
        "feedpak_version": "1.19.0",
        "title": c.title_display(),
        "artist": c.composer_display(),
        "duration": (part.duration() * 1000.0).round() / 1000.0,
        "arrangements": [{
            "id": "chords",
            "name": "Chords",
            "type": "chords",
            "file": "chords.json",
        }],
        "song_timeline": "song_timeline.json",
        "chart_source": {"format": "ireal", "style": c.style, "key": c.key},
    });
    let yaml = serde_norway::to_string(&manifest).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("feedpak.part");
    let _ = std::fs::remove_dir_all(&tmp);
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(&tmp)?;
        std::fs::write(tmp.join("manifest.yaml"), yaml.as_bytes())?;
        std::fs::write(
            tmp.join("chords.json"),
            serde_json::to_vec_pretty(&part.to_json())?,
        )?;
        std::fs::write(
            tmp.join("song_timeline.json"),
            serde_json::to_vec(&part.timeline_json())?,
        )?;
        std::fs::rename(&tmp, &path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_dir_all(&tmp);
        format!("couldn't write {}: {e}", path.display())
    })?;
    Ok(path)
}

/// Write a chord-chart song's part again (a new tempo, or a new number of choruses) into its feedpak folder `path`:
/// `chords.json`, the timeline, and the manifest's length.
pub fn update_feedpak(part: &ChordPart, path: &std::path::Path) -> Result<(), String> {
    let manifest_path = path.join("manifest.yaml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("couldn't read {}: {e}", manifest_path.display()))?;
    let mut manifest: serde_json::Value = serde_norway::from_str(&text).map_err(|e| e.to_string())?;
    manifest["duration"] = serde_json::json!((part.duration() * 1000.0).round() / 1000.0);
    let yaml = serde_norway::to_string(&manifest).map_err(|e| e.to_string())?;
    let write = || -> std::io::Result<()> {
        std::fs::write(
            path.join("chords.json"),
            serde_json::to_vec_pretty(&part.to_json())?,
        )?;
        std::fs::write(
            path.join("song_timeline.json"),
            serde_json::to_vec(&part.timeline_json())?,
        )?;
        std::fs::write(&manifest_path, yaml.as_bytes())
    };
    write().map_err(|e| format!("couldn't write {}: {e}", path.display()))
}

/// Lay a chart on a recording's feedpak folder `pack` (new in this fork): its `chords` part (one only: a chart there
/// already is replaced). The recording, its stems and its timeline are left as they are.
pub fn attach_feedpak(part: &ChordPart, pack: &std::path::Path) -> Result<(), String> {
    if !pack.is_dir() {
        return Err("a chart can be laid on a song kept as a folder only (this one is zipped)".into());
    }
    let manifest_path = pack.join("manifest.yaml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("couldn't read {}: {e}", manifest_path.display()))?;
    let mut manifest: serde_json::Value = serde_norway::from_str(&text).map_err(|e| e.to_string())?;
    let arrs = manifest
        .as_object_mut()
        .ok_or("the song's manifest isn't a map")?
        .entry("arrangements")
        .or_insert_with(|| serde_json::json!([]));
    let list = arrs.as_array_mut().ok_or("the song's parts aren't a list")?;
    list.retain(|e| {
        !e.get("type")
            .and_then(|t| t.as_str())
            .is_some_and(|t| t.eq_ignore_ascii_case("chords"))
    });
    list.push(serde_json::json!({"id": "chords", "name": "Chords", "type": "chords", "file": "chords.json"}));
    let yaml = serde_norway::to_string(&manifest).map_err(|e| e.to_string())?;
    let write = || -> std::io::Result<()> {
        std::fs::write(
            pack.join("chords.json"),
            serde_json::to_vec_pretty(&part.to_json())?,
        )?;
        std::fs::write(&manifest_path, yaml.as_bytes())
    };
    write().map_err(|e| format!("couldn't write {}: {e}", pack.display()))
}

/// Lay a chart on a recording's feedpak `pack`, a folder or a zipped file (`lay_folder`).
pub fn lay_feedpak(
    part: &ChordPart,
    beats: &[(f64, bool)],
    pack: &std::path::Path,
    harmony: bool,
) -> Result<Option<crate::harmony::Wrote>, String> {
    crate::feedpak::edit_in_place(pack, |dir| lay_folder(part, beats, dir, harmony))
}

/// Lay a chart on a recording's feedpak folder `pack` (`attach_feedpak`) and, with `harmony`, write its chords as
/// the song's harmony track too (`ChordPart::harmony` on the recording's found `beats`); without, a harmony track a
/// chart wrote before is removed. A harmony track the song has of its own is never touched. What was done with the
/// harmony track: None when it's off.
fn lay_folder(
    part: &ChordPart,
    beats: &[(f64, bool)],
    pack: &std::path::Path,
    harmony: bool,
) -> Result<Option<crate::harmony::Wrote>, String> {
    attach_feedpak(part, pack)?;
    if harmony {
        crate::harmony::write_chart_harmony(pack, &part.harmony(beats)).map(Some)
    } else {
        crate::harmony::remove_chart_harmony(pack).map(|_| None)
    }
}

/// Take a chart off a recording's feedpak folder `pack` (new in this fork): its `chords` part and file, and the
/// harmony track it wrote. The recording and the rest are left as they are. A folder or a zipped file.
pub fn detach_feedpak(pack: &std::path::Path) -> Result<(), String> {
    crate::feedpak::edit_in_place(pack, detach_folder)
}

fn detach_folder(pack: &std::path::Path) -> Result<(), String> {
    let manifest_path = pack.join("manifest.yaml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("couldn't read {}: {e}", manifest_path.display()))?;
    let mut manifest: serde_json::Value = serde_norway::from_str(&text).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    if let Some(list) = manifest.get_mut("arrangements").and_then(|a| a.as_array_mut()) {
        list.retain(|e| {
            let chords = e
                .get("type")
                .and_then(|t| t.as_str())
                .is_some_and(|t| t.eq_ignore_ascii_case("chords"));
            if chords && let Some(f) = e.get("file").and_then(|f| f.as_str()) {
                files.push(f.to_string());
            }
            !chords
        });
    }
    let yaml = serde_norway::to_string(&manifest).map_err(|e| e.to_string())?;
    std::fs::write(&manifest_path, yaml.as_bytes())
        .map_err(|e| format!("couldn't write {}: {e}", pack.display()))?;
    for f in files {
        if let Ok(rel) = crate::feedpak::safe_relpath(&f) {
            let _ = std::fs::remove_file(pack.join(rel));
        }
    }
    crate::harmony::remove_chart_harmony(pack).map(|_| ())
}

#[cfg(test)]
mod part_tests {
    use super::*;

    fn chart() -> Chart {
        Chart {
            title: "Made Up Blues, The".into(),
            composer: "Tester Ann".into(),
            style: "Medium Swing".into(),
            key: "F".into(),
            comp_style: String::new(),
            bpm: 0,
            repeats: 0,
            progression: "*A{T44F7 |Bb7 |F7 |C-7 F7 |Bb7 |Bo7 |F7 |D7 |G-7 |C7 |F7 D7 |G-7 C7 }".into(),
        }
    }

    #[test]
    fn a_chart_becomes_bars_on_a_clock() {
        let p = ChordPart::new(&chart(), 0.0, 2).unwrap();
        // no tempo in the chart: the style's (Medium Swing, 140); a 12-bar repeat twice a chorus, two choruses
        assert_eq!(p.bpm, 140.0);
        assert_eq!(p.bars.len(), 48);
        let bar = 4.0 * 60.0 / 140.0;
        assert!((p.lead_in - bar).abs() < 1e-9);
        assert!((p.bars[1].time - 2.0 * bar).abs() < 1e-9);
        assert_eq!((p.bars[24].chorus, p.bars[24].written), (2, 0));
        // "C-7 F7": F7 on beat 3
        let b = &p.bars[3];
        assert!((b.chords[1].0 - (b.time + 2.0 * 60.0 / 140.0)).abs() < 1e-9);
        assert_eq!(p.chord_at(b.time + 1.0).map(Chord::text).as_deref(), Some("F7"));
        assert_eq!(p.bar_at(0.1), None);
        assert_eq!(p.bar_at(p.bars[5].time + 0.01), Some(5));
        assert!((p.duration() - (bar + 48.0 * bar + 2.0)).abs() < 1e-9);
    }

    #[test]
    fn a_chart_is_laid_on_a_recordings_bars() {
        // a recording of 30 bars of 4 beats, a little uneven (it speeds up), with a pickup beat first
        let mut beats = vec![(0.1, false)];
        let mut t = 0.5;
        for bar in 0..30 {
            for k in 0..4 {
                beats.push((t, k == 0));
                t += 0.5 - bar as f64 * 0.004;
            }
        }
        let on = Pairing {
            start_bar: 2,
            transpose: -2,
        };
        let p = ChordPart::on_beats(&chart(), &beats, on, 3).unwrap();
        // chart bar k on found bar k + 2: 24 bars a chorus; the third chorus stops where the recording does
        assert_eq!(p.bars.len(), 28);
        let downbeats: Vec<f64> = beats.iter().filter(|b| b.1).map(|b| b.0).collect();
        for (k, b) in p.bars.iter().enumerate() {
            assert!((b.time - downbeats[k + 2]).abs() < 1e-9, "bar {k}");
        }
        // "C-7 F7": F7 on the found bar's third beat
        let b = &p.bars[3];
        let found3: Vec<f64> = beats
            .iter()
            .skip_while(|x| (x.0 - b.time).abs() > 1e-9)
            .take(4)
            .map(|x| x.0)
            .collect();
        assert!((b.chords[1].0 - found3[2]).abs() < 1e-9);
        // the chords as written are kept; as they sound, a whole step down
        assert_eq!(b.chords[0].1.text(), "C-7");
        assert_eq!(p.sounding().bars[3].chords[0].1.text(), "Bb-7");
        // kept and read back with its pairing
        let back = ChordPart::from_json(&p.to_json()).unwrap();
        assert_eq!(back.on, Some(on));
        // nowhere to start: refused
        assert!(
            ChordPart::on_beats(
                &chart(),
                &beats,
                Pairing {
                    start_bar: 40,
                    transpose: 0
                },
                1
            )
            .is_err()
        );
    }

    #[test]
    fn a_chart_laid_on_a_song_folder_keeps_its_other_parts() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("Song.feedpak");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("manifest.yaml"), "title: Song\nartist: Band\nduration: 60\narrangements:\n- id: lead\n  name: Lead\n  file: lead.json\nstems:\n- id: full\n  file: full.ogg\n").unwrap();
        let beats: Vec<(f64, bool)> = (0..80).map(|i| (i as f64 * 0.5, i % 4 == 0)).collect();
        let p = ChordPart::on_beats(&chart(), &beats, Pairing::default(), 1).unwrap();
        attach_feedpak(&p, &pack).unwrap();
        attach_feedpak(&p, &pack).unwrap(); // (again: still one chart)
        let m: serde_json::Value =
            serde_norway::from_str(&std::fs::read_to_string(pack.join("manifest.yaml")).unwrap()).unwrap();
        let ids: Vec<&str> = m["arrangements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["lead", "chords"]);
        assert_eq!(m["stems"][0]["id"], "full");
        assert_eq!(m["title"], "Song");
    }

    #[test]
    fn ireal_qualities_become_the_specs_words() {
        for (q, want) in [
            ("", "maj"),
            ("^", "maj"),
            ("-", "m"),
            ("^7", "maj7"),
            ("-7", "m7"),
            ("7", "7"),
            ("h7", "m7b5"),
            ("h", "m7b5"),
            ("o", "dim"),
            ("o7", "dim7"),
            ("+", "aug"),
            ("sus", "sus4"),
            ("7sus", "7sus4"),
            ("9sus", "9sus4"),
            ("7b9sus", "7b9sus4"),
            ("6", "6"),
            ("-6", "m6"),
            ("69", "69"),
            ("-^7", "mmaj7"),
            ("^7#11", "maj7#11"),
            ("-b6", "mb6"),
            ("7b9", "7b9"),
            ("7alt", "7alt"),
            ("2", "add9"),
            ("add9", "add9"),
            ("min^11", "mmaj11"),
            ("min13", "m13"),
            ("7(add13)", "7add13"),
            ("maj(add4)", "add4"),
        ] {
            assert_eq!(harmony_quality(q), want, "{q}");
        }
        assert_eq!(transpose_key("F", -2), "Eb");
        assert_eq!(transpose_key("D-", 2), "E-");
        assert_eq!(transpose_key("F", 0), "F");
    }

    #[test]
    fn a_charts_chords_become_the_songs_harmony_on_the_found_bars() {
        // made up: a slash chord, a bar of N.C., a chord held over two bars, and a chorus that ends where it starts
        let chart = Chart {
            progression: "*A[T44F^7 |G-7 C7/E |F^7 |n |Bb^7 Bo7 |F^7/C D7 |G-7 C7sus |F^7 Z".into(),
            ..chart()
        };
        // a recording of 24 bars of 4 beats, half a second each, its first two bars before the chart starts
        let beats: Vec<(f64, bool)> = (0..96).map(|i| (1.0 + i as f64 * 0.5, i % 4 == 0)).collect();
        let downbeat = |k: usize| 1.0 + k as f64 * 2.0;
        let on = Pairing {
            start_bar: 2,
            transpose: 0,
        };
        let p = ChordPart::on_beats(&chart, &beats, on, 2).unwrap();
        let h = p.harmony(&beats);
        let ev: Vec<(f64, Option<&str>, &str, Option<&str>)> = h
            .events
            .iter()
            .map(|e| (e.t, e.root.as_deref(), e.quality.as_str(), e.bass.as_deref()))
            .collect();
        // chart bar k's chord on found bar k + 2; a chord on beat 3 two beats into it
        assert_eq!(ev[0], (downbeat(2), Some("F"), "maj7", None));
        assert_eq!(ev[1], (downbeat(3), Some("G"), "m7", None));
        assert_eq!(ev[2], (downbeat(3) + 1.0, Some("C"), "7", Some("E")));
        assert_eq!(ev[3], (downbeat(4), Some("F"), "maj7", None));
        // N.C.: no root
        assert_eq!(ev[4], (downbeat(5), None, "", None));
        assert_eq!(ev[5], (downbeat(6), Some("Bb"), "maj7", None));
        assert_eq!(ev[6], (downbeat(6) + 1.0, Some("B"), "dim7", None));
        assert_eq!(ev[7], (downbeat(7), Some("F"), "maj7", Some("C")));
        assert_eq!(ev[9].2, "m7");
        assert_eq!(ev[10], (downbeat(8) + 1.0, Some("C"), "7sus4", None));
        // the last bar's F^7 and the second chorus's first: one event (only where the chord changes)
        assert_eq!(ev[11], (downbeat(9), Some("F"), "maj7", None));
        assert_eq!(ev[12], (downbeat(11), Some("G"), "m7", None));
        // after the second chorus (16 bars from found bar 2): one N.C., on found bar 18, and nothing after
        assert_eq!(*ev.last().unwrap(), (downbeat(18), None, "", None));
        assert_eq!(ev.iter().filter(|e| e.0 >= downbeat(18)).count(), 1);
        assert_eq!(h.key.as_deref(), Some("F"));
        assert!(h.from_chart());
        crate::harmony::check_schema(&h.to_json()).unwrap();
        // (QRS_HARMONY_OUT: the track written there, to check with the spec's schema file and a validator)
        if let Ok(out) = std::env::var("QRS_HARMONY_OUT") {
            std::fs::write(out, serde_json::to_vec_pretty(&h.to_json()).unwrap()).unwrap();
        }
        // laid a whole step down: the chords as they sound, spelled in E flat
        let low = ChordPart::on_beats(
            &chart,
            &beats,
            Pairing {
                start_bar: 2,
                transpose: -2,
            },
            2,
        )
        .unwrap();
        let h = low.harmony(&beats);
        assert_eq!(h.key.as_deref(), Some("Eb"));
        assert_eq!(
            (h.events[2].root.as_deref(), h.events[2].bass.as_deref()),
            (Some("Bb"), Some("D"))
        );
        assert_eq!(h.events[6].root.as_deref(), Some("A"));
        // a recording that ends with the chart (as many choruses as fit, three): no N.C. after it
        let p = ChordPart::on_beats(&chart, &beats, Pairing::default(), 0).unwrap();
        assert_eq!(p.bars.len(), 24);
        assert!(!p.harmony(&beats).events.last().unwrap().is_no_chord());
    }

    #[test]
    fn a_chart_laid_with_its_harmony_is_moved_and_taken_off() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("Song.feedpak");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("manifest.yaml"), "title: Song\nartist: Band\nduration: 60\narrangements:\n- id: lead\n  name: Lead\n  file: lead.json\nstems:\n- id: full\n  file: full.ogg\n").unwrap();
        let beats: Vec<(f64, bool)> = (0..80).map(|i| (i as f64 * 0.5, i % 4 == 0)).collect();
        let open = |p: &std::path::Path| crate::feedpak::FeedpakPackage::open(p).unwrap();
        let p = ChordPart::on_beats(&chart(), &beats, Pairing::default(), 1).unwrap();
        assert_eq!(
            lay_feedpak(&p, &beats, &pack, true).unwrap(),
            Some(crate::harmony::Wrote::Written)
        );
        assert_eq!(open(&pack).harmony().unwrap().events[0].t, 0.0);
        // moved a bar: written again
        let on = Pairing {
            start_bar: 1,
            transpose: 0,
        };
        let p = ChordPart::on_beats(&chart(), &beats, on, 1).unwrap();
        lay_feedpak(&p, &beats, &pack, true).unwrap();
        assert_eq!(open(&pack).harmony().unwrap().events[0].t, 2.0);
        // laid again with the harmony off: the chart's track goes
        assert_eq!(lay_feedpak(&p, &beats, &pack, false).unwrap(), None);
        assert!(open(&pack).harmony().is_none() && !pack.join("harmony.json").exists());
        // taken off: the part, its file and its harmony; the song's other parts stay
        lay_feedpak(&p, &beats, &pack, true).unwrap();
        detach_feedpak(&pack).unwrap();
        let mut pk = open(&pack);
        assert!(pk.chord_part().is_none() && pk.harmony().is_none());
        assert!(!pack.join("chords.json").exists() && !pack.join("harmony.json").exists());
        assert_eq!(
            pk.arrangements.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(),
            ["lead"]
        );
        // a song with a harmony track of its own: laid, and its track kept as it was
        let own = r#"{"version": 1, "events": [{"t": 0.0, "root": "E", "quality": "m"}]}"#;
        std::fs::write(pack.join("harmony.json"), own).unwrap();
        assert_eq!(
            lay_feedpak(&p, &beats, &pack, true).unwrap(),
            Some(crate::harmony::Wrote::KeptTheSongs)
        );
        detach_feedpak(&pack).unwrap();
        assert_eq!(std::fs::read_to_string(pack.join("harmony.json")).unwrap(), own);
    }

    #[test]
    fn a_chart_is_laid_on_and_taken_off_a_zipped_song() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("Song.feedpak");
        let mut zw = zip::ZipWriter::new(std::fs::File::create(&pack).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("manifest.yaml", opts).unwrap();
        zw.write_all(b"title: Song\nartist: Band\nduration: 60\narrangements:\n- id: lead\n  name: Lead\n  file: arrangements/lead.json\nstems:\n- id: full\n  file: stems/full.ogg\n").unwrap();
        zw.start_file("stems/full.ogg", opts).unwrap();
        zw.write_all(b"not really audio").unwrap();
        zw.finish().unwrap();
        let beats: Vec<(f64, bool)> = (0..80).map(|i| (i as f64 * 0.5, i % 4 == 0)).collect();
        let open = |p: &std::path::Path| crate::feedpak::FeedpakPackage::open(p).unwrap();
        let p = ChordPart::on_beats(&chart(), &beats, Pairing::default(), 1).unwrap();
        lay_feedpak(&p, &beats, &pack, true).unwrap();
        // still one zipped file, now with the chart and its harmony, and the audio as it was
        assert!(pack.is_file());
        let mut pk = open(&pack);
        assert!(pk.chord_part().is_some() && pk.harmony().is_some());
        let mut z = zip::ZipArchive::new(std::fs::File::open(&pack).unwrap()).unwrap();
        assert_eq!(z.by_index(0).unwrap().name().unwrap(), "manifest.yaml");
        let mut audio = String::new();
        std::io::Read::read_to_string(&mut z.by_name("stems/full.ogg").unwrap(), &mut audio).unwrap();
        assert_eq!(audio, "not really audio");
        detach_feedpak(&pack).unwrap();
        let mut pk = open(&pack);
        assert!(pk.chord_part().is_none() && pk.harmony().is_none());
        // nothing left beside it
        let left: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["Song.feedpak"]);
    }

    #[test]
    fn a_chord_chart_song_is_written_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let p = ChordPart::new(&chart(), 120.0, 1).unwrap();
        let path = write_feedpak(&p, dir.path()).unwrap();
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            "The Made Up Blues - Ann Tester (chords).feedpak"
        );
        // in the library once
        assert!(write_feedpak(&p, dir.path()).unwrap_err().contains("already"));
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path.join("chords.json")).unwrap()).unwrap();
        let back = ChordPart::from_json(&v).unwrap();
        assert_eq!(back.chart, p.chart);
        assert_eq!(back.bars.len(), p.bars.len());
        assert_eq!(
            back.bars[3].chords.iter().map(|c| c.1.text()).collect::<Vec<_>>(),
            ["C-7", "F7"]
        );
        assert!((back.bars[3].chords[1].0 - p.bars[3].chords[1].0).abs() < 1e-3);
        // the feedpak opens: its title, the chords part listed, its beats and sections read from the timeline
        let mut pk = crate::feedpak::FeedpakPackage::open(&path).unwrap();
        assert_eq!(
            (pk.title(), pk.artist()),
            ("The Made Up Blues".to_string(), "Ann Tester".to_string())
        );
        let info = pk
            .arrangements
            .iter()
            .find(|a| a.key == "chords")
            .cloned()
            .unwrap();
        let arr = pk.load(&info, 1.0).unwrap();
        assert!(arr.notes.is_empty() && arr.chords.is_empty());
        // (bar numbers are 1-based in the file, 0-based once read; the lead-in's beats have none)
        assert_eq!(arr.beats.iter().filter(|b| b.measure >= 0).count(), 24);
        assert_eq!(pk.chord_part().unwrap().bars.len(), 24);
        // a new tempo: the same bars, longer, and the song with them
        let slower = ChordPart::new(&p.chart, 60.0, 1).unwrap();
        update_feedpak(&slower, &path).unwrap();
        let mut pk = crate::feedpak::FeedpakPackage::open(&path).unwrap();
        let back = pk.chord_part().unwrap();
        assert_eq!((back.bpm, back.bars.len()), (60.0, 24));
        assert!((pk.duration() - slower.duration()).abs() < 1e-3);
        assert!(slower.duration() > 1.9 * (p.duration() - 2.0));
    }
}
