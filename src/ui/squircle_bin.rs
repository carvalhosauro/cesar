//! `SquircleBin`: a single-child container that paints its background, clips its child
//! and strokes its border with a G2 squircle outline instead of CSS `border-radius`.

use gtk::glib;
use gtk::glib::subclass::prelude::*;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, graphene, gsk};

use super::squircle::{CORNER_SMOOTHING, Seg, squircle};

/// Converts squircle segments into a GSK path.
pub fn to_gsk_path(segs: &[Seg]) -> gsk::Path {
    let b = gsk::PathBuilder::new();
    for s in segs {
        match *s {
            Seg::MoveTo(p) => b.move_to(p.x as f32, p.y as f32),
            Seg::LineTo(p) => b.line_to(p.x as f32, p.y as f32),
            Seg::CubicTo(c1, c2, p) => b.cubic_to(
                c1.x as f32,
                c1.y as f32,
                c2.x as f32,
                c2.y as f32,
                p.x as f32,
                p.y as f32,
            ),
            Seg::ArcTo { radius, to } => {
                b.svg_arc_to(radius as f32, radius as f32, 0.0, false, true, to.x as f32, to.y as f32);
            }
        }
    }
    b.close();
    b.to_path()
}

/// Draws `node` clipped to the squircle. GSK rasterizes a fill clip on the CPU and uploads
/// it every frame, so a window-sized fill cost ~27% of a core during video. Only the four
/// corner squares (where the outline curves) go through the fill; the rest uses plain
/// rectangle clips, which the GPU does for free. Neighbouring regions overlap by 1 px
/// on a straight stretch of the outline: at fractional scale their antialiased edges
/// would otherwise leave hairline seams (opaque pages look the same; a translucent
/// child is drawn twice along those 1 px lines).
fn clip_squircle(snapshot: &gtk::Snapshot, node: &gsk::RenderNode, w: f64, h: f64, r: f64) {
    let rect = |(x, y, rw, rh): super::squircle::Rect| graphene::Rect::new(x as f32, y as f32, rw as f32, rh as f32);
    let Some(plan) = super::squircle::clip_plan(w, h, r, CORNER_SMOOTHING) else {
        snapshot.push_fill(
            &to_gsk_path(&squircle(w, h, r, CORNER_SMOOTHING)),
            gsk::FillRule::Winding,
        );
        snapshot.append_node(node);
        snapshot.pop();
        return;
    };
    for band in plan.bands {
        snapshot.push_clip(&rect(band));
        snapshot.append_node(node);
        snapshot.pop();
    }
    let path = to_gsk_path(&squircle(w, h, r, CORNER_SMOOTHING));
    let e = plan.side;
    for (x, y) in [(0.0, 0.0), (w - e, 0.0), (0.0, h - e), (w - e, h - e)] {
        snapshot.push_clip(&rect((x, y, e, e)));
        snapshot.push_fill(&path, gsk::FillRule::Winding);
        snapshot.append_node(node);
        snapshot.pop();
        snapshot.pop();
    }
}

mod imp {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[derive(Default)]
    pub struct SquircleBin {
        pub radius: Cell<f64>,
        pub background: RefCell<Option<gdk::RGBA>>,
        pub border: RefCell<Option<(gdk::RGBA, f32)>>,
        /// Dash pattern for the border (on, off, … in px); empty = solid.
        pub dash: RefCell<Vec<f32>>,
        pub fallback_rounded: Cell<bool>,
        pub child: RefCell<Option<gtk::Widget>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SquircleBin {
        const NAME: &'static str = "CesarSquircleBin";
        type Type = super::SquircleBin;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for SquircleBin {
        fn dispose(&self) {
            if let Some(child) = self.child.take() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for SquircleBin {
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            match self.child.borrow().as_ref() {
                Some(c) => c.measure(orientation, for_size),
                None => (0, 0, -1, -1),
            }
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(c) = self.child.borrow().as_ref() {
                c.allocate(width, height, baseline, None);
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let (w, h) = (f64::from(obj.width()), f64::from(obj.height()));
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let r = self.radius.get();
            let bounds = graphene::Rect::new(0.0, 0.0, w as f32, h as f32);
            let content = gtk::Snapshot::new();
            if let Some(bg) = self.background.borrow().as_ref() {
                content.append_color(bg, &bounds);
            }
            if let Some(c) = self.child.borrow().as_ref() {
                obj.snapshot_child(c, &content);
            }
            if let Some(node) = content.to_node() {
                if self.fallback_rounded.get() {
                    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds, r as f32));
                    snapshot.append_node(&node);
                    snapshot.pop();
                } else {
                    clip_squircle(snapshot, &node, w, h, r);
                }
            }
            if let Some((color, width)) = self.border.borrow().as_ref() {
                let stroke = gsk::Stroke::new(*width);
                let dash = self.dash.borrow();
                if !dash.is_empty() {
                    stroke.set_dash(&dash);
                }
                // Stroke inset by half its width so the whole border stays inside the widget.
                let half = f64::from(*width) / 2.0;
                let inner = to_gsk_path(&squircle(
                    w - 2.0 * half,
                    h - 2.0 * half,
                    (r - half).max(0.0),
                    CORNER_SMOOTHING,
                ));
                snapshot.save();
                snapshot.translate(&graphene::Point::new(half as f32, half as f32));
                snapshot.append_stroke(&inner, &stroke, color);
                snapshot.restore();
            }
        }
    }
}

glib::wrapper! {
    pub struct SquircleBin(ObjectSubclass<imp::SquircleBin>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl SquircleBin {
    pub fn new(radius: f64) -> Self {
        let obj: Self = glib::Object::new();
        obj.imp().radius.set(radius);
        obj
    }

    pub fn set_radius(&self, radius: f64) {
        self.imp().radius.set(radius);
        self.queue_draw();
    }

    pub fn set_child(&self, child: Option<&impl IsA<gtk::Widget>>) {
        if let Some(old) = self.imp().child.take() {
            old.unparent();
        }
        if let Some(c) = child {
            let c = c.as_ref().clone();
            c.set_parent(self);
            self.imp().child.replace(Some(c));
        }
        self.queue_resize();
    }

    pub fn set_background(&self, color: Option<gdk::RGBA>) {
        self.imp().background.replace(color);
        self.queue_draw();
    }

    pub fn set_border_dash(&self, dash: &[f32]) {
        self.imp().dash.replace(dash.to_vec());
        self.queue_draw();
    }

    pub fn border(&self) -> Option<(gdk::RGBA, f32)> {
        *self.imp().border.borrow()
    }

    pub fn set_border(&self, border: Option<(gdk::RGBA, f32)>) {
        self.imp().border.replace(border);
        self.queue_draw();
    }

    /// Uses a plain rounded clip (G1) instead of the squircle; for the page frame if
    /// the path clip costs too much while scrolling.
    pub fn set_fallback_rounded(&self, on: bool) {
        self.imp().fallback_rounded.set(on);
        self.queue_draw();
    }
}
