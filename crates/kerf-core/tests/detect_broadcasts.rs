//! Song detection on real radio broadcasts, from the measurements
//! `examples/detect_features.rs` saved of them (the recordings themselves
//! can't be shared).

use std::io::Read;

use kerf_core::detect::{find_boundaries, Analysis, BoundaryKind, DetectSettings};

/// A fixture, and its sample rate.
fn load(name: &str) -> (Analysis, u32) {
    let path = format!("{}/tests/fixtures/{name}.gz", env!("CARGO_MANIFEST_DIR"));
    let mut b = Vec::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap())
        .read_to_end(&mut b)
        .unwrap();
    assert_eq!(&b[..4], b"KDF1", "{path}");
    let mut at = 4;
    let mut take = |n: usize| {
        let s = &b[at..at + n];
        at += n;
        s.to_vec()
    };
    let u32_ = |s: Vec<u8>| u32::from_le_bytes(s.try_into().unwrap());
    let u64_ = |s: Vec<u8>| u64::from_le_bytes(s.try_into().unwrap()) as kerf_core::Frame;
    let sr = u32_(take(4));
    let (start, end, hop) = (u64_(take(8)), u64_(take(8)), u64_(take(8)));
    let n = u32_(take(4)) as usize;
    let reference = f32::from_le_bytes(take(4).try_into().unwrap());
    let mut series = |scale: f32| -> Vec<f32> {
        take(2 * n)
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| i16::from_le_bytes(c) as f32 / scale)
            .collect()
    };
    let a = Analysis {
        start,
        end,
        hop,
        momentary: series(100.0),
        short_term: series(100.0),
        flatness: series(10_000.0),
        flatness_smooth: series(10_000.0),
        reference,
        bass_db: series(100.0),
        persistence: series(10_000.0),
        speech: series(10_000.0),
    };
    (a, sr)
}

fn secs(t: &str) -> f64 {
    let (m, s) = t.split_once(':').unwrap();
    m.parse::<f64>().unwrap() * 60.0 + s.parse::<f64>().unwrap()
}

/// Boundaries found with the default settings: (seconds, kind).
fn detect(name: &str) -> Vec<(f64, BoundaryKind)> {
    let (a, sr) = load(name);
    find_boundaries(&a, &DetectSettings::default())
        .iter()
        .map(|b| (b.position as f64 / sr as f64, b.kind))
        .collect()
}

use BoundaryKind::{AfterIntro, Outro, Song};

/// What detection finds today. A change to detection that moves these should
/// be deliberate: check it against `broadcasts_find_the_hand_placed_songs`,
/// then update the list.
#[test]
fn broadcasts_detect_as_before() {
    let expected: [(&str, &[(&str, BoundaryKind)]); 3] = [
        (
            "foreigner",
            &[
                ("1:17.8", AfterIntro),
                ("3:56.5", Song),
                ("9:05.4", Song),
                ("15:36.7", Song),
                ("19:42.8", Song),
                ("26:53.1", Song),
                ("29:44.3", Song),
                ("32:30.2", Song),
                ("38:30.6", Song),
                ("40:06.2", Song),
                ("47:23.8", Song),
                ("51:51.8", Song),
            ],
        ),
        (
            "europe",
            &[
                ("0:48.7", AfterIntro),
                ("4:02.8", Song),
                ("7:44.4", Song),
                ("12:41.7", Song),
                ("17:12.9", Song),
                ("20:15.2", Song),
                ("23:17.9", Outro),
            ],
        ),
        (
            "floor-jansen",
            &[
                ("0:36.4", AfterIntro),
                ("3:37.9", Song),
                ("6:37.6", Song),
                ("11:57.6", Song),
                ("17:17.3", Song),
                ("24:53.4", Song),
                ("29:07.8", Song),
            ],
        ),
    ];
    for (name, want) in expected {
        let got = detect(name);
        let same = got.len() == want.len()
            && got
                .iter()
                .zip(want)
                .all(|(&(t, k), &(w, wk))| (t - secs(w)).abs() < 0.15 && k == wk);
        assert!(same, "{name}: found {got:?}");
    }
}

/// How close detection comes to where songs really start (markers placed by
/// hand, or checked by ear). A song counts as found within 10 s; anything
/// else found is extra. Better detection may raise these numbers, never lower
/// them.
#[test]
fn broadcasts_find_the_hand_placed_songs() {
    let cases: [(&str, &[&str], usize, usize); 3] = [
        // A festival set; detection was tuned on it.
        (
            "foreigner",
            &[
                "3:57.10", "9:41.89", "15:43.36", "19:47.54", "26:58.76", "40:05.70", "47:21.50",
            ],
            6,
            5,
        ),
        // Talk leading into songs: detection puts the marker where it starts.
        (
            "europe",
            &["0:48.70", "4:02.80", "7:58.50", "13:06.66", "17:03.69"],
            3,
            3,
        ),
        // Not used for tuning.
        (
            "floor-jansen",
            &[
                "0:36.40", "3:37.90", "6:37.60", "11:57.60", "17:17.30", "24:53.40", "29:07.80",
            ],
            7,
            0,
        ),
    ];
    for (name, songs, min_found, max_extra) in cases {
        let got = detect(name);
        let near = |a: f64, b: f64| (a - b).abs() <= 10.0;
        let found = songs
            .iter()
            .filter(|s| got.iter().any(|&(t, _)| near(t, secs(s))))
            .count();
        // The end of an introduction or the start of an outro isn't a song.
        let extra = got
            .iter()
            .filter(|&&(t, k)| k == Song && !songs.iter().any(|s| near(t, secs(s))))
            .count();
        assert!(
            found >= min_found,
            "{name}: {found} of {} songs found: {got:?}",
            songs.len()
        );
        assert!(extra <= max_extra, "{name}: {extra} extra: {got:?}");
    }
}
