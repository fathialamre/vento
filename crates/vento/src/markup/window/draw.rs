//! The picture's pointer: drawing a shape (previewed until the button goes
//! up), selecting and moving shapes and their handles, the crop rectangle,
//! and typing a text label.

use std::time::Duration;

use slint::{Color, Timer};
use vento_core::markup::shape::{Handle, Rect, ShapeKind};
use vento_core::markup::tool::Tool;

use super::super::logic::{
    CropGrab, DRAW_START, HIT_SLACK, crop_dragged, crop_grab, crop_of, draft_look, draft_path,
    drawn_kind, hit, own_step, shows,
};
use super::{Drag, MIN_CROP, MarkupView};

impl MarkupView {
    /// The left button went down at `p` (points in the picture area).
    pub(super) fn pointer_down(&self, p: (f32, f32)) {
        if self.held() || self.closed.get() {
            return;
        }
        // A drag whose release never came (the window lost the pointer)
        // ends here, so this press starts an edit of its own.
        self.end_drag();
        // The eyedropper takes the press: it starts no shape.
        if self.window.get_eyedropper() {
            self.eyedrop(p);
            return;
        }
        let Some(at) = self.picture_point(p) else {
            return;
        };
        // A click outside the text being typed ends it, and nothing else.
        if self.editing.get().is_some() {
            self.commit_text();
            return;
        }
        let tool = self.tool.get();
        match tool {
            Tool::Select => {
                let tol = HIT_SLACK / self.fit.get().display;
                let size = |t: &str| self.text_size(t);
                let found = hit(self.doc.borrow().shapes(), at, tol, self.unit, &size);
                self.selected.set(found.map(|(id, _)| id));
                if let Some((id, handle)) = found {
                    self.doc.borrow_mut().begin_gesture();
                    *self.drag.borrow_mut() = match handle {
                        Handle::Move => Drag::Move { id, last: at },
                        handle => Drag::Handle { id, handle },
                    };
                }
                self.overlays();
            }
            Tool::Crop => {
                let reach = HIT_SLACK * 1.5 / self.fit.get().display;
                let draft = self.crop_draft.get();
                let at = (
                    at.0.clamp(0.0, self.size.0 as f32),
                    at.1.clamp(0.0, self.size.1 as f32),
                );
                let grab = match crop_grab(draft, at, reach) {
                    // Over the whole picture (no crop yet) a drag draws one.
                    CropGrab::Move(_) if draft.is_some_and(|r| self.covers_picture(r)) => {
                        CropGrab::New(at)
                    }
                    grab => grab,
                };
                *self.drag.borrow_mut() = Drag::Crop { grab, moved: false };
            }
            Tool::Step => {
                if self.on_picture(at) {
                    let style = self.style.get();
                    own_step(&mut self.doc.borrow_mut(), |doc| {
                        doc.add(ShapeKind::Step { at }, style)
                    });
                    self.changed();
                }
            }
            Tool::Text => {
                if self.on_picture(at) {
                    self.start_text(at);
                }
            }
            Tool::Brush | Tool::Arrow | Tool::Box | Tool::Circle | Tool::Line | Tool::Blur => {
                // A shape starts on the picture, as Step and Text do.
                if !self.on_picture(at) {
                    return;
                }
                self.selected.set(None);
                *self.drag.borrow_mut() = Drag::Draw {
                    start: at,
                    pressed: p,
                    points: vec![at],
                    shape: None,
                };
                self.overlays();
            }
        }
    }

    /// The pointer moved to `p` with the left button down.
    pub(super) fn pointer_move(&self, p: (f32, f32), shift: bool) {
        let Some(at) = self.picture_point(p) else {
            return;
        };
        let mut drag = self.drag.borrow_mut();
        match &mut *drag {
            Drag::Idle => {}
            Drag::Draw {
                start,
                pressed,
                points,
                shape,
            } => {
                if shape.is_none() && (p.0 - pressed.0).hypot(p.1 - pressed.1) < DRAW_START {
                    return;
                }
                points.push(at);
                *shape = drawn_kind(self.tool.get(), self.brush.get(), *start, at, points, shift);
                let draft = shape.clone();
                drop(drag);
                self.show_draft(draft.as_ref());
            }
            Drag::Move { id, last } => {
                let (dx, dy) = (at.0 - last.0, at.1 - last.1);
                *last = at;
                self.doc.borrow_mut().move_by(*id, dx, dy);
                drop(drag);
                self.request_redraw();
            }
            Drag::Handle { id, handle } => {
                *handle = self.doc.borrow_mut().drag_handle(*id, *handle, at);
                drop(drag);
                self.request_redraw();
            }
            Drag::Crop { grab, moved } => {
                let bounds = (self.size.0 as f32, self.size.1 as f32);
                let clamped = (at.0.clamp(0.0, bounds.0), at.1.clamp(0.0, bounds.1));
                let (rect, next) = crop_dragged(self.crop_draft.get(), *grab, clamped, bounds);
                *grab = next;
                *moved = true;
                self.crop_draft.set(Some(rect));
                drop(drag);
                self.overlays();
            }
        }
    }

    /// Draws the document as it is now, keeping the fit, on the next turn
    /// of the event loop: the moves of a drag that arrive together are
    /// drawn once.
    fn request_redraw(&self) {
        if self.redraw_pending.replace(true) {
            return;
        }
        let this = self.this.clone();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(view) = this.upgrade()
                && view.redraw_pending.replace(false)
                && !view.closed.get()
            {
                view.with_shown(|shown| view.draw(shown));
            }
        });
    }

    /// Previews the shape being drawn over the picture (none hides it).
    /// Drawing the whole picture again takes longer than a frame on a large
    /// screenshot, so until the button goes up only this outline moves.
    fn show_draft(&self, shape: Option<&ShapeKind>) {
        let w = &self.window;
        let Some(shape) = shape else {
            w.set_draft_path("".into());
            return;
        };
        let style = self.style.get();
        let width = style.width_px(self.unit);
        let (line, alpha, round) = draft_look(shape, width, self.unit);
        let map = |p: (f32, f32)| self.area_point(p);
        w.set_draft_path(draft_path(shape, width, self.unit, &map).into());
        w.set_draft_width(line * self.fit.get().display);
        let opacity = f32::from(style.opacity) / 100.0 * alpha;
        let c = style.color;
        w.set_draft_color(Color::from_argb_u8(
            (opacity * 255.0).round() as u8,
            c.r,
            c.g,
            c.b,
        ));
        w.set_draft_round(round);
        w.set_draft_blur(matches!(shape, ShapeKind::Blur { .. }));
    }

    /// The left button went up: the drag ends as one edit.
    pub(super) fn pointer_up(&self) {
        let drag = std::mem::replace(&mut *self.drag.borrow_mut(), Drag::Idle);
        match drag {
            Drag::Idle => return,
            Drag::Crop { moved, .. } => {
                // A crop too small to see is a slip: back to the last one.
                let display = self.fit.get().display;
                let tiny = self
                    .crop_draft
                    .get()
                    .is_some_and(|r| r.w * display < MIN_CROP || r.h * display < MIN_CROP);
                if moved && tiny {
                    self.crop_draft.set(self.full_or(self.doc.borrow().crop()));
                }
                self.overlays();
                return;
            }
            Drag::Draw { shape, .. } => {
                self.show_draft(None);
                // One too small to see is a slip, not an edit.
                if let Some(shape) = shape.filter(shows) {
                    let style = self.style.get();
                    own_step(&mut self.doc.borrow_mut(), |doc| doc.add(shape, style));
                    self.changed();
                }
                return;
            }
            Drag::Move { .. } | Drag::Handle { .. } => {
                self.doc.borrow_mut().end_gesture();
                // The last move, drawn now rather than on the next turn.
                self.redraw_pending.set(false);
                self.with_shown(|shown| self.draw(shown));
            }
        }
        self.refresh_meta();
    }

    /// Ends a drag under way where it is (before undo, a tool change or
    /// closing).
    pub(super) fn end_drag(&self) {
        if *self.drag.borrow() != Drag::Idle {
            self.pointer_up();
        }
    }

    /// Starts typing a text label at `at` (picture pixels).
    fn start_text(&self, at: (f32, f32)) {
        self.selected.set(None);
        self.editing.set(Some(at));
        self.window.set_edit_value("".into());
        self.place_editor();
        self.window.set_editing(true);
        self.overlays();
    }

    /// Ends the text being typed: its words become a label (an edit); with
    /// no words, nothing is added.
    pub(super) fn commit_text(&self) {
        let Some(at) = self.editing.take() else {
            return;
        };
        let text = self.window.get_edit_value().to_string();
        self.window.set_editing(false);
        self.window.set_edit_value("".into());
        if text.trim().is_empty() {
            self.overlays();
            return;
        }
        let style = self.style.get();
        own_step(&mut self.doc.borrow_mut(), |doc| {
            doc.add(ShapeKind::Text { at, text }, style)
        });
        self.changed();
    }

    /// The whole picture as a crop rectangle when `crop` is none, so the
    /// Crop tool always has corners to drag.
    pub(super) fn full_or(&self, crop: Option<Rect>) -> Option<Rect> {
        Some(crop.unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            w: self.size.0 as f32,
            h: self.size.1 as f32,
        }))
    }

    /// Whether `r` (picture pixels) holds the whole picture, to within half
    /// a pixel.
    fn covers_picture(&self, r: Rect) -> bool {
        crop_of(r, self.size).is_none()
    }

    /// The Crop tool's rectangle becomes the crop (an edit, when it changed
    /// it). The whole picture is no crop.
    pub(super) fn apply_crop(&self) {
        let Some(draft) = self.crop_draft.take() else {
            return;
        };
        let crop = crop_of(draft, self.size);
        let mut doc = self.doc.borrow_mut();
        if crop != doc.crop() {
            own_step(&mut doc, |doc| doc.set_crop(crop));
        }
    }
}
