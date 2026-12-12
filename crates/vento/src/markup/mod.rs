//! The Markup action: a picture dropped on the wheel's Markup cell opens in
//! a window of its own, where shapes, text, steps and blurs are drawn over
//! it, with undo, crop and selection. One picture per window; several
//! windows may be open at once.
//!
//! Opening decodes the picture on a short-lived worker thread (no file is
//! read on the main thread), then the window opens, or a toast at the drop
//! point says why it could not. The controller keeps the open views and
//! drops each one, with its window and pictures, on the next turn of the
//! event loop after its window has closed.
//!
//! A window saves to the Pocket or as a new file next to the original (its
//! Save menu); a save's result finds its window again here, by id.

mod logic;
mod wheel_img;
mod window;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use log::{debug, warn};
use slint::Timer;
use vento_core::actions::ActionId;
use vento_core::geometry::Point;
use vento_core::markup::{MAX_PIXELS, Picture};
use vento_platform::{DecodeError, Platform, decode_image};

use crate::exec::{Executor, action_error_notice, error_notice};
use crate::notice::Notice;
use crate::pocket::PocketController;
use crate::settings_hub::SettingsHub;
use crate::toast::Toaster;
use logic::{decode_error_text, one_picture_toast_text, pick_picture, picture_count};
use window::{Answered, MarkupView, ViewCtx};

thread_local! {
    /// The controller, for pictures decoded on the opening thread and for
    /// quitting. Set by [`MarkupController::new`] on the main thread.
    static MAIN_MARKUP: RefCell<Weak<MarkupController>> = const { RefCell::new(Weak::new()) };
}

/// The controller, if one was made on this (the main) thread: quitting asks
/// its windows about their edits.
pub fn running() -> Option<Rc<MarkupController>> {
    MAIN_MARKUP.with(|slot| slot.borrow().upgrade())
}

/// Opens Markup windows and keeps them while they are open.
pub struct MarkupController {
    platform: Rc<dyn Platform>,
    toaster: Rc<Toaster>,
    executor: Rc<Executor>,
    settings: Rc<SettingsHub>,
    pocket: Rc<PocketController>,
    /// The open windows, in the order they opened.
    views: RefCell<Vec<Rc<MarkupView>>>,
    /// Whether another vento window is open (it keeps the focus when the
    /// last Markup window closes).
    other_window_open: RefCell<Option<Box<dyn Fn() -> bool>>>,
    this: Weak<Self>,
}

impl MarkupController {
    /// No windows yet.
    pub fn new(
        platform: Rc<dyn Platform>,
        toaster: Rc<Toaster>,
        executor: Rc<Executor>,
        settings: Rc<SettingsHub>,
        pocket: Rc<PocketController>,
    ) -> Rc<Self> {
        let controller = Rc::new_cyclic(|this| Self {
            platform,
            toaster,
            executor,
            settings,
            pocket,
            views: RefCell::new(Vec::new()),
            other_window_open: RefCell::new(None),
            this: this.clone(),
        });
        MAIN_MARKUP.with(|slot| *slot.borrow_mut() = Rc::downgrade(&controller));
        controller
    }

    /// Tells the controller how to ask whether another vento window is
    /// open.
    pub fn set_other_window_open(&self, f: Box<dyn Fn() -> bool>) {
        *self.other_window_open.borrow_mut() = Some(f);
    }

    /// Opens the first picture among `paths`, dropped at `at` (global
    /// logical points). With more than one picture a toast says only one
    /// opens.
    pub fn open(&self, paths: Vec<PathBuf>, at: Point) {
        if let Some(text) = one_picture_toast_text(picture_count(&paths)) {
            self.toaster
                .notify(Notice::info(text).with_icon(ActionId::Markup), at);
        }
        if let Some(path) = pick_picture(&paths) {
            self.open_one(path.clone(), at);
        }
    }

    /// Opens a window on the picture at `path`, from a drop or a click at
    /// `at`. The picture is decoded on a worker thread; the window opens
    /// when it has been, or a toast says why it could not.
    pub fn open_one(&self, path: PathBuf, at: Point) {
        let spawned = std::thread::Builder::new()
            .name("vento-markup-open".into())
            .spawn(move || {
                let decoded = decode_image(&path, MAX_PIXELS).map(|image| Picture {
                    width: image.width,
                    height: image.height,
                    rgba: image.pixels,
                });
                let result = slint::invoke_from_event_loop(move || {
                    if let Some(controller) = running() {
                        controller.opened(path, decoded, at);
                    }
                });
                if let Err(e) = result {
                    warn!("cannot hand the decoded picture to Markup: {e}");
                }
            });
        if let Err(e) = spawned {
            warn!("cannot start opening the picture: {e}");
            self.toaster
                .notify(action_error_notice(ActionId::Markup, &e.to_string()), at);
        }
    }

    /// The picture decoded, on the main thread: a window for it, or a
    /// toast saying why there is none.
    fn opened(&self, path: PathBuf, decoded: Result<Picture, DecodeError>, at: Point) {
        let picture = match decoded {
            Ok(picture) => picture,
            Err(error) => {
                debug!("Markup cannot open {}: {error:?}", path.display());
                let notice = match decode_error_text(&error) {
                    Some(text) => error_notice(ActionId::Markup, text),
                    None => action_error_notice(ActionId::Markup, &error.to_string()),
                };
                self.toaster.notify(notice, at);
                return;
            }
        };
        let this = self.this.clone();
        let ctx = ViewCtx {
            platform: self.platform.clone(),
            settings: self.settings.clone(),
            executor: self.executor.clone(),
            pocket: self.pocket.clone(),
            toaster: self.toaster.clone(),
            closed: Rc::new(move |id| {
                if let Some(controller) = this.upgrade() {
                    controller.closed(id);
                }
            }),
        };
        let view = MarkupView::new(path, picture, at, ctx);
        if !view.is_closed() {
            self.views.borrow_mut().push(view);
        }
    }

    /// Drops view `id` once its window has closed: on the next turn of the
    /// event loop, never inside one of the window's own callbacks. When it
    /// was the last vento window, the focus goes back to the app that had
    /// it.
    fn closed(&self, id: u64) {
        let this = self.this.clone();
        Timer::single_shot(Duration::ZERO, move || {
            let Some(controller) = this.upgrade() else {
                return;
            };
            let gone = {
                let mut views = controller.views.borrow_mut();
                views
                    .iter()
                    .position(|view| view.id() == id)
                    .map(|i| views.remove(i))
            };
            // Dropped after the borrow ends: dropping runs Slint code.
            drop(gone);
            let other = controller
                .other_window_open
                .borrow()
                .as_ref()
                .is_some_and(|open| open());
            if !controller.has_windows() && !other {
                controller.platform.deactivate_app();
            }
        });
    }

    /// The open view `id`, if it is still open: a save's result finds its
    /// window here.
    fn view(&self, id: u64) -> Option<Rc<MarkupView>> {
        self.views
            .borrow()
            .iter()
            .find(|view| view.id() == id && !view.is_closed())
            .cloned()
    }

    /// Whether any Markup window is open.
    pub fn has_windows(&self) -> bool {
        self.views.borrow().iter().any(|view| !view.is_closed())
    }

    /// How many open windows have edits not saved.
    pub fn edited_windows(&self) -> usize {
        self.views
            .borrow()
            .iter()
            .filter(|view| !view.is_closed() && view.is_edited())
            .count()
    }

    /// Closes every window, in the order they opened, then calls `on_done`
    /// with whether quitting may go on. A window with edits comes forward
    /// with its question and the next one waits for the answer: Keep
    /// editing on any stops there with `on_done(false)`; once every window
    /// has closed, `on_done(true)`.
    pub fn close_all(&self, on_done: Answered) {
        let views: Vec<Rc<MarkupView>> = self
            .views
            .borrow()
            .iter()
            .filter(|view| !view.is_closed())
            .rev()
            .cloned()
            .collect();
        close_in_turn(views, on_done);
    }
}

/// Closes the last of `views` (asking about edits), then the rest the
/// same way, then tells `on_done`; stops at a Keep editing.
fn close_in_turn(mut views: Vec<Rc<MarkupView>>, on_done: Answered) {
    let Some(view) = views.pop() else {
        on_done(true);
        return;
    };
    view.close_asking(Box::new(move |closed| {
        if closed {
            close_in_turn(views, on_done);
        } else {
            on_done(false);
        }
    }));
}
