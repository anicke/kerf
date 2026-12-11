//! The playhead while playing: it moves the same distance every display
//! refresh, on time with what is heard ([`Playhead`]), so the view can follow
//! it smoothly (the timeline then scrolls by fractions of a pixel, drawing the
//! waveform from tiles: see `wave_tiles`).

use std::time::{Duration, Instant};

use crate::audio::Playback;

/// Display refreshes, as seen from UI frames while playing (when the UI
/// draws every refresh): their interval, as the system reports it or, failing
/// that, the median of the last few frame intervals; and when each frame's
/// refresh was.
///
/// A frame starts some time after its refresh, a varying time: usually a
/// little, now and then a few milliseconds more. Frames never start before
/// their refresh, though, so the earliest starts mark the refreshes: the
/// estimate follows a frame that starts earlier than it expects at once, and
/// one that starts later only slowly. Frames after a missed refresh don't
/// move it: one that ran long leaves the next starting at no set time.
#[derive(Clone, Copy, Debug, Default)]
struct Refresh {
    /// When the last frame started, and its refresh.
    last: Option<(Instant, Instant)>,
    recent: [f64; Self::RECENT],
    seen: usize,
}

/// A UI frame while playing.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    /// The refresh interval (seconds).
    period: f64,
    /// Refreshes since the last frame.
    steps: f64,
    /// When this frame's refresh was.
    refresh: Instant,
}

impl Refresh {
    const RECENT: usize = 9;
    /// How far a late frame moves the estimate of its refresh.
    const LATE_PULL: f64 = 0.01;

    /// Note a frame starting at `now`, given the refresh interval the system
    /// reports (`None` at the start of a run, or after a stall).
    fn frame(&mut self, now: Instant, reported: Option<f64>) -> Option<Frame> {
        let (last, refresh) = self.last.replace((now, now))?;
        let dt = now.duration_since(last).as_secs_f64();
        if dt > 0.25 {
            return None;
        }
        self.recent[self.seen % Self::RECENT] = dt;
        self.seen += 1;
        let period = reported.unwrap_or_else(|| {
            let mut d = self.recent;
            let d = &mut d[..self.seen.min(Self::RECENT)];
            d.sort_by(f64::total_cmp);
            d[d.len() / 2]
        });
        let since = now.duration_since(refresh).as_secs_f64();
        let steps = (since / period).round().max(1.0);
        let expected = refresh + Duration::from_secs_f64(steps * period);
        let refresh = match now.checked_duration_since(expected) {
            _ if steps > 1.0 => expected,
            Some(late) => expected + late.mul_f64(Self::LATE_PULL),
            None => now,
        };
        self.last = Some((now, refresh));
        Some(Frame {
            period,
            steps,
            refresh,
        })
    }

    /// End the run: the next frame starts one.
    fn pause(&mut self) {
        self.last = None;
    }
}

/// The playhead the timeline draws.
///
/// The reported position moves only when the device takes a buffer, so
/// drawn as is the playhead (and the audio scrolling past it) would judder.
/// Instead the estimate advances by whole display refreshes at the playback
/// speed, so every frame moves exactly as far as the last, and is eased onto
/// the audio clock, read for when the frame will be on screen: the refresh
/// after the frame's own, not after the frame started (which would carry the
/// frame's lateness). A jump (seek, loop) snaps to it. Easing makes the steps
/// match the audio clock whatever small error the refresh interval has.
#[derive(Debug, Default)]
pub struct Playhead {
    refresh: Refresh,
    /// Position this frame (project frames), while playing.
    pos: Option<f64>,
    /// How far it moves each refresh (project frames, negative backwards).
    advance: Option<f64>,
}

impl Playhead {
    /// Advance; call once at the start of each UI frame, with what the
    /// player reports (`None` when not playing) and the refresh interval the
    /// system reports, if it does.
    pub fn tick(&mut self, now: Instant, playback: Option<Playback>, refresh: Option<f64>) {
        let Some(Playback { clock, rate }) = playback else {
            *self = Self {
                refresh: self.refresh,
                ..Self::default()
            };
            self.refresh.pause();
            return;
        };
        let frame = self.refresh.frame(now, refresh);
        let shown = frame.map_or(now, |f| f.refresh + Duration::from_secs_f64(f.period));
        let target = clock.at(shown);
        let pos = match (self.pos, frame) {
            (Some(pos), Some(Frame { period, steps, .. })) => {
                let pos = pos + steps * period * clock.vel;
                let err = target - pos;
                if err.abs() > rate * 0.1 {
                    target
                } else {
                    // About a quarter second to settle: slow enough to hide
                    // frame-time jitter, quick enough that drift never shows.
                    pos + err * (1.0 - 0.94f64.powf(steps))
                }
            }
            _ => target,
        };
        self.pos = Some(pos);
        self.advance = frame.map(|f| f.period * clock.vel);
    }

    /// Where to draw the playhead (frame), while playing.
    pub fn position(&self) -> Option<f64> {
        self.pos.map(|pos| pos.max(0.0))
    }

    /// How far the playhead moves each refresh (project frames, negative
    /// backwards), once the refresh interval is known.
    pub fn advance(&self) -> Option<f64> {
        self.advance
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::AudioClock;

    #[test]
    fn refreshes_are_counted_by_the_reported_or_measured_interval() {
        let t0 = Instant::now();
        let period = 1.0 / 60.0;
        let at = |s: f64| t0 + Duration::from_secs_f64(s);
        let mut r = Refresh::default();
        assert_eq!(r.frame(at(0.0), Some(period)), None);
        // A missed refresh counts two, give or take a couple of ms.
        let f = r.frame(at(2.0 * period + 0.002), Some(period)).unwrap();
        assert_eq!((f.period, f.steps), (period, 2.0));
        // Unreported, the median of recent intervals, slow ones and all.
        let mut r = Refresh::default();
        let mut t = 0.0;
        r.frame(at(t), None);
        for dt in [0.05, 0.003, period, period, period, period, period] {
            t += dt;
            r.frame(at(t), None);
        }
        let p = r.frame(at(t + period), None).unwrap().period;
        assert!((p - period).abs() < 1e-9, "{p}");
        // A stall starts a new run.
        r.pause();
        assert_eq!(r.frame(at(t + 5.0), None), None);
    }

    #[test]
    fn refreshes_are_found_through_late_frames() {
        let t0 = Instant::now();
        let period = 1.0 / 60.0;
        let mut r = Refresh::default();
        for n in 0..300 {
            // Frames start 0.5 to 2.5 ms after their refresh, now and then
            // 6 ms late, and once in a while a refresh is missed and the next
            // frame starts right after the long one, 5 ms early.
            if n % 53 == 30 {
                continue;
            }
            let late = if n % 53 == 31 {
                -0.005
            } else if n % 37 == 20 {
                0.006
            } else {
                [0.0005, 0.002, 0.001, 0.0025, 0.0007][n % 5]
            };
            let refresh = t0 + Duration::from_secs_f64(n as f64 * period);
            let start = t0 + Duration::from_secs_f64(n as f64 * period + late + 0.01);
            let refresh = refresh + Duration::from_secs_f64(0.01);
            let Some(f) = r.frame(start, Some(period)) else {
                continue;
            };
            assert_eq!(f.steps, if n % 53 == 31 { 2.0 } else { 1.0 }, "frame {n}");
            if n > 10 {
                // Locked to the earliest starts, late frames or not.
                let off = f.refresh.duration_since(refresh).as_secs_f64();
                assert!((0.0005..0.0007).contains(&off), "frame {n}: {off}");
            }
        }
    }

    #[test]
    fn playhead_advances_evenly_through_jittery_frames() {
        let mut ph = Playhead::default();
        let t0 = Instant::now();
        // The system reports 60 Hz; the display really runs at 59.94.
        let period = 1.0 / 59.94;
        let mut last = None;
        let mut steps = vec![];
        for n in 0..240 {
            let ideal = n as f64 * period;
            // The callback runs every 10 ms and knows exactly when audio is heard.
            let cb = (ideal / 0.01).floor() * 0.01;
            let clock = AudioClock {
                gen: 0,
                pos: cb * 48_000.0,
                at: t0 + Duration::from_secs_f64(cb),
                vel: 48_000.0,
            };
            let playback = Playback {
                clock,
                rate: 48_000.0,
            };
            // The UI frame starts up to 2 ms late, and now and then 6 ms.
            let jitter = if n % 37 == 20 {
                0.006
            } else {
                [0.0, 0.0015, 0.0004, 0.002, 0.0009][n % 5]
            };
            ph.tick(
                t0 + Duration::from_secs_f64(ideal + jitter),
                Some(playback),
                Some(1.0 / 60.0),
            );
            let pos = ph.position().unwrap();
            if let Some(l) = last {
                steps.push(pos - l);
            }
            last = Some(pos);
            if n > 120 {
                // On time for when the frame is shown (one refresh ahead),
                // give or take the lag the refresh error leaves.
                let truth = (ideal + period) * 48_000.0;
                assert!((pos - truth).abs() < 96.0, "frame {n}: {pos} vs {truth}");
            }
        }
        // Once settled, every frame moves the same distance, late or not:
        // the display's true refresh at 48 kHz, not the reported one.
        let true_step = period * 48_000.0;
        for (k, d) in steps.iter().enumerate().skip(120) {
            assert!((d - true_step).abs() < 1.0, "step {k}: {d} vs {true_step}");
        }
        assert!((ph.advance().unwrap() - 800.0).abs() < 1e-6);
        ph.tick(t0, None, None);
        assert_eq!(ph.position(), None);
        assert_eq!(ph.advance(), None);
    }
}
