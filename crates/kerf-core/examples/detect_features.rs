//! Save the measurements song detection makes of a project, as a fixture for
//! `tests/detect_broadcasts.rs`:
//! `cargo run --release -p kerf-core --example detect_features -- <project.kerf> <out.gz>`
//!
//! The recordings themselves can't be shared; their measurements (loudness,
//! flatness, bass, persistence, talk, every 100 ms) are enough to test the
//! decisions [`find_boundaries`](kerf_core::detect::find_boundaries) makes,
//! and can't be turned back into audio. Run it again after a deliberate
//! change to [`analyze`](kerf_core::detect::analyze).
//!
//! Format (little-endian, gzipped): `KDF1`, sample rate (u32), start, end and
//! hop (u64 frames), hop count (u32), the reference loudness (f32), then
//! each series as i16: momentary and short-term loudness and bass in
//! hundredths of a dB, flatness (raw and smoothed), persistence and talk in
//! ten-thousandths.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use kerf_core::cache::AudioCache;
use kerf_core::detect::analyze;
use kerf_core::session;

fn main() -> kerf_core::Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let [project, out] = args.as_slice() else {
        eprintln!("usage: detect_features <project.kerf> <out.gz>");
        std::process::exit(2);
    };
    let cache = AudioCache::open_default().ok().map(Arc::new);
    let p = session::load(project, cache)?;
    let tracks: Vec<_> = p.tracks.iter().map(|t| t.id).collect();
    let a = analyze(&p, &tracks, 0, p.length(), &mut |_| true)?;

    let mut b = Vec::new();
    b.extend_from_slice(b"KDF1");
    b.extend_from_slice(&p.sample_rate.to_le_bytes());
    for v in [a.start, a.end, a.hop] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&(a.len() as u32).to_le_bytes());
    b.extend_from_slice(&a.reference.to_le_bytes());
    let series: [(&[f32], f32); 7] = [
        (&a.momentary, 100.0),
        (&a.short_term, 100.0),
        (&a.flatness, 10_000.0),
        (&a.flatness_smooth, 10_000.0),
        (&a.bass_db, 100.0),
        (&a.persistence, 10_000.0),
        (&a.speech, 10_000.0),
    ];
    for (v, scale) in series {
        assert_eq!(v.len(), a.len());
        for &x in v {
            let q = (x * scale).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            b.extend_from_slice(&q.to_le_bytes());
        }
    }
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(&b)?;
    std::fs::write(out, gz.finish()?)?;
    eprintln!(
        "{} hops ({:.0} min) -> {}",
        a.len(),
        a.len() as f64 * kerf_core::detect::HOP_SECS / 60.0,
        out.display()
    );
    Ok(())
}
