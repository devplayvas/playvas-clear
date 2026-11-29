//! What was changed and can be taken back.
//!
//! There is one change for each thing that was changed: from what it was
//! before the first change to what it is after the last one. If something
//! else changed it in between, what was before that is not gone back to.

/// A change of one thing.
pub trait Change {
    /// Whether both are about the same thing.
    fn same(&self, other: &Self) -> bool;
    /// Whether `later` started from what this change led to.
    fn leads_to(&self, later: &Self) -> bool;
    /// This change and then `later`, as one.
    fn then(&mut self, later: Self);
    /// Whether nothing is different in the end.
    fn is_nothing(&self) -> bool;
}

/// Adds a change that was made.
pub fn remember<T: Change>(changes: &mut Vec<T>, change: T) {
    match changes.iter().position(|earlier| earlier.same(&change)) {
        Some(at) if changes[at].leads_to(&change) => {
            changes[at].then(change);
            if changes[at].is_nothing() {
                changes.remove(at);
            }
        }
        // Something else came in between.
        Some(at) => changes[at] = change,
        None => changes.push(change),
    }
}

/// What a thing is now, compared with a change of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    /// As before the change.
    Before,
    /// As after it.
    After,
    /// Something else changed it since.
    Other,
    /// It cannot be read.
    Unknown,
}

/// How taking changes back went.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome<T> {
    pub restored: usize,
    /// Changed by something else since; given up.
    pub given_up: usize,
    /// To be tried again.
    pub left: Vec<T>,
}

/// Takes changes back. `restore` is given all that are to be taken back and
/// does what it can; what became of them is looked at afterwards.
pub fn restore_all<T: Change>(changes: Vec<T>, now: &dyn Fn(&T) -> Now, restore: impl FnOnce(&[T])) -> Outcome<T> {
    let mut outcome = Outcome { restored: 0, given_up: 0, left: Vec::new() };
    let mut open = Vec::new();
    for change in changes {
        match now(&change) {
            // Taken back already, by a try that could not be looked at.
            Now::Before => outcome.restored += 1,
            Now::After => open.push(change),
            Now::Other => outcome.given_up += 1,
            Now::Unknown => outcome.left.push(change),
        }
    }
    if !open.is_empty() {
        restore(&open);
    }
    for change in open {
        match now(&change) {
            Now::Before => outcome.restored += 1,
            Now::Other => outcome.given_up += 1,
            Now::After | Now::Unknown => outcome.left.push(change),
        }
    }
    outcome
}
