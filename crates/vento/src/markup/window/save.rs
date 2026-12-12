//! The Save menu's three choices (spec 3.8): Add to Pocket, Save next to the
//! original and Discard edits.
//!
//! Both saves flatten the picture on a worker thread of their own (the
//! picture and a copy of the document go to it; the label font is read
//! there again), so the window never stalls on a large picture. While a
//! save runs nothing edits the picture, the Save button is off and the
//! footer says "Saving…"; closing the window waits for the save. A picture
//! that cannot be flattened is written nowhere and added to nothing: a
//! toast says why and the window stays open with its edits. A copy that
//! cannot be written next to the original leaves the window open too, with
//! the Save menu saying so and offering Add to Pocket. The original is
//! never written to.

use std::cell::RefCell;
use std::path::Path;
use std::time::Instant;

use log::{debug, warn};
use slint::ComponentHandle;
use vento_core::actions::ActionId;
use vento_core::geometry::Point;
use vento_core::i18n::{fill, tr};
use vento_core::markup::Picture;
use vento_core::markup::doc::Document;
use vento_core::markup::render::{ExportError, Renderer};
use vento_core::markup::save::encode_png;
use vento_core::markup::text::TextFont;
use vento_core::markup::tool::Tool;
use vento_core::screenshots::OwnWrites;

use super::{LABEL_FONT, MarkupView};
use crate::exec::{MarkupDone, error_notice};
use crate::pocket::POCKET_CONFIRM;

/// Where a save puts the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SaveTo {
    /// Into the Pocket, as a PNG it keeps.
    Pocket,
    /// As a new PNG beside the original.
    NextTo,
}

/// What follows a flattening, on the main thread.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum AfterExport {
    /// Add these PNG bytes to the Pocket.
    Pocket(Vec<u8>),
    /// Write these PNG bytes next to the original.
    NextTo(Vec<u8>),
    /// Nothing to write: the toast says this.
    Refuse(String),
}

/// The finished picture of `doc` over `picture` as PNG bytes: crop, shapes
/// and background, at full size. A panic in the drawing is a failure like
/// any other.
pub(super) fn export_png(picture: Picture, doc: &Document) -> Result<Vec<u8>, ExportError> {
    let flatten = || {
        let font = TextFont::new(LABEL_FONT);
        let exported = Renderer::new(picture).export(doc, font.as_ref())?;
        Ok(encode_png(&exported))
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(flatten))
        .unwrap_or(Err(ExportError::Render))
}

/// What a save to `to` does with `exported`: bytes only when the picture
/// was flattened, so a failed export can write nothing and add nothing.
pub(super) fn after_export(to: SaveTo, exported: Result<Vec<u8>, ExportError>) -> AfterExport {
    match (exported, to) {
        (Ok(png), SaveTo::Pocket) => AfterExport::Pocket(png),
        (Ok(png), SaveTo::NextTo) => AfterExport::NextTo(png),
        (Err(error), _) => AfterExport::Refuse(export_error_text(&error)),
    }
}

/// How a save ends for the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SaveEnd {
    /// The picture is in the Pocket or next to the original: the window
    /// closes.
    Close,
    /// It is nowhere: the window stays open with its edits.
    Stay,
}

/// How a save ends once the Pocket or the folder has `stored` the picture,
/// or not: only a stored picture lets the edits go.
pub(super) fn save_end(stored: bool) -> SaveEnd {
    if stored {
        SaveEnd::Close
    } else {
        SaveEnd::Stay
    }
}

/// Toast text for a picture that could not be flattened.
fn export_error_text(error: &ExportError) -> String {
    match error {
        ExportError::TooLarge { .. } => tr("This picture is too large to save"),
        ExportError::Render => tr("Couldn't save the picture"),
    }
}

/// The name of the folder holding `original`, as the Save menu shows it.
fn folder_name(original: &Path) -> String {
    let folder = original.parent().unwrap_or(Path::new(""));
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// The second line of the menu's Save next to the original.
pub(super) fn next_to_detail(original: &Path) -> String {
    fill(
        &tr("A new copy in {folder}; the original stays as it is"),
        &[("folder", &folder_name(original))],
    )
}

/// Records `output`, just written, as vento's own (so the screenshot
/// watcher raises no card for it), by its path as written and by its
/// canonical form when that differs (a folder reached through a link).
fn mark_own(own: &RefCell<OwnWrites>, output: &Path) {
    let now = Instant::now();
    let mut own = own.borrow_mut();
    own.mark(output.to_path_buf(), now);
    if let Ok(real) = output.canonicalize()
        && real != output
    {
        own.mark(real, now);
    }
}

impl MarkupView {
    /// Whether the closing question or a save holds the window: nothing
    /// edits the picture then.
    pub(super) fn held(&self) -> bool {
        self.sheet.get() || self.saving.get()
    }

    /// Connects the Save menu's choices.
    pub(super) fn connect_save(&self) {
        let window = &self.window;
        let this = self.this.clone();
        window.on_save_pocket(move || {
            if let Some(view) = this.upgrade() {
                view.save(SaveTo::Pocket);
            }
        });
        let this = self.this.clone();
        window.on_save_next(move || {
            if let Some(view) = this.upgrade() {
                view.save(SaveTo::NextTo);
            }
        });
        let this = self.this.clone();
        window.on_save_discard(move || {
            if let Some(view) = this.upgrade() {
                view.discard_edits();
            }
        });
    }

    /// The window's centre in global logical points, where its toasts go.
    fn centre(&self) -> Point {
        let window = self.window.window();
        let scale = window.scale_factor();
        let position = window.position().to_logical(scale);
        let size = window.size().to_logical(scale);
        Point {
            x: f64::from(position.x + size.width / 2.0),
            y: f64::from(position.y + size.height / 2.0),
        }
    }

    /// Starts a save to `to`: the text being typed and a crop under way are
    /// applied first, then the picture is flattened on a worker thread.
    fn save(&self, to: SaveTo) {
        if self.held() || self.closed.get() {
            return;
        }
        self.commit_text();
        self.end_drag();
        if self.tool.get() == Tool::Crop {
            self.leave_crop(false);
        }
        self.window.set_popup(0);
        self.window.set_save_error("".into());
        self.save_error_unseen.set(false);
        let picture = self.renderer.borrow().picture().clone();
        let doc = self.doc.borrow().clone();
        let id = self.id;
        let spawned = std::thread::Builder::new()
            .name("vento-markup-save".into())
            .spawn(move || {
                let next = after_export(to, export_png(picture, &doc));
                let delivered = slint::invoke_from_event_loop(move || {
                    // A window closed meanwhile hears nothing.
                    if let Some(view) = crate::markup::running().and_then(|c| c.view(id)) {
                        view.exported(next);
                    }
                });
                if let Err(e) = delivered {
                    warn!("cannot hand the saved picture to Markup: {e}");
                }
            });
        match spawned {
            Ok(_) => {
                self.saving.set(true);
                self.window.set_saving(true);
                debug!("Markup window {} saves to {to:?}", self.id);
            }
            Err(e) => {
                warn!("cannot start saving the picture: {e}");
                let text = export_error_text(&ExportError::Render);
                self.ctx
                    .toaster
                    .notify(error_notice(ActionId::Markup, text), self.centre());
            }
        }
    }

    /// The picture was flattened (or could not be), on the main thread.
    fn exported(&self, next: AfterExport) {
        if self.closed.get() {
            return;
        }
        match next {
            AfterExport::Refuse(text) => {
                self.ctx
                    .toaster
                    .notify(error_notice(ActionId::Markup, text), self.centre());
                self.save_ended();
            }
            AfterExport::Pocket(png) => {
                // A Pocket that could not store it has toasted why.
                match save_end(self.ctx.pocket.add_png(png, POCKET_CONFIRM)) {
                    SaveEnd::Close => self.close_now(),
                    SaveEnd::Stay => self.save_ended(),
                }
            }
            AfterExport::NextTo(png) => {
                let own = self.ctx.pocket.own_writes();
                let this = self.this.clone();
                let done: MarkupDone = Box::new(move |output| {
                    if let Some(output) = output {
                        mark_own(&own, output);
                    }
                    if let Some(view) = this.upgrade() {
                        view.written(output.is_some());
                    }
                });
                let started =
                    self.ctx
                        .executor
                        .markup_job(self.path.clone(), png, self.centre(), done);
                if !started {
                    self.save_ended();
                }
            }
        }
    }

    /// The copy next to the original was written (`ok`) or not. Written,
    /// the window closes (the executor toasts it with Undo); not, it stays
    /// open with its edits and the Save menu says so, offering the Pocket.
    fn written(&self, ok: bool) {
        if self.closed.get() {
            return;
        }
        if save_end(ok) == SaveEnd::Close {
            self.close_now();
            return;
        }
        self.window
            .set_save_error(tr("Can't save in this folder").into());
        if self.close_pending.get() {
            // The closing question comes first; the Save menu says it the
            // next time it opens.
            self.save_error_unseen.set(true);
        } else {
            self.window.set_popup(3);
        }
        self.save_ended();
    }

    /// The save is over and the window stays: it can be edited again, and
    /// a close asked for meanwhile goes on (with its question).
    fn save_ended(&self) {
        self.saving.set(false);
        self.window.set_saving(false);
        if self.close_pending.replace(false) {
            self.request_close();
        }
    }

    /// Discard edits: closes the window without a question; nothing is
    /// written.
    fn discard_edits(&self) {
        if self.held() {
            return;
        }
        self.close_now();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use vento_core::markup::color::Rgba;
    use vento_core::markup::shape::{ShapeKind, Style};

    fn picture() -> Picture {
        Picture {
            width: 4,
            height: 3,
            rgba: vec![90; 4 * 3 * 4],
        }
    }

    #[test]
    fn a_flattened_picture_goes_where_it_was_sent() {
        let png = export_png(picture(), &Document::new(4, 3)).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert_eq!(
            after_export(SaveTo::Pocket, Ok(png.clone())),
            AfterExport::Pocket(png.clone())
        );
        assert_eq!(
            after_export(SaveTo::NextTo, Ok(png.clone())),
            AfterExport::NextTo(png)
        );
    }

    #[test]
    fn export_error_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("shot.png");
        fs::write(&original, b"original bytes").unwrap();
        // Bytes that do not match the size: the picture cannot be drawn.
        let broken = Picture {
            width: 4,
            height: 3,
            rgba: vec![0; 5],
        };
        let mut doc = Document::new(4, 3);
        let style = Style {
            color: Rgba::from_hex("#ff0000").unwrap(),
            opacity: 100,
            width_ix: 1,
        };
        doc.add(
            ShapeKind::Line {
                from: (0.0, 0.0),
                to: (3.0, 2.0),
            },
            style,
        );
        let exported = export_png(broken, &doc);
        assert_eq!(exported, Err(ExportError::Render));
        for to in [SaveTo::Pocket, SaveTo::NextTo] {
            // Only bytes are ever added or written, and there are none.
            assert_eq!(
                after_export(to, Err(ExportError::Render)),
                AfterExport::Refuse("Couldn't save the picture".into())
            );
        }
        assert_eq!(
            after_export(
                SaveTo::NextTo,
                Err(ExportError::TooLarge { pixels: 1 << 40 })
            ),
            AfterExport::Refuse("This picture is too large to save".into())
        );
        let names: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(names.len(), 1);
        assert_eq!(fs::read(&original).unwrap(), b"original bytes");
    }

    #[test]
    fn only_a_stored_picture_closes_the_window() {
        // The Pocket stored it (or held it already), or the copy was written.
        assert_eq!(save_end(true), SaveEnd::Close);
        // The Pocket could not store it, or the folder refused the copy:
        // the window keeps its edits.
        assert_eq!(save_end(false), SaveEnd::Stay);
    }

    #[test]
    fn the_menu_names_the_originals_folder() {
        assert_eq!(
            next_to_detail(Path::new("/Users/me/Desktop/shot.png")),
            "A new copy in Desktop; the original stays as it is"
        );
        assert_eq!(folder_name(Path::new("/shot.png")), "/");
    }

    #[test]
    fn own_writes_hold_the_path_and_its_real_form() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("shot (edited).png");
        fs::write(&output, b"png").unwrap();
        let own = RefCell::new(OwnWrites::new());
        mark_own(&own, &output);
        let now = Instant::now();
        assert!(own.borrow().contains(&output, now));
        let real = output.canonicalize().unwrap();
        assert!(own.borrow().contains(&real, now));
    }
}
