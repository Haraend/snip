//! The export queue: jobs in order, one running at a time, in memory only. `J` is what a job
//! needs to run; the queue never looks inside it. Output names are reserved when a job is added.

use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tokio::sync::watch;

use crate::export::{numbered_stem, Outcome};
use crate::plan;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Waiting,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl State {
    pub fn finished(self) -> bool {
        !matches!(self, State::Waiting | State::Running)
    }
}

/// A file of a batch that failed while the rest went on.
#[derive(Debug, Serialize, Clone)]
pub struct FileFailure {
    pub name: String,
    pub message: String,
}

/// What the queue shows of a job.
#[derive(Debug, Clone)]
pub struct Meta {
    /// First output file name.
    pub name: String,
    /// Settings in a few words.
    pub summary: String,
    /// Files the job makes.
    pub items: usize,
}

/// How a job ended.
#[derive(Debug, Default)]
pub struct Ended {
    pub outcomes: Vec<Outcome>,
    pub error: Option<String>,
    pub failures: Vec<FileFailure>,
    pub copied: bool,
}

pub struct Entry<J> {
    pub id: String,
    pub meta: Meta,
    pub state: State,
    pub ended: Ended,
    /// Output paths held while the job waits or runs.
    pub reserved: Vec<PathBuf>,
    pub job: J,
    cancel: Option<watch::Sender<bool>>,
}

/// What `Queue::cancel` did.
#[derive(Debug, PartialEq)]
pub enum Cancel {
    /// Waiting: now cancelled.
    Dropped,
    /// Running: ffmpeg is being stopped; the runner reports the end.
    Signalled,
    /// Already finished, or unknown.
    Nothing,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct JobView {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub items: usize,
    pub state: State,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outcomes: Vec<Outcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failures: Vec<FileFailure>,
    pub copied: bool,
}

#[derive(Serialize, Clone)]
pub struct Snapshot {
    pub jobs: Vec<JobView>,
    pub paused: bool,
}

pub struct Queue<J> {
    entries: Vec<Entry<J>>,
    paused: bool,
}

impl<J> Default for Queue<J> {
    fn default() -> Self {
        Queue { entries: Vec::new(), paused: false }
    }
}

impl<J: Clone> Queue<J> {
    pub fn add(&mut self, id: String, meta: Meta, reserved: Vec<PathBuf>, job: J) {
        self.entries.push(Entry { id, meta, state: State::Waiting, ended: Ended::default(), reserved, job, cancel: None });
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.id == id)
    }

    pub fn entry_mut(&mut self, id: &str) -> Option<&mut Entry<J>> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Output paths of jobs that wait or run.
    pub fn reserved(&self) -> HashSet<PathBuf> {
        self.entries.iter().filter(|e| !e.state.finished()).flat_map(|e| e.reserved.iter().cloned()).collect()
    }

    /// Jobs that wait or run.
    pub fn unfinished(&self) -> usize {
        self.entries.iter().filter(|e| !e.state.finished()).count()
    }

    pub fn is_running(&self) -> bool {
        self.entries.iter().any(|e| e.state == State::Running)
    }

    /// Start the first waiting job unless paused or one runs: its id, job and cancel receiver.
    pub fn start_next(&mut self) -> Option<(String, J, watch::Receiver<bool>)> {
        if self.paused || self.is_running() {
            return None;
        }
        let e = self.entries.iter_mut().find(|e| e.state == State::Waiting)?;
        let (tx, rx) = watch::channel(false);
        e.state = State::Running;
        e.cancel = Some(tx);
        Some((e.id.clone(), e.job.clone(), rx))
    }

    /// Record how the running job `id` ended; `state` is Done, Failed or Cancelled.
    pub fn finish(&mut self, id: &str, state: State, ended: Ended) {
        if let Some(e) = self.entry_mut(id) {
            e.state = state;
            e.ended = ended;
            e.cancel = None;
        }
    }

    pub fn cancel(&mut self, id: &str) -> Cancel {
        let Some(e) = self.entry_mut(id) else { return Cancel::Nothing };
        match e.state {
            State::Waiting => {
                e.state = State::Cancelled;
                Cancel::Dropped
            }
            State::Running => {
                if let Some(tx) = &e.cancel {
                    let _ = tx.send(true);
                }
                Cancel::Signalled
            }
            _ => Cancel::Nothing,
        }
    }

    /// Drop a finished job from the list.
    pub fn remove(&mut self, id: &str) -> bool {
        match self.find(id) {
            Some(i) if self.entries[i].state.finished() => {
                self.entries.remove(i);
                true
            }
            _ => false,
        }
    }

    /// Swap a waiting job with the waiting one before (`-1`) or after (`1`) it.
    pub fn move_by(&mut self, id: &str, dir: i32) -> bool {
        let Some(i) = self.find(id).filter(|&i| self.entries[i].state == State::Waiting) else { return false };
        let other = if dir < 0 {
            (0..i).rev().find(|&j| self.entries[j].state == State::Waiting)
        } else {
            (i + 1..self.entries.len()).find(|&j| self.entries[j].state == State::Waiting)
        };
        match other {
            Some(j) => {
                self.entries.swap(i, j);
                true
            }
            None => false,
        }
    }

    /// Put a failed or cancelled job back at the end of the line.
    pub fn retry(&mut self, id: &str) -> bool {
        match self.find(id) {
            Some(i) if matches!(self.entries[i].state, State::Failed | State::Cancelled) => {
                let mut e = self.entries.remove(i);
                e.state = State::Waiting;
                e.ended = Ended::default();
                self.entries.push(e);
                true
            }
            _ => false,
        }
    }

    pub fn clear_finished(&mut self) {
        self.entries.retain(|e| !e.state.finished());
    }

    /// Cancel everything that waits or runs (for quitting).
    pub fn cancel_all(&mut self) {
        let ids: Vec<String> = self.entries.iter().filter(|e| !e.state.finished()).map(|e| e.id.clone()).collect();
        for id in ids {
            self.cancel(&id);
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let jobs = self
            .entries
            .iter()
            .map(|e| JobView {
                id: e.id.clone(),
                name: e.meta.name.clone(),
                summary: e.meta.summary.clone(),
                items: e.meta.items,
                state: e.state,
                outcomes: e.ended.outcomes.clone(),
                error: e.ended.error.clone(),
                failures: e.ended.failures.clone(),
                copied: e.ended.copied,
            })
            .collect();
        Snapshot { jobs, paused: self.paused }
    }
}

/// The names a job wants for its outputs.
pub enum Wanted<'a> {
    /// One output, `<stem>.<ext>`.
    One(&'a str),
    /// `<stem>-1.<ext>` … `<stem>-n.<ext>`.
    Numbered(&'a str, usize),
    /// One output per stem.
    Each(&'a [String]),
}

/// Pick the output stems for a job so that no file exists under them and none is reserved by
/// another job: the stems to run with and the paths they will make. `taken` is what other jobs
/// hold; `exists` tells which files are already there.
pub fn reserve(dir: &Path, ext: &str, wanted: &Wanted, taken: &HashSet<PathBuf>, exists: impl Fn(&Path) -> bool) -> (Vec<String>, Vec<PathBuf>) {
    let free = |p: &Path| !exists(p) && !taken.contains(p);
    match wanted {
        Wanted::One(stem) => {
            let p = plan::unique_path(dir, stem, ext, |p| !free(p));
            (vec![stem_of(&p)], vec![p])
        }
        Wanted::Numbered(stem, n) => {
            let mut base = stem.to_string();
            let mut k = 2;
            loop {
                let paths: Vec<PathBuf> = (1..=*n).map(|i| dir.join(format!("{}.{ext}", numbered_stem(&base, i)))).collect();
                if paths.iter().all(|p| free(p)) {
                    return (vec![base], paths);
                }
                base = format!("{stem}-{k}");
                k += 1;
            }
        }
        Wanted::Each(stems) => {
            let mut held: HashSet<PathBuf> = HashSet::new();
            let mut out = (Vec::new(), Vec::new());
            for s in stems.iter() {
                let p = plan::unique_path(dir, s, ext, |p| !free(p) || held.contains(p));
                held.insert(p.clone());
                out.0.push(stem_of(&p));
                out.1.push(p);
            }
            out
        }
    }
}

fn stem_of(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    type Q = Queue<u32>;

    fn meta(name: &str) -> Meta {
        Meta { name: name.into(), summary: String::new(), items: 1 }
    }

    fn queue(n: usize) -> Q {
        let mut q = Q::default();
        for i in 1..=n {
            q.add(format!("j{i}"), meta(&format!("clip{i}.mp4")), vec![PathBuf::from(format!("/out/clip{i}.mp4"))], i as u32);
        }
        q
    }

    fn states(q: &Q) -> Vec<(String, State)> {
        q.snapshot().jobs.into_iter().map(|j| (j.id, j.state)).collect()
    }

    fn order(q: &Q) -> Vec<String> {
        q.snapshot().jobs.into_iter().map(|j| j.id).collect()
    }

    #[test]
    fn jobs_run_one_at_a_time_in_order() {
        let mut q = queue(3);
        let (id, job, _rx) = q.start_next().unwrap();
        assert_eq!((id.as_str(), job), ("j1", 1));
        assert!(q.start_next().is_none());
        q.finish("j1", State::Done, Ended::default());
        assert_eq!(q.start_next().unwrap().0, "j2");
        assert_eq!(q.unfinished(), 2);
    }

    #[test]
    fn moving_swaps_with_the_neighbouring_waiting_job() {
        let mut q = queue(4);
        q.start_next();
        // The running job stays first; j3 can go up to the front of the waiting ones only.
        assert!(q.move_by("j3", -1));
        assert_eq!(order(&q), ["j1", "j3", "j2", "j4"]);
        assert!(!q.move_by("j3", -1));
        assert!(!q.move_by("j1", 1));
        assert!(q.move_by("j3", 1));
        assert!(q.move_by("j2", 1));
        assert_eq!(order(&q), ["j1", "j3", "j2", "j4"]);
        assert!(!q.move_by("j4", 1));
        // A cancelled job in between is skipped.
        q.cancel("j2");
        assert!(q.move_by("j4", -1));
        assert_eq!(order(&q), ["j1", "j4", "j2", "j3"]);
    }

    #[test]
    fn cancelling_a_waiting_job_drops_it_and_frees_its_names() {
        let mut q = queue(2);
        q.start_next();
        assert_eq!(q.cancel("j2"), Cancel::Dropped);
        assert_eq!(states(&q)[1].1, State::Cancelled);
        assert!(!q.reserved().contains(Path::new("/out/clip2.mp4")));
        assert!(q.reserved().contains(Path::new("/out/clip1.mp4")));
        assert_eq!(q.cancel("j2"), Cancel::Nothing);
        assert_eq!(q.cancel("nope"), Cancel::Nothing);
    }

    #[test]
    fn cancelling_the_running_job_signals_it() {
        let mut q = queue(2);
        let (_, _, rx) = q.start_next().unwrap();
        assert!(!*rx.borrow());
        assert_eq!(q.cancel("j1"), Cancel::Signalled);
        assert!(*rx.borrow());
        // Still running until the runner reports.
        assert_eq!(states(&q)[0].1, State::Running);
        q.finish("j1", State::Cancelled, Ended::default());
        assert_eq!(q.start_next().unwrap().0, "j2");
    }

    #[test]
    fn retry_requeues_failed_and_cancelled_at_the_end() {
        let mut q = queue(3);
        q.start_next();
        q.finish("j1", State::Failed, Ended { error: Some("boom".into()), ..Ended::default() });
        q.cancel("j2");
        assert!(!q.retry("j3"));
        assert!(q.retry("j1"));
        assert_eq!(order(&q), ["j2", "j3", "j1"]);
        let v = q.snapshot().jobs;
        assert_eq!((v[2].state, v[2].error.clone()), (State::Waiting, None));
        assert!(q.retry("j2"));
        assert_eq!(q.start_next().unwrap().0, "j3");
    }

    #[test]
    fn pause_lets_the_running_job_finish_and_starts_nothing_new() {
        let mut q = queue(2);
        q.start_next();
        q.set_paused(true);
        assert!(q.is_running());
        q.finish("j1", State::Done, Ended::default());
        assert!(q.start_next().is_none());
        q.set_paused(false);
        assert_eq!(q.start_next().unwrap().0, "j2");
    }

    #[test]
    fn finished_jobs_are_removed_and_cleared() {
        let mut q = queue(4);
        q.start_next();
        assert!(!q.remove("j1"));
        assert!(!q.remove("j2"));
        q.finish("j1", State::Done, Ended::default());
        q.cancel("j2");
        q.cancel("j3");
        assert!(q.remove("j3"));
        q.clear_finished();
        assert_eq!(order(&q), ["j4"]);
    }

    #[test]
    fn cancel_all_stops_everything_unfinished() {
        let mut q = queue(3);
        let (_, _, rx) = q.start_next().unwrap();
        q.cancel_all();
        assert!(*rx.borrow());
        assert_eq!(states(&q).iter().filter(|(_, s)| *s == State::Cancelled).count(), 2);
    }

    #[test]
    fn names_avoid_files_and_other_jobs() {
        let dir = Path::new("/out");
        let mut taken: HashSet<PathBuf> = HashSet::new();
        let on_disk = |p: &Path| p == Path::new("/out/a.mp4");
        let (stems, paths) = reserve(dir, "mp4", &Wanted::One("a"), &taken, on_disk);
        assert_eq!(stems, ["a-2"]);
        taken.extend(paths);
        let (stems, _) = reserve(dir, "mp4", &Wanted::One("a"), &taken, on_disk);
        assert_eq!(stems, ["a-3"]);
        let (stems, _) = reserve(dir, "mp4", &Wanted::One("b"), &taken, on_disk);
        assert_eq!(stems, ["b"]);
    }

    #[test]
    fn numbered_outputs_move_together_to_a_free_base() {
        let dir = Path::new("/out");
        let mut taken: HashSet<PathBuf> = HashSet::new();
        let on_disk = |p: &Path| p == Path::new("/out/take-2.mp4");
        let (stems, paths) = reserve(dir, "mp4", &Wanted::Numbered("take", 3), &taken, on_disk);
        assert_eq!(stems, ["take-2"]);
        assert_eq!(paths, [dir.join("take-2-1.mp4"), dir.join("take-2-2.mp4"), dir.join("take-2-3.mp4")]);
        taken.extend(paths);
        let (stems, _) = reserve(dir, "mp4", &Wanted::Numbered("take", 2), &taken, on_disk);
        assert_eq!(stems, ["take-3"]);
    }

    #[test]
    fn batch_stems_stay_distinct_from_each_other() {
        let dir = Path::new("/out");
        let wanted = vec!["x-clip".to_string(), "x-clip".to_string()];
        let (stems, paths) = reserve(dir, "mp4", &Wanted::Each(&wanted), &HashSet::new(), |_| false);
        assert_eq!(stems, ["x-clip", "x-clip-2"]);
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn a_waiting_job_keeps_its_names_until_it_ends() {
        let mut q = queue(1);
        assert!(q.reserved().contains(Path::new("/out/clip1.mp4")));
        q.start_next();
        assert!(q.reserved().contains(Path::new("/out/clip1.mp4")));
        q.finish("j1", State::Failed, Ended::default());
        assert!(q.reserved().is_empty());
    }
}
