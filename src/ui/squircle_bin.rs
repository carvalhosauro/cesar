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
            let path = to_gsk_path(&squircle(w, h, r, CORNER_SMOOTHING));
            let bounds = graphene::Rect::new(0.0, 0.0, w as f32, h as f32);
            if self.fallback_rounded.get() {
                let rr = gsk::RoundedRect::from_rect(bounds, r as f32);
                snapshot.push_rounded_clip(&rr);
            } else {
                snapshot.push_fill(&path, gsk::FillRule::Winding);
            }
            if let Some(bg) = self.background.borrow().as_ref() {
                snapshot.append_color(bg, &bounds);
            }
            if let Some(c) = self.child.borrow().as_ref() {
                obj.snapshot_child(c, snapshot);
            }
            snapshot.pop();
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
