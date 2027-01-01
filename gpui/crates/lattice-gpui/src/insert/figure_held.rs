//! Figure writes the write entry refused (a draft, a read-only role, a
//! repair), kept until it allows them.

use std::{collections::HashMap, path::PathBuf};

/// A write to try again.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Job {
    /// Complete the roots that include this entry.
    Entry(String),
    /// Render this drawing again; `unattended` when no one asked for it.
    Drawing { path: String, unattended: bool },
}

/// Each held job with the sets of files it was refused: it is due as soon as
/// any one set may be written whole.
#[derive(Default)]
pub struct Held(HashMap<Job, Vec<Vec<PathBuf>>>);

impl Held {
    /// What `job`'s latest run was refused, in place of what an earlier run
    /// was; none forgets the job.
    pub fn keep(&mut self, job: Job, refused: Vec<Vec<PathBuf>>) {
        if refused.is_empty() {
            self.0.remove(&job);
        } else {
            self.0.insert(job, refused);
        }
    }

    /// Takes the jobs `allows` now lets run.
    pub fn due(&mut self, mut allows: impl FnMut(&[PathBuf]) -> bool) -> Vec<Job> {
        let due: Vec<Job> = self
            .0
            .iter()
            .filter(|(_, refused)| refused.iter().any(|files| allows(files)))
            .map(|(job, _)| job.clone())
            .collect();
        for job in &due {
            self.0.remove(job);
        }
        due
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Another project is open: its files are no longer this window's.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests;
