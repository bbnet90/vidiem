//! Undo and redo. A step keeps the whole project; projects are small and unchanged steps share nothing but cost little.
use crate::model::Project;
use std::sync::Arc;

const MOST: usize = 200;

pub struct History { past: Vec<Arc<Project>>, future: Vec<Arc<Project>>, now: Arc<Project>, /** Changes with the same name in a row are one step, such as a dragged slider */ run: Option<String>, /** While a run goes on: the project before it, and the changes without what followed from them */ raw: Option<(Arc<Project>, Project)> }

impl History {
    pub fn new(p: Project) -> Self { Self { past: vec![], future: vec![], now: Arc::new(p), run: None, raw: None } }
    pub fn now(&self) -> &Arc<Project> { &self.now }
    /// Changes the project as one step. `run`: a name that joins it to the step before, if that had the same name.
    pub fn change<R>(&mut self, run: Option<&str>, f: impl FnOnce(&mut Project) -> R) -> R {
        let mut p = (*self.now).clone();
        let out = f(&mut p);
        self.put(run, p);
        out
    }
    /// `after` gets the project and how it was before the whole run, so that dragging there and back leaves no trace
    pub fn change_then<R>(&mut self, run: Option<&str>, f: impl FnOnce(&mut Project) -> R, after: impl FnOnce(&mut Project, &Project)) -> R {
        let kept = self.raw.take().filter(|_| run.is_some() && self.run.as_deref() == run);
        let (base, mut raw) = kept.unwrap_or_else(|| (self.now.clone(), (*self.now).clone()));
        let out = f(&mut raw);
        let mut p = raw.clone();
        after(&mut p, &base);
        self.put(run, p);
        if run.is_some() { self.raw = Some((base, raw)); }
        out
    }
    pub fn put(&mut self, run: Option<&str>, mut p: Project) {
        self.raw = None;
        let changed = std::mem::replace(&mut p.changed, self.now.changed);
        if p == *self.now { return; }
        let joined = run.is_some() && self.run.as_deref() == run;
        let old = std::mem::replace(&mut self.now, Arc::new(Project { changed, ..p }));
        if !joined { self.past.push(old); if self.past.len() > MOST { self.past.remove(0); } }
        self.future.clear();
        self.run = run.map(str::to_owned);
    }
    /// The next change starts a new step
    pub fn stop_run(&mut self) { (self.run, self.raw) = (None, None); }
    pub fn undo(&mut self) -> bool {
        let Some(p) = self.past.pop() else { return false };
        self.future.push(std::mem::replace(&mut self.now, p));
        self.stop_run();
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(p) = self.future.pop() else { return false };
        self.past.push(std::mem::replace(&mut self.now, p));
        self.stop_run();
        true
    }
    pub fn can_undo(&self) -> bool { !self.past.is_empty() }
    pub fn can_redo(&self) -> bool { !self.future.is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn steps() {
        let mut h = History::new(Project::new("a", 1920, 1080, 30.0));
        h.change(None, |p| p.name = "b".into());
        h.change(Some("s"), |p| p.fps = 25.0);
        h.change(Some("s"), |p| p.fps = 24.0);
        h.change(None, |_| ());
        assert!(h.undo());
        assert_eq!((h.now().fps, h.now().name.as_str()), (30.0, "b"));
        assert!(h.undo() && !h.undo());
        assert!(h.redo() && h.redo() && !h.redo());
        assert_eq!(h.now().fps, 24.0);
    }
}
