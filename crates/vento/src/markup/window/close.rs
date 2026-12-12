//! Closing a window: at once without edits, after the "Discard edits?"
//! question with them, and for quitting, with whoever waits for the answer.

use log::{debug, warn};
use slint::ComponentHandle;
use slint::winit_030::WinitWindowAccessor;

use super::{Answered, MarkupView};

impl MarkupView {
    /// Asks to close the window: every way of closing it (the red button,
    /// ⌘W, Escape with nothing selected) comes here. With edits it asks
    /// first; without, it closes at once.
    pub fn request_close(&self) {
        self.ask_close(None);
    }

    /// Like [`request_close`](Self::request_close), for quitting: tells
    /// `answered` `true` once the window has closed, or `false` on Keep
    /// editing.
    pub fn close_asking(&self, answered: Answered) {
        self.ask_close(Some(answered));
    }

    /// Closes at once without edits; with edits shows the question and
    /// brings the window forward. While a save runs, all this waits for it
    /// to end. An earlier waiter gives way to a new one (it hears `false`).
    fn ask_close(&self, answered: Option<Answered>) {
        if self.closed.get() {
            if let Some(answered) = answered {
                answered(true);
            }
            return;
        }
        if let Some(answered) = answered {
            let earlier = self.answer.borrow_mut().replace(answered);
            if let Some(earlier) = earlier {
                earlier(false);
            }
        }
        if self.saving.get() {
            // The save decides: it closes the window, or the question
            // comes once it has failed.
            self.close_pending.set(true);
            return;
        }
        self.end_drag();
        self.commit_text();
        if !self.is_edited() {
            self.close_now();
            return;
        }
        if !self.sheet.replace(true) {
            self.window.set_popup(0);
            self.window.set_sheet_open(true);
        }
        self.ctx.platform.activate_app();
        self.window.window().with_winit_window(|w| w.focus_window());
    }

    /// The question's Discard: closes without writing anything.
    pub(super) fn sheet_discard(&self) {
        if !self.sheet.replace(false) {
            return;
        }
        self.window.set_sheet_open(false);
        self.close_now();
    }

    /// The question's Keep editing (or Escape): the window stays open, and
    /// a quit waiting for it stops.
    pub(super) fn sheet_keep(&self) {
        if !self.sheet.replace(false) {
            return;
        }
        self.window.set_sheet_open(false);
        let answered = self.answer.borrow_mut().take();
        if let Some(answered) = answered {
            answered(false);
        }
    }

    /// Hides the window and tells the controller, which drops the view on
    /// the next turn of the event loop; whoever waits for the window to
    /// close is told.
    pub(super) fn close_now(&self) {
        if self.closed.replace(true) {
            return;
        }
        self.resize_timer.stop();
        if let Err(e) = self.window.hide() {
            warn!("cannot hide the Markup window: {e}");
        }
        (self.ctx.closed)(self.id);
        debug!("Markup window {} closed", self.id);
        let answered = self.answer.borrow_mut().take();
        if let Some(answered) = answered {
            answered(true);
        }
    }
}
