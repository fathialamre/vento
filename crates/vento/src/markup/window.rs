//! One Markup window: a picture, the shapes drawn over it and the tools
//! that draw, select and crop them, with undo, the keys of spec 3.2 and the
//! question on closing with edits.
//!
//! The view owns its Slint window, its [`Document`], the [`Renderer`] over
//! the picture, the label font and its own copy of the remembered
//! [`MarkupPrefs`]; the controller drops the view when the window closes,
//! which frees all of them.
//!
//! Every edit draws the picture again at the window's scale
//! ([`MarkupView::draw`]), as does every move of a shape or of one of its
//! handles (inside one gesture, so a drag is one undo step; moves that
//! arrive together are drawn once). Drawing the whole picture takes longer
//! than a frame on a large screenshot (about 19 ms for 3024 × 1964 in a
//! release build), so a shape being drawn is previewed as a Slint path and
//! added, as one edit, when the button goes up. The selection's handles,
//! the crop rectangle and the text being typed are drawn by Slint over the
//! picture too.
//!
//! The colour popover (popup 2, in `window/colour.rs`) sets a colour through
//! [`MarkupView::set_colour`]. The Background panel (`window/background.rs`)
//! opens from `background-clicked` (`bg-panel`) at the end side of the
//! picture. The Save menu is popup 3, opened by
//! [`MarkupView::open_save_menu`]; its three choices are in `window/save.rs`.

mod background;
mod close;
mod colour;
mod draw;
mod save;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use log::{debug, warn};
use slint::platform::Key;
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{
    CloseRequestResponse, Color, ComponentHandle, Image, LogicalPosition, LogicalSize, ModelRc,
    Rgba8Pixel, SharedPixelBuffer, Timer, VecModel,
};
use vento_core::geometry::{Point, screen_for};
use vento_core::markup::Picture;
use vento_core::markup::color::{Recent, Rgba, text_on};
use vento_core::markup::doc::Document;
use vento_core::markup::render::{Placement, Renderer};
use vento_core::markup::shape::{Brush, Handle, Rect, ShapeKind, Style};
use vento_core::markup::text::text_box;
use vento_core::markup::text::{LABEL_PAD_X, LABEL_PAD_Y, LABEL_RADIUS, LABEL_SIZE, TextFont};
use vento_core::markup::tool::Tool;
use vento_core::markup::units::unit_px;
use vento_core::settings::MarkupPrefs;
use vento_platform::Platform;

use super::logic::{
    CropGrab, display_scale, handles, in_crop, min_size, own_step, render_scale,
    restyle_if_changed, shape_bounds, title_text, to_picture, to_points, tool_for_key,
    unfinished_edit, width_for_key, window_size,
};
use crate::appearance;
use crate::exec::Executor;
use crate::pocket::PocketController;
use crate::settings_hub::SettingsHub;
use crate::settings_window::centred_on;
use crate::toast::Toaster;
use crate::ui::{MarkupBox, MarkupHandle, MarkupWindow, Theme};

/// The font text labels are drawn in, the same file the windows use.
static LABEL_FONT: &[u8] = include_bytes!("../../ui/fonts/IBMPlexSansArabic-SemiBold.ttf");
/// How long the picture area's size must hold before the picture is drawn
/// again at its new scale (a drag of the window's edge sends many sizes).
const RESIZE_SETTLE: Duration = Duration::from_millis(40);
/// The narrowest text label being typed, in points, so an empty one can be
/// clicked into.
const MIN_EDIT_W: f32 = 40.0;
/// A crop smaller than this, in points, is taken as a slip and dropped.
const MIN_CROP: f32 = 4.0;

thread_local! {
    /// The id the next view gets.
    static NEXT_ID: Cell<u64> = const { Cell::new(1) };
}

/// Who waits for a window to close (quitting): told `true` once it has
/// closed, `false` when it stays open.
pub type Answered = Box<dyn FnOnce(bool)>;

/// What a view needs from the app.
pub struct ViewCtx {
    pub platform: Rc<dyn Platform>,
    /// Keeps the remembered tool, brush, colour and width.
    pub settings: Rc<SettingsHub>,
    /// Saving next to the original runs through it.
    pub executor: Rc<Executor>,
    /// Add to Pocket puts the picture there; a copy saved next to the
    /// original is marked there as vento's own.
    pub pocket: Rc<PocketController>,
    /// Says why a save failed.
    pub toaster: Rc<Toaster>,
    /// Told the view's id once its window has closed; the controller then
    /// drops the view.
    pub closed: Rc<dyn Fn(u64)>,
}

/// A press with the left button held, and what it does.
#[derive(Debug, Clone, PartialEq)]
enum Drag {
    /// No button is down, or the press does nothing more.
    Idle,
    /// Drawing a shape with a drawing tool, from `start` (picture pixels;
    /// `pressed` is the same place in points). `shape` is what it draws
    /// once the pointer has moved far enough; it is previewed over the
    /// picture and added when the button goes up.
    Draw {
        start: (f32, f32),
        pressed: (f32, f32),
        points: Vec<(f32, f32)>,
        shape: Option<ShapeKind>,
    },
    /// Moving shape `id`, last at `last` (picture pixels).
    Move { id: u64, last: (f32, f32) },
    /// Dragging one handle of shape `id`.
    Handle { id: u64, handle: Handle },
    /// Dragging the crop rectangle.
    Crop { grab: CropGrab, moved: bool },
}

/// Where the picture sits in its area: points per picture pixel, the
/// renderer's scale, and the shown frame's top-left in points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fit {
    display: f32,
    render: f32,
    x: f32,
    y: f32,
}

/// One Markup window.
pub struct MarkupView {
    id: u64,
    window: MarkupWindow,
    /// The original picture's file, which is never written to.
    path: PathBuf,
    /// The picture's file name, for the title.
    name: String,
    /// The original picture's size in pixels.
    size: (u32, u32),
    /// Picture pixels in one reference unit.
    unit: f32,
    doc: RefCell<Document>,
    renderer: RefCell<Renderer>,
    font: Option<TextFont>,
    /// The remembered choices, as this window last wrote them.
    prefs: RefCell<MarkupPrefs>,
    tool: Cell<Tool>,
    /// The tool to go back to when the crop is applied or cancelled.
    before_crop: Cell<Tool>,
    brush: Cell<Brush>,
    /// The colour, opacity and width new shapes get.
    style: Cell<Style>,
    recent: Cell<Recent>,
    /// What the colour popover shows while a colour is being picked.
    colour: colour::ColourState,
    /// The Background panel's choices and the preview of a drag.
    bg: background::BackgroundState,
    selected: Cell<Option<u64>>,
    drag: RefCell<Drag>,
    /// The Crop tool's rectangle in picture pixels, while it is the tool.
    crop_draft: Cell<Option<Rect>>,
    /// Where the text being typed sits (its label's top-left, picture
    /// pixels), while there is one.
    editing: Cell<Option<(f32, f32)>>,
    fit: Cell<Fit>,
    /// A drawing is asked for on the next turn of the event loop.
    redraw_pending: Cell<bool>,
    /// The placement of what is shown (uncropped while cropping).
    place: Cell<Option<Placement>>,
    /// The closing question shows, and who waits for its answer.
    sheet: Cell<bool>,
    answer: RefCell<Option<Answered>>,
    /// A save runs: the picture cannot be edited and the window closes
    /// only once it has ended.
    saving: Cell<bool>,
    /// The window was asked to close while a save ran: the question (or
    /// the close) follows when the save has ended.
    close_pending: Cell<bool>,
    /// The Save menu holds a failed save's error that it has not shown yet
    /// (the closing question came first).
    save_error_unseen: Cell<bool>,
    resize_timer: Timer,
    closed: Cell<bool>,
    ctx: ViewCtx,
    this: Weak<Self>,
}

impl MarkupView {
    /// Opens a window on `picture`, read from `path`, centred on the screen
    /// holding `at`.
    pub fn new(path: PathBuf, picture: Picture, at: Point, ctx: ViewCtx) -> Rc<MarkupView> {
        let id = NEXT_ID.with(|next| next.replace(next.get() + 1));
        let window = MarkupWindow::new().expect("cannot create the Markup window");
        let prefs = ctx.settings.current().markup;
        let size = (picture.width, picture.height);
        let tool = Tool::from_key(&prefs.tool)
            .filter(|&t| t != Tool::Crop)
            .unwrap_or(Tool::Arrow);
        let style = Style {
            color: Rgba::from_hex(&prefs.color).unwrap_or(Recent::default().0[0]),
            opacity: prefs.opacity,
            width_ix: prefs.width,
        }
        .clamped();
        let recent = recent_from(&prefs.recent);
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let view = Rc::new_cyclic(|this| MarkupView {
            id,
            window,
            path,
            name,
            size,
            unit: unit_px(size.0.max(size.1)),
            doc: RefCell::new(Document::new(size.0, size.1)),
            renderer: RefCell::new(Renderer::new(picture)),
            font: TextFont::new(LABEL_FONT),
            tool: Cell::new(tool),
            before_crop: Cell::new(tool),
            brush: Cell::new(Brush::from_key(&prefs.brush).unwrap_or(Brush::Pen)),
            style: Cell::new(style),
            recent: Cell::new(recent),
            colour: colour::ColourState::new(style.color),
            bg: background::BackgroundState::new(&prefs),
            prefs: RefCell::new(prefs),
            selected: Cell::new(None),
            drag: RefCell::new(Drag::Idle),
            crop_draft: Cell::new(None),
            editing: Cell::new(None),
            fit: Cell::new(Fit {
                display: 1.0,
                render: 1.0,
                x: 0.0,
                y: 0.0,
            }),
            redraw_pending: Cell::new(false),
            place: Cell::new(None),
            sheet: Cell::new(false),
            answer: RefCell::new(None),
            saving: Cell::new(false),
            close_pending: Cell::new(false),
            save_error_unseen: Cell::new(false),
            resize_timer: Timer::default(),
            closed: Cell::new(false),
            ctx,
            this: this.clone(),
        });
        if view.font.is_none() {
            warn!("the label font could not be read: text labels will not show");
        }
        view.set_up();
        view.show(at);
        view
    }

    /// The view's id, as `ViewCtx::closed` reports it.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Whether the picture has edits not saved, counting words still being
    /// typed and a crop rectangle drawn but not applied: closing and
    /// quitting ask about those too.
    pub fn is_edited(&self) -> bool {
        let doc = self.doc.borrow();
        let typed = self.editing.get().map(|_| self.window.get_edit_value());
        doc.is_edited()
            || unfinished_edit(
                typed.as_deref(),
                self.crop_draft.get(),
                doc.crop(),
                self.size,
            )
    }

    /// Whether the window has closed.
    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    /// Fills the window and connects it.
    fn set_up(&self) {
        self.connect();
        appearance::follow(&self.window, appearance::Look::Full);
        appearance::follow_language(self.this.clone(), |view| view.retext());
        self.show_choices();
        self.retext();
    }

    /// Hands the window the tool, brush, colour, recent colours and width.
    fn show_choices(&self) {
        let w = &self.window;
        w.set_tool(self.tool.get().index() as i32);
        let brush = Brush::ALL
            .iter()
            .position(|&b| b == self.brush.get())
            .unwrap_or(0);
        w.set_brush(brush as i32);
        let style = self.style.get();
        w.set_current_color(slint_color(style.color));
        w.set_width_ix(i32::from(style.width_ix));
        let recent: Vec<Color> = self
            .recent
            .get()
            .0
            .iter()
            .map(|&c| slint_color(c))
            .collect();
        w.set_recent(ModelRc::new(VecModel::from(recent)));
        self.show_colour();
    }

    /// Writes the window's own text: on open, after an edit and after a
    /// language change.
    fn retext(&self) {
        self.window.set_heading(title_text(&self.name).into());
        self.window
            .set_next_detail(save::next_to_detail(&self.path).into());
        self.refresh_meta();
    }

    /// The footer's edit count and the Undo and Redo buttons.
    fn refresh_meta(&self) {
        let doc = self.doc.borrow();
        self.window.set_edit_text(self.footer_for(&doc).into());
        self.window.set_can_undo(doc.is_edited());
        self.window.set_can_redo(doc.can_redo());
    }

    fn connect(&self) {
        let window = &self.window;
        let this = self.this.clone();
        let with = move |f: &dyn Fn(&MarkupView)| {
            if let Some(view) = this.upgrade() {
                f(&view);
            }
        };
        {
            let with = with.clone();
            window.on_area_changed(move || with(&|v| v.area_changed()));
        }
        {
            let with = with.clone();
            window.on_pointer_down(move |x, y, _| with(&|v| v.pointer_down((x, y))));
        }
        {
            let with = with.clone();
            window.on_pointer_move(move |x, y, shift| with(&|v| v.pointer_move((x, y), shift)));
        }
        {
            let with = with.clone();
            window.on_pointer_up(move |_, _| with(&|v| v.pointer_up()));
        }
        {
            let with = with.clone();
            window.on_pick_tool(move |i| {
                with(&|v| {
                    if let Some(&tool) = usize::try_from(i).ok().and_then(|i| Tool::ALL.get(i)) {
                        v.pick_tool(tool);
                    }
                });
            });
        }
        {
            let with = with.clone();
            window.on_pick_brush(move |i| {
                with(&|v| {
                    if let Some(&brush) = usize::try_from(i).ok().and_then(|i| Brush::ALL.get(i)) {
                        v.pick_brush(brush);
                    }
                });
            });
        }
        {
            let with = with.clone();
            window.on_pick_width(move |i| {
                with(&|v| v.pick_width(u8::try_from(i).unwrap_or(1)));
            });
        }
        {
            let with = with.clone();
            window.on_pick_recent(move |i| {
                with(&|v| {
                    let recent = v.recent.get();
                    if let Some(&c) = usize::try_from(i).ok().and_then(|i| recent.0.get(i)) {
                        v.set_colour(c);
                    }
                });
            });
        }
        self.connect_colour();
        self.connect_background();
        {
            let with = with.clone();
            window.on_undo(move || with(&|v| v.undo()));
        }
        {
            let with = with.clone();
            window.on_redo(move || with(&|v| v.redo()));
        }
        {
            let with = with.clone();
            window.on_save_clicked(move || with(&|v| v.open_save_menu()));
        }
        self.connect_save();
        {
            let with = with.clone();
            window.on_popup_dismissed(move || with(&|v| v.window.set_popup(0)));
        }
        {
            let with = with.clone();
            window.on_text_commit(move |_| with(&|v| v.commit_text()));
        }
        {
            let with = with.clone();
            window.on_text_edited(move |_| with(&|v| v.place_editor()));
        }
        {
            let with = with.clone();
            window.on_sheet_discard(move || with(&|v| v.sheet_discard()));
        }
        {
            let with = with.clone();
            window.on_sheet_keep(move || with(&|v| v.sheet_keep()));
        }
        let this = self.this.clone();
        window.on_key(move |text, command, shift| {
            this.upgrade()
                .is_some_and(|view| view.key(&text, command, shift))
        });
        // The red button and ⌘W from the system.
        let this = self.this.clone();
        window.window().on_close_requested(move || {
            if let Some(view) = this.upgrade() {
                view.request_close();
            }
            CloseRequestResponse::KeepWindowShown
        });
        // Moved to a screen of another scale: drawn again for it.
        let this = self.this.clone();
        window.window().on_winit_window_event(move |_, event| {
            if let WindowEvent::ScaleFactorChanged { .. } = event
                && let Some(view) = this.upgrade()
            {
                view.area_changed();
                if view.wheel_drawn() {
                    view.draw_wheel();
                }
                if view.swatches_drawn() {
                    view.draw_swatches();
                }
            }
            EventResult::Propagate
        });
    }

    /// Sizes the window to the picture and centres it on the work area of
    /// the screen holding `at`, its smallest size fitted to that work area,
    /// brings vento forward and shows it.
    fn show(&self, at: Point) {
        let screens = self.ctx.platform.screens();
        let screen = screen_for(at, &screens);
        let area = screen.map_or((1440.0, 900.0), |s| (s.w, s.h));
        let (min_w, min_h) = min_size(area);
        self.window.set_min_w(min_w as f32);
        self.window.set_min_h(min_h as f32);
        let (w, h) = window_size(self.size, area);
        if let Some(screen) = screen {
            let (x, y) = centred_on(screen, w, h);
            self.window
                .window()
                .set_position(LogicalPosition::new(x as f32, y as f32));
        }
        self.window
            .window()
            .set_size(LogicalSize::new(w as f32, h as f32));
        // vento runs as an accessory app: bring it forward so the window
        // comes to the front and takes the keyboard.
        self.ctx.platform.activate_app();
        if let Err(e) = self.window.show() {
            warn!("cannot show the Markup window: {e}");
            self.close_now();
            return;
        }
        // The native window exists from the end of this turn of the event
        // loop: then it can take the focus and the title bar's look, and the
        // picture area has its size.
        let this = self.this.clone();
        Timer::single_shot(Duration::ZERO, move || {
            let Some(view) = this.upgrade() else { return };
            let theme = appearance::title_bar_theme(
                appearance::current(),
                view.window.global::<Theme>().get_dark(),
            );
            view.window.window().with_winit_window(|w| {
                w.set_theme(theme);
                w.focus_window();
            });
            view.relayout();
        });
        debug!("Markup window {} open", self.id);
    }

    /// The picture area changed size: drawn again once it holds.
    fn area_changed(&self) {
        let this = self.this.clone();
        self.resize_timer
            .start(slint::TimerMode::SingleShot, RESIZE_SETTLE, move || {
                if let Some(view) = this.upgrade() {
                    view.relayout();
                }
            });
    }

    /// Runs `f` on what the window shows: the document, without its crop
    /// while the Crop tool is out (the crop rectangle is drawn over the
    /// whole picture then), and with the background a Padding or Corners
    /// drag previews.
    fn with_shown<R>(&self, f: impl FnOnce(&Document) -> R) -> R {
        let live = self.bg.live();
        if self.tool.get() == Tool::Crop || live.is_some() {
            let mut shown = self.doc.borrow().clone();
            if self.tool.get() == Tool::Crop {
                shown.set_crop(None);
            }
            if live.is_some() {
                shown.set_background(live);
            }
            f(&shown)
        } else {
            f(&self.doc.borrow())
        }
    }

    /// Fits what is shown into the picture area, then draws it.
    fn relayout(&self) {
        if self.closed.get() {
            return;
        }
        let place = self.with_shown(|shown| self.renderer.borrow().placement(shown));
        let frame = (place.frame.width, place.frame.height);
        let area = (self.window.get_area_width(), self.window.get_area_height());
        let display = display_scale(frame, area);
        let dpr = self.window.window().scale_factor();
        let (w, h) = (frame.0 as f32 * display, frame.1 as f32 * display);
        let fit = Fit {
            display,
            render: render_scale(display, dpr),
            x: ((area.0 - w) / 2.0).round(),
            y: ((area.1 - h) / 2.0).round(),
        };
        self.fit.set(fit);
        self.place.set(Some(place));
        self.window.set_pic_x(fit.x);
        self.window.set_pic_y(fit.y);
        self.window.set_pic_w(w);
        self.window.set_pic_h(h);
        self.with_shown(|shown| self.draw(shown));
    }

    /// Draws `shown` at the current scale and puts it in the window, then
    /// the overlays.
    fn draw(&self, shown: &Document) {
        let started = Instant::now();
        let scale = self.fit.get().render;
        let drawn = self
            .renderer
            .borrow_mut()
            .view(shown, self.font.as_ref(), scale);
        match drawn {
            Some(p) => {
                let buffer =
                    SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&p.rgba, p.width, p.height);
                self.window.set_picture(Image::from_rgba8(buffer));
            }
            None => warn!("the Markup picture could not be drawn at {scale}"),
        }
        debug!(
            "Markup window {} drawn at {scale:.3} in {:.1} ms",
            self.id,
            started.elapsed().as_secs_f64() * 1000.0
        );
        self.overlays();
    }

    /// Draws the document again after an edit (the placement may have
    /// changed with a crop), with the footer and the Undo and Redo buttons.
    fn changed(&self) {
        let selected = self.selected.get();
        if selected.is_some_and(|id| !self.doc.borrow().shapes().iter().any(|s| s.id == id)) {
            self.selected.set(None);
        }
        self.relayout();
        self.refresh_meta();
        self.show_background();
    }

    /// The picture point under `p`, in points from the picture area's
    /// top-left.
    fn picture_point(&self, p: (f32, f32)) -> Option<(f32, f32)> {
        let fit = self.fit.get();
        let place = self.place.get()?;
        Some(to_picture(&place, fit.display, (p.0 - fit.x, p.1 - fit.y)))
    }

    /// Where picture point `p` is, in points from the picture area's
    /// top-left.
    fn area_point(&self, p: (f32, f32)) -> (f32, f32) {
        let fit = self.fit.get();
        let Some(place) = self.place.get() else {
            return p;
        };
        let v = to_points(&place, fit.display, p);
        (v.0 + fit.x, v.1 + fit.y)
    }

    /// A picture rectangle in points from the picture area's top-left.
    fn area_box(&self, r: Rect) -> MarkupBox {
        let r = r.normalized();
        let a = self.area_point((r.x, r.y));
        let b = self.area_point((r.x + r.w, r.y + r.h));
        MarkupBox {
            x: a.0,
            y: a.1,
            w: b.0 - a.0,
            h: b.1 - a.1,
            visible: true,
        }
    }

    /// A text label's size for `text`, in picture pixels.
    fn text_size(&self, text: &str) -> (f32, f32) {
        self.font
            .as_ref()
            .map_or((0.0, 0.0), |font| text_box(font, text, self.unit))
    }

    /// Whether `p` (picture pixels) is on the part of the picture shown.
    fn on_picture(&self, p: (f32, f32)) -> bool {
        self.place.get().is_some_and(|place| in_crop(&place, p))
    }

    /// The selection, the crop and the text being typed, drawn over the
    /// picture.
    fn overlays(&self) {
        let w = &self.window;
        let hidden = MarkupBox {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            visible: false,
        };
        let doc = self.doc.borrow();
        let shape = self
            .selected
            .get()
            .and_then(|id| doc.shapes().iter().find(|s| s.id == id));
        match shape {
            Some(shape) => {
                let size = |t: &str| self.text_size(t);
                let knobs = handles(shape);
                // Shapes with handles show them; the others an outline.
                w.set_selection(if knobs.is_empty() {
                    self.area_box(shape_bounds(shape, self.unit, &size))
                } else {
                    hidden.clone()
                });
                let knobs: Vec<MarkupHandle> = knobs
                    .into_iter()
                    .map(|(_, p)| {
                        let (x, y) = self.area_point(p);
                        MarkupHandle { x, y }
                    })
                    .collect();
                w.set_handles(ModelRc::new(VecModel::from(knobs)));
                w.set_handle_color(slint_color(shape.style.color));
            }
            None => {
                w.set_selection(hidden.clone());
                w.set_handles(ModelRc::default());
            }
        }
        match self
            .crop_draft
            .get()
            .filter(|_| self.tool.get() == Tool::Crop)
        {
            Some(r) => {
                let b = self.area_box(r);
                let corners: Vec<MarkupHandle> = [
                    (b.x, b.y),
                    (b.x + b.w, b.y),
                    (b.x + b.w, b.y + b.h),
                    (b.x, b.y + b.h),
                ]
                .into_iter()
                .map(|(x, y)| MarkupHandle { x, y })
                .collect();
                w.set_crop(b);
                w.set_crop_handles(ModelRc::new(VecModel::from(corners)));
            }
            None => {
                w.set_crop(hidden);
                w.set_crop_handles(ModelRc::default());
            }
        }
        drop(doc);
        self.place_editor();
    }

    /// Places and sizes the text being typed on its label, as the label
    /// will be drawn.
    fn place_editor(&self) {
        let Some(at) = self.editing.get() else {
            return;
        };
        let w = &self.window;
        let display = self.fit.get().display;
        let text = w.get_edit_value();
        let (tw, th) = self.text_size(if text.is_empty() { " " } else { &text });
        let (x, y) = self.area_point(at);
        w.set_edit_box(MarkupBox {
            x,
            y,
            w: (tw * display).max(MIN_EDIT_W),
            h: th * display,
            visible: true,
        });
        let unit = self.unit * display;
        w.set_edit_font_size(LABEL_SIZE * unit);
        w.set_edit_pad_x(LABEL_PAD_X * unit);
        w.set_edit_pad_y(LABEL_PAD_Y * unit);
        w.set_edit_radius(LABEL_RADIUS * unit);
        let colour = self.style.get().color;
        w.set_edit_fill(slint_color(colour));
        w.set_edit_ink(slint_color(text_on(colour)));
    }

    /// Picks `tool` from the toolbar or a key. Brush when it is already the
    /// tool opens the brushes menu.
    fn pick_tool(&self, tool: Tool) {
        if self.held() {
            return;
        }
        if tool == Tool::Brush && self.tool.get() == Tool::Brush {
            let open = self.window.get_popup() == 1;
            self.window.set_popup(if open { 0 } else { 1 });
            return;
        }
        self.set_tool(tool);
    }

    /// Makes `tool` the tool: the text being typed ends, a crop under way
    /// is applied, and the choice is remembered (Crop is not: a window
    /// never opens cropping).
    fn set_tool(&self, tool: Tool) {
        self.commit_text();
        self.end_drag();
        self.window.set_popup(0);
        let old = self.tool.get();
        if old == tool {
            return;
        }
        if old == Tool::Crop {
            self.apply_crop();
        }
        if tool == Tool::Crop {
            self.before_crop.set(old);
            self.crop_draft.set(self.full_or(self.doc.borrow().crop()));
        }
        if tool != Tool::Select {
            self.selected.set(None);
        }
        self.tool.set(tool);
        self.window.set_tool(tool.index() as i32);
        if tool != Tool::Crop {
            self.remember(|p| p.tool = tool.key().to_owned());
        }
        if old == Tool::Crop || tool == Tool::Crop {
            // In and out of the Crop tool the picture shows uncropped and
            // cropped.
            self.changed();
        } else {
            self.overlays();
        }
    }

    /// Leaves the Crop tool for the one before it, applying the crop or
    /// (`cancel`) leaving the crop as it was.
    fn leave_crop(&self, cancel: bool) {
        if cancel {
            self.crop_draft.set(None);
        }
        self.set_tool(self.before_crop.get());
    }

    /// Picks a brush kind from the menu: Brush becomes the tool.
    fn pick_brush(&self, brush: Brush) {
        self.brush.set(brush);
        self.remember(|p| p.brush = brush.key().to_owned());
        self.show_choices();
        self.set_tool(Tool::Brush);
        self.window.set_popup(0);
    }

    /// Picks line width `ix` (0 thin, 1 medium, 2 thick); a selected shape
    /// takes it.
    fn pick_width(&self, ix: u8) {
        self.end_drag();
        let ix = ix.min(2);
        let style = Style {
            width_ix: ix,
            ..self.style.get()
        };
        self.style.set(style);
        self.remember(|p| p.width = ix);
        self.show_choices();
        self.restyle_selected(|s| Style { width_ix: ix, ..s });
    }

    /// Makes `colour` the drawing colour, first among the recent ones; a
    /// selected shape takes it.
    pub fn set_colour(&self, colour: Rgba) {
        self.end_drag();
        let colour = Rgba { a: 255, ..colour };
        let style = Style {
            color: colour,
            ..self.style.get()
        };
        self.style.set(style);
        let mut recent = self.recent.get();
        recent.push(colour);
        self.recent.set(recent);
        self.remember(|p| {
            p.color = colour.to_hex();
            p.recent = recent.0.iter().map(Rgba::to_hex).collect();
        });
        self.show_choices();
        self.place_editor();
        self.restyle_selected(|s| Style { color: colour, ..s });
    }

    /// Changes the selected shape's style with `f` (one edit; a style it
    /// has already is none).
    fn restyle_selected(&self, f: impl Fn(Style) -> Style) {
        let Some(id) = self.selected.get() else {
            return;
        };
        if restyle_if_changed(&mut self.doc.borrow_mut(), id, f) {
            self.changed();
        }
    }

    /// Changes the remembered choices with `f`, in this window's copy and
    /// in the settings file (only what `f` changes, so another window's
    /// choices are kept).
    fn remember(&self, f: impl Fn(&mut MarkupPrefs)) {
        let mut prefs = self.prefs.borrow().clone();
        f(&mut prefs);
        if prefs == *self.prefs.borrow() {
            return;
        }
        *self.prefs.borrow_mut() = prefs;
        if let Err(e) = self.ctx.settings.update(|s| f(&mut s.markup)) {
            warn!("cannot keep the Markup choices: {e}");
        }
    }

    /// Steps back one edit. A drag or text under way ends first.
    fn undo(&self) {
        self.step_history(true);
    }

    /// Brings back one undone edit.
    fn redo(&self) {
        self.step_history(false);
    }

    /// Undo (`back`) or redo, then the crop rectangle follows the crop. A
    /// Padding or Corners drag under way loses its preview, so letting go
    /// of the slider does not bring back what was undone.
    fn step_history(&self, back: bool) {
        if self.held() {
            return;
        }
        self.end_drag();
        self.commit_text();
        self.bg.drop_live();
        let moved = {
            let mut doc = self.doc.borrow_mut();
            if back { doc.undo() } else { doc.redo() }
        };
        if !moved {
            return;
        }
        if self.tool.get() == Tool::Crop {
            self.crop_draft.set(self.full_or(self.doc.borrow().crop()));
        }
        self.changed();
    }

    /// Opens the Save menu (popup 3), or closes it when it is open. Not
    /// while a save runs.
    pub fn open_save_menu(&self) {
        if self.held() {
            return;
        }
        self.commit_text();
        self.end_drag();
        let open = self.window.get_popup() == 3;
        // What a failed save said is old news once the menu opens anew,
        // unless the menu has not shown it yet.
        if !open && !self.save_error_unseen.replace(false) {
            self.window.set_save_error("".into());
        }
        self.window.set_popup(if open { 0 } else { 3 });
    }

    /// Deletes the selected shape (one edit).
    fn delete_selected(&self) -> bool {
        self.end_drag();
        let Some(id) = self.selected.take() else {
            return false;
        };
        own_step(&mut self.doc.borrow_mut(), |doc| doc.remove(id));
        self.changed();
        true
    }

    /// A key pressed in the window, with ⌘ (`command`, Ctrl on Linux and
    /// Windows) and Shift. Returns whether it was used.
    pub fn key(&self, text: &str, command: bool, shift: bool) -> bool {
        let mut chars = text.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return false;
        };
        let escape = c == char::from(Key::Escape);
        if self.sheet.get() {
            if escape {
                self.sheet_keep();
            }
            return true;
        }
        if self.saving.get() {
            // Nothing changes the picture while it is saved; ⌘W closes once
            // the save has ended.
            if command && c.eq_ignore_ascii_case(&'w') {
                self.request_close();
            }
            return true;
        }
        if command {
            return match c.to_ascii_lowercase() {
                'w' => {
                    self.request_close();
                    true
                }
                // The text being typed keeps its own undo.
                'z' if self.editing.get().is_some() => false,
                'z' => {
                    self.step_history(!shift);
                    true
                }
                's' => {
                    self.open_save_menu();
                    true
                }
                _ => false,
            };
        }
        if escape {
            self.escape();
            return true;
        }
        if self.editing.get().is_some() {
            return false;
        }
        if c == char::from(Key::Return) && self.tool.get() == Tool::Crop {
            self.end_drag();
            self.leave_crop(false);
            return true;
        }
        if c == char::from(Key::Delete) || c == char::from(Key::Backspace) {
            return self.delete_selected();
        }
        if let Some(tool) = tool_for_key(c) {
            self.pick_tool(tool);
            return true;
        }
        if let Some(ix) = width_for_key(c) {
            self.pick_width(ix);
            return true;
        }
        false
    }

    /// Escape: ends the eyedropper, else closes a popover, else ends the shape or text under way,
    /// else cancels the crop, else clears the selection, else asks to
    /// close.
    fn escape(&self) {
        if self.window.get_eyedropper() {
            self.window.set_eyedropper(false);
        } else if self.window.get_popup() != 0 {
            self.window.set_popup(0);
        } else if self.editing.get().is_some() {
            self.commit_text();
        } else if *self.drag.borrow() != Drag::Idle {
            self.end_drag();
        } else if self.tool.get() == Tool::Crop {
            self.leave_crop(true);
        } else if self.selected.get().is_some() {
            self.selected.set(None);
            self.overlays();
        } else {
            self.request_close();
        }
    }
}

/// A colour for Slint, opaque.
fn slint_color(c: Rgba) -> Color {
    Color::from_rgb_u8(c.r, c.g, c.b)
}

/// The recent colours from their settings: up to four `#rrggbb`, newest
/// first, filled up from the first-run ones.
fn recent_from(hexes: &[String]) -> Recent {
    let mut recent = Recent::default();
    let parsed: Vec<Rgba> = hexes.iter().filter_map(|h| Rgba::from_hex(h)).collect();
    // Pushing the oldest first leaves the newest at the front.
    for &c in parsed.iter().take(4).rev() {
        recent.push(c);
    }
    recent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_colours_keep_their_order() {
        let r = recent_from(&["#112233".into(), "#445566".into()]);
        assert_eq!(r.0[0], Rgba::from_hex("#112233").unwrap());
        assert_eq!(r.0[1], Rgba::from_hex("#445566").unwrap());
        assert_eq!(r.0[2], Recent::default().0[0]);
        assert_eq!(recent_from(&[]), Recent::default());
    }

    #[test]
    fn the_label_font_is_readable() {
        assert!(TextFont::new(LABEL_FONT).is_some());
    }
}
