//! Markup: writes the marked-up picture as a new PNG next to the original on
//! the file worker, records Undo for it and words the toast. The original is
//! never written to.

use std::io;
use std::path::{Path, PathBuf};

use log::{info, warn};
use vento_core::actions::ActionId;
use vento_core::fileops::CopyRecord;
use vento_core::geometry::Point;
use vento_core::i18n::tr;
use vento_core::markup::save::{Written, write_png_next_to};

use super::{Executor, LastOp, result_notice};

/// Callback told, on the main thread, how a Markup save ended: the new
/// file's path, or `None` when nothing was written.
pub type MarkupDone = Box<dyn FnOnce(Option<&Path>)>;

/// Toast text for a copy saved next to the original.
fn saved_text() -> String {
    tr("Saved next to the original")
}

/// The worker's half of a save: writes `png` beside `original` under a free
/// name. A panic ends it as a failure, so the window still hears of it.
fn markup_work(original: &Path, png: &[u8]) -> io::Result<Written> {
    let write = || write_png_next_to(original, png);
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(write))
        .unwrap_or_else(|_| Err(io::Error::other("internal error")))
}

impl Executor {
    /// Writes `png` as a new file next to `original` on the file worker,
    /// then runs `done` on the main thread and, when a file was written,
    /// toasts "Saved next to the original" with Undo. Returns `false`, with
    /// a toast and `done` never called, when nothing started: another job
    /// is running, or the worker could not start.
    pub fn markup_job(&self, original: PathBuf, png: Vec<u8>, at: Point, done: MarkupDone) -> bool {
        if self.refuse_if_busy(at) {
            return false;
        }
        *self.markup_done.borrow_mut() = Some(done);
        let target = original.clone();
        self.spawn_file_job(
            ActionId::Markup,
            move || markup_work(&target, &png),
            move |executor, written| executor.markup_finished(original, written, at),
            None,
            None,
            at,
        );
        if !self.busy.get() {
            // The worker could not start, and said so.
            self.markup_done.borrow_mut().take();
            return false;
        }
        true
    }

    /// The save ended, on the main thread: the window hears of it first
    /// (it marks the new file as vento's own and closes), then a new file
    /// becomes the one Undo removes, with its toast; one whose fingerprint
    /// could not be read is toasted without Undo. A failure is the
    /// window's to say; it stays open.
    fn markup_finished(&self, original: PathBuf, written: io::Result<Written>, at: Point) {
        // Taken before the call, so `done` may start another job.
        let done = self.markup_done.borrow_mut().take();
        let Written {
            output,
            fingerprint,
        } = match written {
            Ok(written) => written,
            Err(e) => {
                warn!(
                    "cannot save the marked-up picture next to {}: {e}",
                    original.display()
                );
                if let Some(done) = done {
                    done(None);
                }
                return;
            }
        };
        info!("markup: saved {}", output.display());
        if let Some(done) = done {
            done(Some(&output));
        }
        let Some(fingerprint) = fingerprint else {
            // Saved, but Undo could not tell the file is still vento's.
            warn!("markup: no Undo for {}", output.display());
            self.toast
                .notify(result_notice(ActionId::Markup, saved_text()), at);
            return;
        };
        let dest = output.parent().map(Path::to_path_buf).unwrap_or_default();
        let record = CopyRecord {
            dest,
            copies: vec![(original, output, fingerprint)],
        };
        self.record_undo(LastOp::Markup(record), saved_text(), at);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::rc::Rc;

    use vento_core::destinations::RecentDestinations;
    use vento_core::markup::Picture;
    use vento_core::markup::save::encode_png;
    use vento_core::news::Tone;
    use vento_core::settings::Settings;
    use vento_platform::{Platform, StubPlatform};

    use super::super::archive::archive_undo_toast_text;
    use super::super::{Last, UndoKind, check_copies, undoes_outputs};
    use super::*;
    use crate::archive_ui::{PasswordView, ProgressView};
    use crate::notice::{ButtonLabel, JobNotice, Notice, NoticeSink};
    use crate::toast::Toaster;

    /// A sink that takes every notice and keeps its tone, text and whether
    /// it has an Undo.
    #[derive(Default)]
    struct Taken(RefCell<Vec<(Tone, String, bool)>>);

    impl NoticeSink for Taken {
        fn notice(&self, n: Notice) -> Result<(), Notice> {
            let undo = n
                .button
                .as_ref()
                .is_some_and(|b| b.label == ButtonLabel::Undo);
            self.0.borrow_mut().push((n.tone, n.text, undo));
            Ok(())
        }

        fn job_started(&self, _job: JobNotice) -> bool {
            true
        }

        fn job_ended(&self, _id: u64) {}
    }

    /// An executor whose notices go to the returned sink. Keep the sink:
    /// the toaster holds it weakly, and without it notices become toasts.
    fn executor() -> (Rc<Executor>, Rc<Taken>) {
        let platform: Rc<dyn Platform> = Rc::new(StubPlatform);
        let toaster = Toaster::new(platform.clone());
        let taken = Rc::new(Taken::default());
        let sink: Rc<dyn NoticeSink> = taken.clone();
        toaster.set_sink(Rc::downgrade(&sink));
        let executor = Executor::new(
            platform.clone(),
            Rc::new(RefCell::new(Settings::default())),
            toaster,
            Rc::new(RefCell::new(RecentDestinations::default())),
            ProgressView::new(platform.clone()),
            PasswordView::new(platform),
        );
        (executor, taken)
    }

    /// What the window's `done` heard: `None` until it is called.
    type Heard = Rc<RefCell<Option<Option<PathBuf>>>>;

    /// Hands `executor` a `done` for the next save and returns what it hears.
    fn listen(executor: &Executor) -> Heard {
        let heard: Heard = Rc::default();
        let h = heard.clone();
        *executor.markup_done.borrow_mut() = Some(Box::new(move |output| {
            *h.borrow_mut() = Some(output.map(Path::to_path_buf));
        }));
        heard
    }

    const AT: Point = Point { x: 0.0, y: 0.0 };

    fn png() -> Vec<u8> {
        encode_png(&Picture {
            width: 2,
            height: 2,
            rgba: vec![200; 16],
        })
    }

    /// A folder holding `shot.jpg`, and that file.
    fn folder() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("shot.jpg");
        fs::write(&original, b"original bytes").unwrap();
        (dir, original)
    }

    /// The names in `dir`, hidden ones included, sorted.
    fn listing(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Saves `png()` next to `original` the way the worker and then the main
    /// thread do; returns the output the window heard of.
    fn save(executor: &Executor, original: &Path) -> Option<PathBuf> {
        let heard = listen(executor);
        let written = markup_work(original, &png());
        executor.markup_finished(original.to_path_buf(), written, AT);
        heard
            .borrow_mut()
            .take()
            .expect("the window hears how it ended")
    }

    /// The copy record Undo would undo now.
    fn last_record(executor: &Executor) -> CopyRecord {
        match executor.last.borrow_mut().take() {
            Some(Last {
                op: LastOp::Markup(record),
                ..
            }) => record,
            _ => panic!("a Markup save to undo"),
        }
    }

    #[test]
    fn save_next_to_writes_new_file() {
        let (dir, original) = folder();
        let (executor, taken) = executor();
        let output = save(&executor, &original).expect("a new file");
        assert_eq!(output, dir.path().join("shot (edited).png"));
        assert_eq!(fs::read(&output).unwrap(), png());
        assert_eq!(fs::read(&original).unwrap(), b"original bytes");
        assert_eq!(listing(dir.path()), ["shot (edited).png", "shot.jpg"]);
        assert_eq!(executor.has_undo(), Some(UndoKind::Markup));
        assert_eq!(
            *taken.0.borrow(),
            [(Tone::Done, "Saved next to the original".to_owned(), true)]
        );
        // A second save is a copy of its own.
        let second = save(&executor, &original).expect("a new file");
        assert_eq!(second, dir.path().join("shot (edited) (2).png"));
        assert_eq!(fs::read(&original).unwrap(), b"original bytes");
    }

    #[test]
    fn undo_removes_the_copy() {
        let (dir, original) = folder();
        let (executor, _taken) = executor();
        let output = save(&executor, &original).unwrap();
        let record = last_record(&executor);
        assert!(undoes_outputs(UndoKind::Markup));
        let checked = check_copies(&record);
        assert_eq!(checked.to_trash, std::slice::from_ref(&output));
        // The Trash, standing in: the main thread trashes what was found.
        for copy in &checked.to_trash {
            fs::remove_file(copy).unwrap();
        }
        let mut outcome = checked.outcome;
        outcome.trashed = checked.to_trash.len();
        assert_eq!(
            archive_undo_toast_text(&outcome, &checked.to_trash),
            "Moved shot (edited).png to the Trash"
        );
        assert_eq!(listing(dir.path()), ["shot.jpg"]);
        assert_eq!(fs::read(&original).unwrap(), b"original bytes");
    }

    #[test]
    fn undo_keeps_a_changed_copy() {
        let (dir, original) = folder();
        let (executor, _taken) = executor();
        let output = save(&executor, &original).unwrap();
        let record = last_record(&executor);
        fs::write(&output, b"drawn on since, in another app").unwrap();
        let checked = check_copies(&record);
        assert!(checked.to_trash.is_empty());
        assert_eq!(checked.outcome.kept_changed, std::slice::from_ref(&output));
        assert_eq!(
            archive_undo_toast_text(&checked.outcome, &[]),
            "Kept shot (edited).png: changed since it was made"
        );
        assert_eq!(listing(dir.path()), ["shot (edited).png", "shot.jpg"]);
        assert_eq!(
            fs::read(&output).unwrap(),
            b"drawn on since, in another app"
        );
    }

    #[test]
    fn saved_without_fingerprint_closes_without_undo() {
        let (dir, original) = folder();
        let (executor, taken) = executor();
        let heard = listen(&executor);
        let output = dir.path().join("shot (edited).png");
        fs::write(&output, png()).unwrap();
        let written = Ok(Written {
            output: output.clone(),
            fingerprint: None,
        });
        executor.markup_finished(original, written, AT);
        // The window hears it was saved (and closes), never "can't save".
        assert_eq!(*heard.borrow(), Some(Some(output)));
        assert_eq!(executor.has_undo(), None);
        assert_eq!(
            *taken.0.borrow(),
            [(Tone::Done, "Saved next to the original".to_owned(), false)]
        );
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_folder_keeps_window() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, original) = folder();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        // Root ignores the mode: nothing to test then.
        let probe = dir.path().join("probe");
        if fs::write(&probe, b"").is_ok() {
            fs::remove_file(&probe).unwrap();
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let (executor, taken) = executor();
        let heard = save(&executor, &original);
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        // The window hears nothing was written (it stays open and says so).
        assert_eq!(heard, None);
        assert_eq!(listing(dir.path()), ["shot.jpg"]);
        assert_eq!(fs::read(&original).unwrap(), b"original bytes");
        assert_eq!(executor.has_undo(), None);
        assert!(
            taken.0.borrow().is_empty(),
            "the window says it, not a toast"
        );
    }
}
