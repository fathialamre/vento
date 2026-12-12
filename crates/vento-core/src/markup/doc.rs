//! The document: the shapes on a picture, the crop, the background, and
//! undo history.

use super::background::Background;
use super::shape::{Handle, Rect, Shape, ShapeKind, Style};
use super::units::unit_px;

/// What undo restores: the shapes, the crop and the background at one
/// moment.
#[derive(Debug, Clone, PartialEq)]
struct Snapshot {
    /// All shapes, in draw order.
    shapes: Vec<Shape>,
    /// The crop rectangle, if any.
    crop: Option<Rect>,
    /// The background behind the picture, if any.
    background: Option<Background>,
}

/// The editable state of one markup session.
#[derive(Debug, Clone)]
pub struct Document {
    /// Picture width in pixels.
    width: u32,
    /// Picture height in pixels.
    height: u32,
    /// Current shapes, in draw order.
    shapes: Vec<Shape>,
    /// Current crop, clamped to the picture.
    crop: Option<Rect>,
    /// Current background, if any.
    background: Option<Background>,
    /// Every state since the start; `history[cursor]` equals the current one.
    history: Vec<Snapshot>,
    /// Index of the current state in `history`.
    cursor: usize,
    /// The id the next added shape gets.
    next_id: u64,
    /// Whether a gesture is open.
    gesture: bool,
    /// Whether the open gesture already has its snapshot.
    gesture_pushed: bool,
}

impl Document {
    /// An empty document for a picture of the given size.
    pub fn new(picture_w: u32, picture_h: u32) -> Document {
        Document {
            width: picture_w,
            height: picture_h,
            shapes: Vec::new(),
            crop: None,
            background: None,
            history: vec![Snapshot {
                shapes: Vec::new(),
                crop: None,
                background: None,
            }],
            cursor: 0,
            next_id: 1,
            gesture: false,
            gesture_pushed: false,
        }
    }

    /// Picture pixels in one reference unit.
    fn unit(&self) -> f32 {
        unit_px(self.width.max(self.height))
    }

    /// The current state as a snapshot.
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            shapes: self.shapes.clone(),
            crop: self.crop,
            background: self.background,
        }
    }

    /// Records the current state as an edit. Outside a gesture that is a new
    /// step (dropping any redo tail); inside one, the first change makes the
    /// step and later ones replace it. A state equal to the previous one is
    /// not an edit.
    fn commit(&mut self) {
        let snap = self.snapshot();
        if self.gesture && self.gesture_pushed {
            self.history[self.cursor] = snap;
            return;
        }
        if snap == self.history[self.cursor] {
            return;
        }
        self.history.truncate(self.cursor + 1);
        self.history.push(snap);
        self.cursor += 1;
        self.gesture_pushed = self.gesture;
    }

    /// Loads `history[cursor]` into the live state.
    fn restore(&mut self) {
        let snap = self.history[self.cursor].clone();
        self.shapes = snap.shapes;
        self.crop = snap.crop;
        self.background = snap.background;
    }

    /// Adds a shape on top and returns its id. The style is clamped to its
    /// allowed ranges and a rectangle is stored normalized.
    pub fn add(&mut self, kind: ShapeKind, style: Style) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut kind = kind;
        if let ShapeKind::Box { rect } | ShapeKind::Circle { rect } | ShapeKind::Blur { rect } =
            &mut kind
        {
            *rect = rect.normalized();
        }
        self.shapes.push(Shape {
            id,
            kind,
            style: style.clamped(),
        });
        self.commit();
        id
    }

    /// Removes a shape. Unknown ids do nothing.
    pub fn remove(&mut self, id: u64) {
        self.shapes.retain(|s| s.id != id);
        self.commit();
    }

    /// Moves a shape by `dx`, `dy` picture pixels.
    pub fn move_by(&mut self, id: u64, dx: f32, dy: f32) {
        let Some(shape) = self.shapes.iter_mut().find(|s| s.id == id) else {
            return;
        };
        let shift = |p: &mut (f32, f32)| {
            p.0 += dx;
            p.1 += dy;
        };
        match &mut shape.kind {
            ShapeKind::Stroke { points, .. } => points.iter_mut().for_each(shift),
            ShapeKind::Arrow { from, to } | ShapeKind::Line { from, to } => {
                shift(from);
                shift(to);
            }
            ShapeKind::Box { rect } | ShapeKind::Circle { rect } | ShapeKind::Blur { rect } => {
                rect.x += dx;
                rect.y += dy;
            }
            ShapeKind::Step { at } | ShapeKind::Text { at, .. } => shift(at),
        }
        self.commit();
    }

    /// Drags one handle of a shape to `to` and returns the handle to use for
    /// the next move of the same drag. `Start` and `End` set that end of a
    /// line or arrow. `Corner(i)` puts that corner of a box, circle or blur
    /// at `to` and keeps the opposite corner where it is; the stored
    /// rectangle stays normalized, so when the pointer crosses the opposite
    /// corner the dragged corner becomes a different one (dragging
    /// `Corner(0)` past the bottom-right returns `Corner(2)`) and callers
    /// pass the returned handle next time. Other handles come back
    /// unchanged. `Move`, unknown ids and handles the shape does not have do
    /// nothing; use [`Document::move_by`] to move a whole shape.
    pub fn drag_handle(&mut self, id: u64, handle: Handle, to: (f32, f32)) -> Handle {
        let Some(shape) = self.shapes.iter_mut().find(|s| s.id == id) else {
            return handle;
        };
        let mut moved = handle;
        match (&mut shape.kind, handle) {
            (ShapeKind::Arrow { from, .. } | ShapeKind::Line { from, .. }, Handle::Start) => {
                *from = to;
            }
            (ShapeKind::Arrow { to: end, .. } | ShapeKind::Line { to: end, .. }, Handle::End) => {
                *end = to;
            }
            (
                ShapeKind::Box { rect } | ShapeKind::Circle { rect } | ShapeKind::Blur { rect },
                Handle::Corner(i),
            ) if i < 4 => {
                let r = rect.normalized();
                let o = r.corner((i + 2) % 4);
                // Which side of the pinned corner the pointer is on. On a
                // tie the corner keeps the side it had.
                let left = match to.0.partial_cmp(&o.0) {
                    Some(std::cmp::Ordering::Less) => true,
                    Some(std::cmp::Ordering::Greater) => false,
                    _ => i == 0 || i == 3,
                };
                let top = match to.1.partial_cmp(&o.1) {
                    Some(std::cmp::Ordering::Less) => true,
                    Some(std::cmp::Ordering::Greater) => false,
                    _ => i < 2,
                };
                *rect = Rect {
                    x: to.0,
                    y: to.1,
                    w: o.0 - to.0,
                    h: o.1 - to.1,
                }
                .normalized();
                moved = Handle::Corner(match (left, top) {
                    (true, true) => 0,
                    (false, true) => 1,
                    (false, false) => 2,
                    (true, false) => 3,
                });
            }
            _ => return handle,
        }
        self.commit();
        moved
    }

    /// Replaces a shape's style (clamped to its allowed ranges).
    pub fn restyle(&mut self, id: u64, style: Style) {
        if let Some(shape) = self.shapes.iter_mut().find(|s| s.id == id) {
            shape.style = style.clamped();
            self.commit();
        }
    }

    /// Sets or clears the crop. The rectangle is normalized and clamped to
    /// the picture; one that ends up empty clears the crop.
    pub fn set_crop(&mut self, rect: Option<Rect>) {
        self.crop = rect.and_then(|r| {
            let r = r.normalized();
            let x0 = r.x.max(0.0);
            let y0 = r.y.max(0.0);
            let x1 = (r.x + r.w).min(self.width as f32);
            let y1 = (r.y + r.h).min(self.height as f32);
            (x1 > x0 && y1 > y0).then_some(Rect {
                x: x0,
                y: y0,
                w: x1 - x0,
                h: y1 - y0,
            })
        });
        self.commit();
    }

    /// The crop rectangle, already clamped to the picture.
    pub fn crop(&self) -> Option<Rect> {
        self.crop
    }

    /// Sets or clears the background. Padding and corners are held to their
    /// ranges. Setting what is already set is not an edit.
    pub fn set_background(&mut self, bg: Option<Background>) {
        self.background = bg.map(Background::clamped);
        self.commit();
    }

    /// The background behind the picture, if any.
    pub fn background(&self) -> Option<&Background> {
        self.background.as_ref()
    }

    /// Opens a gesture: until [`Document::end_gesture`], all edits together
    /// make one undo step.
    pub fn begin_gesture(&mut self) {
        self.gesture = true;
        self.gesture_pushed = false;
    }

    /// Closes the gesture. If nothing changed in it, no step was made.
    pub fn end_gesture(&mut self) {
        self.gesture = false;
        self.gesture_pushed = false;
    }

    /// Steps back one edit; false when already at the start. An open
    /// gesture ends first, so a later edit makes a new step instead of
    /// overwriting the one the cursor moved to.
    pub fn undo(&mut self) -> bool {
        self.end_gesture();
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
        self.restore();
        true
    }

    /// Steps forward one undone edit; false when there is none. An open
    /// gesture ends first, as for [`Document::undo`].
    pub fn redo(&mut self) -> bool {
        self.end_gesture();
        if self.cursor + 1 >= self.history.len() {
            return false;
        }
        self.cursor += 1;
        self.restore();
        true
    }

    /// Whether [`Document::redo`] has an undone edit to bring back.
    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.history.len()
    }

    /// Edits applied and not undone: snapshots from the first to the cursor.
    pub fn edit_count(&self) -> usize {
        self.cursor
    }

    /// Whether any edit is applied.
    pub fn is_edited(&self) -> bool {
        self.cursor > 0
    }

    /// The shapes in draw order, first drawn first.
    pub fn shapes(&self) -> &[Shape] {
        &self.shapes
    }

    /// The topmost shape under `p` and which handle of it, with `tol` picture
    /// pixels of slack. Stroke widths scale with the picture.
    pub fn hit(&self, p: (f32, f32), tol: f32) -> Option<(u64, Handle)> {
        let unit = self.unit();
        self.shapes
            .iter()
            .rev()
            .find_map(|s| s.hit_scaled(p, tol, unit).map(|h| (s.id, h)))
    }

    /// The 1-based number of a Step shape, by drawing order among Steps.
    /// `None` for other shapes and unknown ids.
    pub fn step_number(&self, id: u64) -> Option<u32> {
        let mut n = 0;
        for s in &self.shapes {
            if matches!(s.kind, ShapeKind::Step { .. }) {
                n += 1;
                if s.id == id {
                    return Some(n);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::background::{Aspect, Preset, Shadow};
    use super::super::color::Rgba;
    use super::super::shape::Brush;
    use super::*;

    fn style() -> Style {
        Style {
            color: Rgba::from_hex("#e5484d").unwrap(),
            opacity: 100,
            width_ix: 1,
        }
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    fn arrow(doc: &mut Document) -> u64 {
        doc.add(
            ShapeKind::Arrow {
                from: (10.0, 10.0),
                to: (100.0, 100.0),
            },
            style(),
        )
    }

    fn step(doc: &mut Document, x: f32) -> u64 {
        doc.add(ShapeKind::Step { at: (x, 50.0) }, style())
    }

    #[test]
    fn add_then_undo_redo() {
        let mut doc = Document::new(800, 600);
        assert!(!doc.is_edited());
        arrow(&mut doc);
        assert_eq!(doc.edit_count(), 1);
        assert_eq!(doc.shapes().len(), 1);
        assert!(doc.undo());
        assert_eq!(doc.shapes().len(), 0);
        assert_eq!(doc.edit_count(), 0);
        assert!(!doc.is_edited());
        assert!(doc.redo());
        assert_eq!(doc.shapes().len(), 1);
        assert_eq!(doc.edit_count(), 1);
        assert!(doc.is_edited());
    }

    #[test]
    fn undo_and_redo_stop_at_the_ends() {
        let mut doc = Document::new(800, 600);
        assert!(!doc.undo());
        assert!(!doc.redo());
        arrow(&mut doc);
        assert!(!doc.redo());
    }

    #[test]
    fn can_redo_follows_the_undone_edits() {
        let mut doc = Document::new(800, 600);
        assert!(!doc.can_redo());
        arrow(&mut doc);
        assert!(!doc.can_redo());
        doc.undo();
        assert!(doc.can_redo());
        doc.redo();
        assert!(!doc.can_redo());
    }

    #[test]
    fn restyle_after_end_gesture_is_its_own_step() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        doc.begin_gesture();
        doc.move_by(id, 5.0, 5.0);
        doc.end_gesture();
        doc.restyle(
            id,
            Style {
                width_ix: 2,
                ..style()
            },
        );
        assert_eq!(doc.edit_count(), 3, "add, move, restyle");
        assert!(doc.undo());
        // Only the restyle is undone: the move stays.
        assert_eq!(doc.shapes()[0].style, style());
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Arrow {
                from: (15.0, 15.0),
                to: (105.0, 105.0),
            }
        );
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut doc = Document::new(800, 600);
        arrow(&mut doc);
        assert!(doc.undo());
        doc.add(
            ShapeKind::Box {
                rect: rect(0.0, 0.0, 10.0, 10.0),
            },
            style(),
        );
        assert!(!doc.redo());
        assert_eq!(doc.edit_count(), 1);
    }

    #[test]
    fn ids_start_at_one_and_are_never_reused() {
        let mut doc = Document::new(800, 600);
        let a = arrow(&mut doc);
        assert_eq!(a, 1);
        doc.undo();
        let b = arrow(&mut doc);
        assert_eq!(b, 2);
        doc.remove(b);
        assert_eq!(arrow(&mut doc), 3);
    }

    #[test]
    fn gesture_is_one_step() {
        let mut doc = Document::new(800, 600);
        let id = doc.add(
            ShapeKind::Box {
                rect: rect(10.0, 10.0, 50.0, 50.0),
            },
            style(),
        );
        let before = doc.edit_count();
        doc.begin_gesture();
        for _ in 0..10 {
            doc.move_by(id, 5.0, 0.0);
        }
        doc.end_gesture();
        assert_eq!(doc.edit_count(), before + 1);
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Box {
                rect: rect(60.0, 10.0, 50.0, 50.0)
            }
        );
        assert!(doc.undo());
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Box {
                rect: rect(10.0, 10.0, 50.0, 50.0)
            }
        );
        assert!(doc.redo());
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Box {
                rect: rect(60.0, 10.0, 50.0, 50.0)
            }
        );
    }

    #[test]
    fn gesture_without_a_change_pushes_nothing() {
        let mut doc = Document::new(800, 600);
        arrow(&mut doc);
        doc.begin_gesture();
        doc.end_gesture();
        assert_eq!(doc.edit_count(), 1);
    }

    #[test]
    fn add_inside_a_gesture_counts_once() {
        let mut doc = Document::new(800, 600);
        doc.begin_gesture();
        let id = doc.add(
            ShapeKind::Box {
                rect: rect(10.0, 10.0, 0.0, 0.0),
            },
            style(),
        );
        let h = doc.drag_handle(id, Handle::Corner(2), (50.0, 40.0));
        doc.drag_handle(id, h, (90.0, 80.0));
        doc.end_gesture();
        assert_eq!(doc.edit_count(), 1);
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Box {
                rect: rect(10.0, 10.0, 80.0, 70.0)
            }
        );
        assert!(doc.undo());
        assert!(doc.shapes().is_empty());
    }

    #[test]
    fn undo_mid_gesture_keeps_history() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        let placed = doc.shapes()[0].kind.clone();
        doc.begin_gesture();
        doc.move_by(id, 5.0, 0.0);
        assert!(doc.undo());
        // The gesture ended with the undo: this move is a new step and
        // does not overwrite the step that placed the arrow.
        doc.move_by(id, 0.0, 5.0);
        doc.end_gesture();
        assert_eq!(doc.edit_count(), 2);
        assert!(!doc.can_redo());
        assert!(doc.undo());
        assert_eq!(doc.shapes()[0].kind, placed);
        assert!(doc.undo());
        assert!(doc.shapes().is_empty());
        assert!(doc.redo());
        assert!(doc.redo());
        doc.begin_gesture();
        doc.move_by(id, 5.0, 0.0);
        assert!(doc.undo());
        assert!(doc.redo());
        doc.move_by(id, 1.0, 0.0);
        doc.end_gesture();
        assert_eq!(doc.edit_count(), 4);
    }

    #[test]
    fn edit_after_a_gesture_is_a_new_step() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        doc.begin_gesture();
        doc.move_by(id, 1.0, 1.0);
        doc.end_gesture();
        doc.move_by(id, 1.0, 1.0);
        assert_eq!(doc.edit_count(), 3);
    }

    #[test]
    fn unknown_id_and_no_op_edits_push_nothing() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        doc.remove(99);
        doc.move_by(99, 1.0, 1.0);
        doc.move_by(id, 0.0, 0.0);
        doc.restyle(99, style());
        doc.restyle(id, style());
        doc.drag_handle(99, Handle::End, (1.0, 1.0));
        doc.drag_handle(id, Handle::Move, (1.0, 1.0));
        doc.set_crop(None);
        assert_eq!(doc.edit_count(), 1);
    }

    #[test]
    fn remove_undoes() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        doc.remove(id);
        assert!(doc.shapes().is_empty());
        assert!(doc.undo());
        assert_eq!(doc.shapes().len(), 1);
        assert_eq!(doc.shapes()[0].id, id);
    }

    #[test]
    fn steps_renumber_on_delete() {
        let mut doc = Document::new(800, 600);
        let a = step(&mut doc, 10.0);
        let b = step(&mut doc, 60.0);
        let c = step(&mut doc, 110.0);
        assert_eq!(
            [a, b, c].map(|i| doc.step_number(i)),
            [Some(1), Some(2), Some(3)]
        );
        doc.remove(a);
        assert_eq!(doc.step_number(a), None);
        assert_eq!(doc.step_number(b), Some(1));
        assert_eq!(doc.step_number(c), Some(2));
    }

    #[test]
    fn step_numbers_skip_other_shapes() {
        let mut doc = Document::new(800, 600);
        let a = step(&mut doc, 10.0);
        let arrow_id = arrow(&mut doc);
        let b = step(&mut doc, 60.0);
        assert_eq!(doc.step_number(a), Some(1));
        assert_eq!(doc.step_number(b), Some(2));
        assert_eq!(doc.step_number(arrow_id), None);
    }

    #[test]
    fn crop_is_clamped() {
        let mut doc = Document::new(800, 600);
        doc.set_crop(Some(rect(-10.0, -10.0, 5000.0, 5000.0)));
        assert_eq!(doc.crop(), Some(rect(0.0, 0.0, 800.0, 600.0)));
    }

    #[test]
    fn crop_is_normalized_and_clamped() {
        let mut doc = Document::new(800, 600);
        doc.set_crop(Some(rect(300.0, 200.0, -100.0, -50.0)));
        assert_eq!(doc.crop(), Some(rect(200.0, 150.0, 100.0, 50.0)));
    }

    #[test]
    fn crop_outside_the_picture_is_none() {
        let mut doc = Document::new(800, 600);
        doc.set_crop(Some(rect(900.0, 10.0, 50.0, 50.0)));
        assert_eq!(doc.crop(), None);
        assert_eq!(doc.edit_count(), 0);
    }

    #[test]
    fn crop_undoes() {
        let mut doc = Document::new(800, 600);
        doc.set_crop(Some(rect(10.0, 10.0, 100.0, 100.0)));
        assert_eq!(doc.edit_count(), 1);
        assert!(doc.undo());
        assert_eq!(doc.crop(), None);
        assert!(doc.redo());
        assert_eq!(doc.crop(), Some(rect(10.0, 10.0, 100.0, 100.0)));
    }

    #[test]
    fn background_change_is_an_edit() {
        let mut doc = Document::new(800, 600);
        assert_eq!(doc.background(), None);
        doc.set_background(Some(Background::default()));
        assert_eq!(doc.edit_count(), 1);
        assert_eq!(doc.background(), Some(&Background::default()));
        assert!(doc.undo());
        assert_eq!(doc.background(), None);
        assert!(doc.redo());
        assert_eq!(doc.background(), Some(&Background::default()));
    }

    #[test]
    fn same_background_is_not_an_edit() {
        let mut doc = Document::new(800, 600);
        doc.set_background(None);
        assert_eq!(doc.edit_count(), 0);
        doc.set_background(Some(Background::default()));
        doc.set_background(Some(Background::default()));
        assert_eq!(doc.edit_count(), 1);
        doc.set_background(None);
        assert_eq!(doc.edit_count(), 2);
    }

    #[test]
    fn background_steps_undo_one_by_one() {
        let mut doc = Document::new(800, 600);
        let first = Background::default();
        let second = Background {
            preset: Preset::Ocean,
            shadow: Shadow::Deep,
            aspect: Aspect::Square,
            ..first
        };
        doc.set_background(Some(first));
        doc.set_background(Some(second));
        assert_eq!(doc.edit_count(), 2);
        doc.undo();
        assert_eq!(doc.background(), Some(&first));
        doc.undo();
        assert_eq!(doc.background(), None);
    }

    #[test]
    fn background_is_clamped() {
        let mut doc = Document::new(800, 600);
        doc.set_background(Some(Background {
            padding: 255,
            corners: 99,
            ..Background::default()
        }));
        let bg = doc.background().unwrap();
        assert_eq!((bg.padding, bg.corners), (120, 32));
        doc.set_background(Some(Background {
            padding: 0,
            ..Background::default()
        }));
        assert_eq!(doc.background().unwrap().padding, 16);
    }

    #[test]
    fn background_and_shapes_share_one_history() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        doc.set_background(Some(Background::default()));
        doc.undo();
        assert_eq!(doc.background(), None);
        assert_eq!(doc.shapes().len(), 1);
        doc.undo();
        assert!(doc.shapes().is_empty());
        doc.redo();
        doc.redo();
        assert_eq!(doc.background(), Some(&Background::default()));
        assert!(doc.shapes().iter().any(|s| s.id == id));
    }

    #[test]
    fn hit_prefers_topmost() {
        let mut doc = Document::new(800, 600);
        let _below = doc.add(
            ShapeKind::Box {
                rect: rect(10.0, 10.0, 200.0, 200.0),
            },
            style(),
        );
        let above = doc.add(
            ShapeKind::Box {
                rect: rect(50.0, 50.0, 200.0, 200.0),
            },
            style(),
        );
        assert_eq!(doc.hit((120.0, 120.0), 4.0), Some((above, Handle::Move)));
    }

    #[test]
    fn hit_arrow_end_handle() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        assert_eq!(doc.hit((100.0, 101.0), 6.0), Some((id, Handle::End)));
        assert_eq!(doc.hit((10.0, 9.0), 6.0), Some((id, Handle::Start)));
        assert_eq!(doc.hit((55.0, 56.0), 6.0), Some((id, Handle::Move)));
    }

    #[test]
    fn hit_misses_far() {
        let mut doc = Document::new(800, 600);
        arrow(&mut doc);
        assert_eq!(doc.hit((150.0, 50.0), 6.0), None);
        assert_eq!(doc.hit((100.0, 151.0), 6.0), None);
    }

    #[test]
    fn hit_uses_the_picture_scale_for_stroke_width() {
        // 4000 px long side: 4 px per unit; medium is 4 units = 16 px wide.
        let mut doc = Document::new(4000, 3000);
        let id = doc.add(
            ShapeKind::Stroke {
                brush: Brush::Pen,
                points: vec![(0.0, 0.0), (100.0, 0.0)],
            },
            style(),
        );
        assert_eq!(doc.hit((50.0, 10.0), 3.0), Some((id, Handle::Move)));
        let mut small = Document::new(1000, 750);
        small.add(
            ShapeKind::Stroke {
                brush: Brush::Pen,
                points: vec![(0.0, 0.0), (100.0, 0.0)],
            },
            style(),
        );
        assert_eq!(small.hit((50.0, 10.0), 3.0), None);
    }

    #[test]
    fn drag_handle_moves_arrow_ends() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        doc.drag_handle(id, Handle::End, (200.0, 150.0));
        doc.drag_handle(id, Handle::Start, (20.0, 30.0));
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Arrow {
                from: (20.0, 30.0),
                to: (200.0, 150.0)
            }
        );
    }

    #[test]
    fn drag_corner_keeps_the_opposite_corner_and_the_rect_normalized() {
        let mut doc = Document::new(800, 600);
        let id = doc.add(
            ShapeKind::Circle {
                rect: rect(100.0, 100.0, 50.0, 50.0),
            },
            style(),
        );
        let h = doc.drag_handle(id, Handle::Corner(0), (50.0, 60.0));
        assert_eq!(h, Handle::Corner(0));
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Circle {
                rect: rect(50.0, 60.0, 100.0, 90.0)
            }
        );
        let h = doc.drag_handle(id, Handle::Corner(0), (120.0, 130.0));
        assert_eq!(h, Handle::Corner(0));
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Circle {
                rect: rect(120.0, 130.0, 30.0, 20.0)
            }
        );
    }

    #[test]
    fn corner_drag_across_returns_new_handle() {
        let mut doc = Document::new(800, 600);
        let id = doc.add(
            ShapeKind::Box {
                rect: rect(100.0, 100.0, 50.0, 50.0),
            },
            style(),
        );
        // Top-left dragged past the bottom-right corner: it becomes corner 2.
        let h = doc.drag_handle(id, Handle::Corner(0), (200.0, 220.0));
        assert_eq!(h, Handle::Corner(2));
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Box {
                rect: rect(150.0, 150.0, 50.0, 70.0)
            }
        );
        // Continuing with the returned handle keeps pinning (150,150).
        let h = doc.drag_handle(id, h, (210.0, 100.0));
        assert_eq!(h, Handle::Corner(1));
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Box {
                rect: rect(150.0, 100.0, 60.0, 50.0)
            }
        );
        let h = doc.drag_handle(id, h, (100.0, 100.0));
        assert_eq!(h, Handle::Corner(0));
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Box {
                rect: rect(100.0, 100.0, 50.0, 50.0)
            }
        );
        let h = doc.drag_handle(id, h, (100.0, 400.0));
        assert_eq!(h, Handle::Corner(3));
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Box {
                rect: rect(100.0, 150.0, 50.0, 250.0)
            }
        );
    }

    #[test]
    fn non_corner_handles_are_returned_unchanged() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        assert_eq!(doc.drag_handle(id, Handle::End, (5.0, 5.0)), Handle::End);
        assert_eq!(doc.drag_handle(id, Handle::Move, (5.0, 5.0)), Handle::Move);
        assert_eq!(
            doc.drag_handle(99, Handle::Corner(2), (5.0, 5.0)),
            Handle::Corner(2)
        );
    }

    #[test]
    fn add_normalizes_rects() {
        let mut doc = Document::new(800, 600);
        doc.add(
            ShapeKind::Blur {
                rect: rect(100.0, 100.0, -40.0, -30.0),
            },
            style(),
        );
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Blur {
                rect: rect(60.0, 70.0, 40.0, 30.0)
            }
        );
    }

    #[test]
    fn drag_each_corner_pins_the_opposite_one() {
        let base = rect(100.0, 100.0, 50.0, 40.0);
        for corner in 0..4u8 {
            let mut doc = Document::new(800, 600);
            let id = doc.add(ShapeKind::Blur { rect: base }, style());
            let opposite = base.corner((corner + 2) % 4);
            // Stays on its own side of the pinned corner, so no flip.
            let to = match corner {
                0 => (10.0, 20.0),
                1 => (300.0, 20.0),
                2 => (300.0, 400.0),
                _ => (10.0, 400.0),
            };
            let h = doc.drag_handle(id, Handle::Corner(corner), to);
            assert_eq!(h, Handle::Corner(corner));
            let ShapeKind::Blur { rect: r } = doc.shapes()[0].kind else {
                panic!("still a blur");
            };
            assert!(r.w >= 0.0 && r.h >= 0.0);
            assert_eq!(r.corner(corner), to, "corner {corner}");
            assert_eq!(r.corner((corner + 2) % 4), opposite, "corner {corner}");
        }
    }

    #[test]
    fn move_by_translates_every_kind() {
        let mut doc = Document::new(800, 600);
        let s = doc.add(
            ShapeKind::Stroke {
                brush: Brush::Neon,
                points: vec![(1.0, 2.0), (3.0, 4.0)],
            },
            style(),
        );
        let t = doc.add(
            ShapeKind::Text {
                at: (5.0, 6.0),
                text: "hi".into(),
            },
            style(),
        );
        let l = doc.add(
            ShapeKind::Line {
                from: (0.0, 0.0),
                to: (1.0, 1.0),
            },
            style(),
        );
        for id in [s, t, l] {
            doc.move_by(id, 10.0, 20.0);
        }
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Stroke {
                brush: Brush::Neon,
                points: vec![(11.0, 22.0), (13.0, 24.0)]
            }
        );
        assert_eq!(
            doc.shapes()[1].kind,
            ShapeKind::Text {
                at: (15.0, 26.0),
                text: "hi".into()
            }
        );
        assert_eq!(
            doc.shapes()[2].kind,
            ShapeKind::Line {
                from: (10.0, 20.0),
                to: (11.0, 21.0)
            }
        );
    }

    #[test]
    fn restyle_undoes_and_clamps() {
        let mut doc = Document::new(800, 600);
        let id = arrow(&mut doc);
        let loud = Style {
            color: Rgba::from_hex("#0a84ff").unwrap(),
            opacity: 1,
            width_ix: 7,
        };
        doc.restyle(id, loud);
        assert_eq!(doc.shapes()[0].style.opacity, 10);
        assert_eq!(doc.shapes()[0].style.width_ix, 2);
        assert_eq!(doc.shapes()[0].style.color, loud.color);
        assert!(doc.undo());
        assert_eq!(doc.shapes()[0].style, style());
    }

    #[test]
    fn add_clamps_the_style() {
        let mut doc = Document::new(800, 600);
        doc.add(
            ShapeKind::Step { at: (1.0, 1.0) },
            Style {
                opacity: 0,
                ..style()
            },
        );
        assert_eq!(doc.shapes()[0].style.opacity, 10);
    }
}
