//! A project plus its undo/redo history and save state.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::project::{Project, TrackId};
use crate::Frame;

/// How the project was last shown in the editor, saved with it so it opens
/// the same way. It is not part of the project: changing it is not an edit,
/// and tools that don't show the project keep it as it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewState {
    /// Horizontal zoom: frames per point.
    pub zoom: f64,
    /// Frame at the left edge of the timeline.
    pub scroll: f64,
    /// Vertical scroll of the tracks (points).
    pub vscroll: f32,
    pub cursor: Frame,
    /// Height of tracks without a height of their own (points).
    pub track_height: f32,
    /// Tracks resized individually.
    pub track_heights: BTreeMap<TrackId, f32>,
    /// Waveform amplitude zoom.
    pub vertical_zoom: f32,
    /// Waveforms on a dB scale.
    pub db_scale: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            zoom: 0.0,
            scroll: 0.0,
            vscroll: 0.0,
            cursor: 0,
            track_height: 0.0,
            track_heights: BTreeMap::new(),
            vertical_zoom: 1.0,
            db_scale: false,
        }
    }
}

/// Default number of undo steps kept. Snapshots share audio, so each step
/// costs only the size of the clip/track metadata.
pub const DEFAULT_UNDO_LIMIT: usize = 1000;

#[derive(Clone)]
struct Snapshot {
    label: String,
    project: Project,
    revision: u64,
    /// Set while a continuous gesture (e.g. a fader drag) is extending this step.
    merge_key: Option<String>,
}

/// One state in [`Document::history_states`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryState<'a> {
    /// The edit that led to this state; `None` for the oldest state kept.
    pub label: Option<&'a str>,
    /// This is the state last saved.
    pub saved: bool,
}

/// See [`Document::snapshots`].
pub struct HistorySnapshots<'a> {
    pub undo: Vec<(&'a str, &'a Project)>,
    pub redo: Vec<(&'a str, &'a Project)>,
}

#[derive(Clone)]
pub struct Document {
    project: Project,
    revision: u64,
    next_revision: u64,
    saved_revision: u64,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    undo_limit: usize,
    /// Project file this document was loaded from / saved to.
    pub path: Option<PathBuf>,
    /// How the editor last showed it (saved with it).
    pub view: Option<ViewState>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new(Project::default())
    }
}

impl Document {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            revision: 0,
            next_revision: 1,
            saved_revision: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_limit: DEFAULT_UNDO_LIMIT,
            path: None,
            view: None,
        }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Changes with each edit/undo/redo; use to invalidate caches.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Run an edit as one undoable step. On error the project is left
    /// untouched. Edits that change nothing do not create an undo step.
    pub fn apply<T>(
        &mut self,
        label: impl Into<String>,
        edit: impl FnOnce(&mut Project) -> Result<T>,
    ) -> Result<T> {
        let before = self.project.clone();
        match edit(&mut self.project) {
            Ok(v) => {
                if self.project != before {
                    self.push_undo(label.into(), before);
                }
                Ok(v)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Like [`apply`](Self::apply), but consecutive calls with the same
    /// `merge_key` collapse into one undo step until [`end_merge`](Self::end_merge).
    /// Use for continuous gestures such as dragging a fader.
    pub fn apply_merged<T>(
        &mut self,
        label: impl Into<String>,
        merge_key: &str,
        edit: impl FnOnce(&mut Project) -> Result<T>,
    ) -> Result<T> {
        let extending = self.redo.is_empty()
            && self
                .undo
                .last()
                .is_some_and(|s| s.merge_key.as_deref() == Some(merge_key));
        let before = self.project.clone();
        match edit(&mut self.project) {
            Ok(v) => {
                if self.project != before {
                    if extending {
                        self.revision = self.next_revision;
                        self.next_revision += 1;
                    } else {
                        self.push_undo(label.into(), before);
                        self.undo.last_mut().unwrap().merge_key = Some(merge_key.to_string());
                    }
                }
                Ok(v)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Finish a merged gesture; the next edit starts a new undo step.
    pub fn end_merge(&mut self) {
        if let Some(s) = self.undo.last_mut() {
            s.merge_key = None;
        }
    }

    fn push_undo(&mut self, label: String, before: Project) {
        self.end_merge();
        self.undo.push(Snapshot {
            label,
            project: before,
            revision: self.revision,
            merge_key: None,
        });
        if self.undo.len() > self.undo_limit {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.revision = self.next_revision;
        self.next_revision += 1;
    }

    /// Undo the last edit; returns its label.
    pub fn undo(&mut self) -> Option<String> {
        let snap = self.undo.pop()?;
        let label = snap.label.clone();
        let current = Snapshot {
            label: snap.label,
            project: std::mem::replace(&mut self.project, snap.project),
            revision: self.revision,
            merge_key: None,
        };
        self.revision = snap.revision;
        self.redo.push(current);
        Some(label)
    }

    /// Redo the last undone edit; returns its label.
    pub fn redo(&mut self) -> Option<String> {
        let snap = self.redo.pop()?;
        let label = snap.label.clone();
        let current = Snapshot {
            label: snap.label,
            project: std::mem::replace(&mut self.project, snap.project),
            revision: self.revision,
            merge_key: None,
        };
        self.revision = snap.revision;
        self.undo.push(current);
        Some(label)
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|s| s.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|s| s.label.as_str())
    }

    /// Labels of undoable steps, oldest first.
    pub fn history(&self) -> impl Iterator<Item = &str> {
        self.undo.iter().map(|s| s.label.as_str())
    }

    /// Every state in the history, oldest first: the starting state (no
    /// label), then one per edit, including undone edits that can be redone.
    /// Use with [`history_position`](Self::history_position) and
    /// [`go_to`](Self::go_to).
    pub fn history_states(&self) -> Vec<HistoryState<'_>> {
        let start = std::iter::once((
            None,
            self.undo.first().map_or(self.revision, |s| s.revision),
        ));
        // Undo entry i holds the state before edit i, so the state after it
        // is entry i + 1's (or the current one for the last edit).
        let done = self.undo.iter().enumerate().map(|(i, s)| {
            let rev = self.undo.get(i + 1).map_or(self.revision, |n| n.revision);
            (Some(s.label.as_str()), rev)
        });
        // Redo entries hold the state after their edit; the next one is last.
        let undone = self
            .redo
            .iter()
            .rev()
            .map(|s| (Some(s.label.as_str()), s.revision));
        start
            .chain(done)
            .chain(undone)
            .map(|(label, rev)| HistoryState {
                label,
                saved: rev == self.saved_revision,
            })
            .collect()
    }

    /// The project at `index` in [`history_states`](Self::history_states).
    pub fn state(&self, index: usize) -> Option<&Project> {
        let now = self.undo.len();
        match index.cmp(&now) {
            // Undo entry i holds the state before edit i: state i.
            std::cmp::Ordering::Less => Some(&self.undo[index].project),
            std::cmp::Ordering::Equal => Some(&self.project),
            // Redo entries hold the state after their edit, the next one last.
            std::cmp::Ordering::Greater => {
                let j = index - now - 1;
                self.redo
                    .len()
                    .checked_sub(j + 1)
                    .map(|k| &self.redo[k].project)
            }
        }
    }

    /// Index of the current state in [`history_states`](Self::history_states).
    pub fn history_position(&self) -> usize {
        self.undo.len()
    }

    /// Undo or redo until the state at `index` in
    /// [`history_states`](Self::history_states) is current (clamped to the
    /// newest). Returns whether anything changed.
    pub fn go_to(&mut self, index: usize) -> bool {
        let index = index.min(self.undo.len() + self.redo.len());
        let mut changed = false;
        while self.undo.len() > index && self.undo().is_some() {
            changed = true;
        }
        while self.undo.len() < index && self.redo().is_some() {
            changed = true;
        }
        changed
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
    }

    /// Treat the current state as unsaved (e.g. work restored after a crash).
    pub fn mark_unsaved(&mut self) {
        self.saved_revision = u64::MAX;
    }

    /// The history as `(label, state)` pairs, for saving it: `undo` oldest
    /// first, each the state *before* its edit; `redo` with the next edit to
    /// redo last, each the state *after* its edit.
    pub fn snapshots(&self) -> HistorySnapshots<'_> {
        fn pairs(v: &[Snapshot]) -> Vec<(&str, &Project)> {
            v.iter().map(|s| (s.label.as_str(), &s.project)).collect()
        }
        HistorySnapshots {
            undo: pairs(&self.undo),
            redo: pairs(&self.redo),
        }
    }

    /// A document whose history is `undo` and `redo` (as returned by
    /// [`snapshots`](Self::snapshots)), with `project` current and saved.
    pub fn with_history(
        project: Project,
        undo: Vec<(String, Project)>,
        redo: Vec<(String, Project)>,
    ) -> Self {
        let mut doc = Self::new(project);
        let mut rev = 0;
        let mut snap = |(label, project): (String, Project)| {
            rev += 1;
            Snapshot {
                label,
                project,
                revision: rev,
                merge_key: None,
            }
        };
        doc.undo = undo.into_iter().map(&mut snap).collect();
        doc.redo = redo.into_iter().map(&mut snap).collect();
        doc.revision = rev + 1;
        doc.next_revision = rev + 2;
        doc.saved_revision = doc.revision;
        doc
    }

    pub fn set_undo_limit(&mut self, limit: usize) {
        self.undo_limit = limit.max(1);
        while self.undo.len() > self.undo_limit {
            self.undo.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit;
    use crate::error::Error;
    use crate::AudioBuffer;

    fn doc() -> (Document, crate::TrackId) {
        let mut p = Project::new(1000, 1);
        let t = p.add_source_as_track("t", None, AudioBuffer::new(1000, vec![vec![0.5; 1000]]), 0);
        (Document::new(p), t)
    }

    #[test]
    fn undo_redo_roundtrip() {
        let (mut d, t) = doc();
        let p0 = d.project().clone();
        d.apply("Split", |p| edit::split_at(p, &[t], 500)).unwrap();
        let p1 = d.project().clone();
        d.apply("Delete", |p| edit::ripple_delete(p, &[t], 100, 200))
            .unwrap();
        let p2 = d.project().clone();
        assert!(d.is_dirty());
        assert_eq!(d.undo_label(), Some("Delete"));

        assert_eq!(d.undo().as_deref(), Some("Delete"));
        assert_eq!(d.project(), &p1);
        assert_eq!(d.undo().as_deref(), Some("Split"));
        assert_eq!(d.project(), &p0);
        assert!(!d.is_dirty(), "back at the saved state");
        assert_eq!(d.undo(), None);

        assert_eq!(d.redo().as_deref(), Some("Split"));
        assert_eq!(d.redo().as_deref(), Some("Delete"));
        assert_eq!(d.project(), &p2);
        assert_eq!(d.redo(), None);
    }

    #[test]
    fn new_edit_clears_redo() {
        let (mut d, t) = doc();
        d.apply("A", |p| edit::split_at(p, &[t], 500)).unwrap();
        d.undo();
        d.apply("B", |p| edit::split_at(p, &[t], 300)).unwrap();
        assert_eq!(d.redo_label(), None);
    }

    #[test]
    fn noop_and_failed_edits_leave_no_history() {
        let (mut d, t) = doc();
        d.apply("Split outside", |p| edit::split_at(p, &[t], 5000))
            .unwrap();
        assert_eq!(d.undo_label(), None);
        let before = d.project().clone();
        let r = d.apply("Bad", |p| {
            edit::split_at(p, &[t], 500)?;
            Err::<(), _>(Error::InvalidRange)
        });
        assert!(r.is_err());
        assert_eq!(d.project(), &before, "failed edit rolled back");
        assert_eq!(d.undo_label(), None);
        assert!(!d.is_dirty());
    }

    #[test]
    fn merged_gesture_is_one_step() {
        let (mut d, t) = doc();
        for g in [0.9f32, 0.8, 0.7] {
            d.apply_merged("Track gain", "gain", |p| {
                p.track_mut(t).unwrap().gain = g;
                Ok(())
            })
            .unwrap();
        }
        d.end_merge();
        d.apply_merged("Track gain", "gain", |p| {
            p.track_mut(t).unwrap().gain = 0.5;
            Ok(())
        })
        .unwrap();
        assert_eq!(d.history().count(), 2);
        d.undo();
        assert_eq!(d.project().track(t).unwrap().gain, 0.7);
        d.undo();
        assert_eq!(d.project().track(t).unwrap().gain, 1.0);
    }

    #[test]
    fn history_states_and_go_to() {
        let (mut d, t) = doc();
        let p0 = d.project().clone();
        d.apply("A", |p| edit::split_at(p, &[t], 100)).unwrap();
        let pa = d.project().clone();
        d.apply("B", |p| edit::split_at(p, &[t], 200)).unwrap();
        d.mark_saved();
        d.apply("C", |p| edit::split_at(p, &[t], 300)).unwrap();
        let pc = d.project().clone();
        d.undo();
        let labels = |d: &Document| {
            d.history_states()
                .iter()
                .map(|s| s.label.unwrap_or("-").to_string())
                .collect::<Vec<_>>()
        };
        let saved = |d: &Document| d.history_states().iter().position(|s| s.saved);
        assert_eq!(labels(&d), ["-", "A", "B", "C"]);
        assert_eq!(d.history_position(), 2);
        assert_eq!(saved(&d), Some(2));

        assert!(d.go_to(1));
        assert_eq!(d.project(), &pa);
        assert_eq!(labels(&d), ["-", "A", "B", "C"], "jumping keeps every step");
        assert_eq!(saved(&d), Some(2));
        assert!(d.is_dirty());

        assert!(d.go_to(99), "clamped to the newest");
        assert_eq!(d.history_position(), 3);
        assert_eq!(d.project(), &pc);
        assert!(!d.go_to(3));

        d.go_to(2);
        assert!(!d.is_dirty(), "back at the saved state");
        d.go_to(0);
        assert_eq!(d.project(), &p0);
        assert_eq!(saved(&d), Some(2));
    }

    #[test]
    fn every_history_state_can_be_read_in_place() {
        let (mut d, t) = doc();
        let mut states = vec![d.project().clone()];
        for at in [100, 200, 300, 400] {
            d.apply("Split", |p| edit::split_at(p, &[t], at)).unwrap();
            states.push(d.project().clone());
        }
        d.undo();
        d.undo(); // now at state 2, with two steps to redo
        for (i, s) in states.iter().enumerate() {
            assert_eq!(d.state(i), Some(s), "state {i}");
        }
        assert_eq!(d.state(5), None);
        // Reading matches what going there gives.
        for i in 0..5 {
            let mut c = d.clone();
            c.go_to(i);
            assert_eq!(c.project(), d.state(i).unwrap());
        }
    }

    #[test]
    fn undo_limit() {
        let (mut d, t) = doc();
        d.set_undo_limit(3);
        for i in 1..10 {
            d.apply(format!("s{i}"), |p| edit::split_at(p, &[t], i * 50))
                .unwrap();
        }
        assert_eq!(d.history().collect::<Vec<_>>(), ["s7", "s8", "s9"]);
    }
}
