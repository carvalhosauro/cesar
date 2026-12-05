//! Animated "sidebar" icon for the fold buttons: a squircle panel outline with an inner
//! bar that widens while the pointer is over the button (as in Linear).

use std::cell::{Cell, RefCell};

use adw::prelude::*;
use gtk::glib;
use gtk::glib::subclass::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{graphene, gsk};

use super::squircle::{CORNER_SMOOTHING, squircle};
use super::squircle_bin::to_gsk_path;

const SIZE: i32 = 16;
const OUTLINE_RADIUS: f64 = 3.5;
const STROKE: f32 = 1.5;
/// Inner bar width at rest and when hovered (px).
const BAR_REST: f64 = 1.5;
const BAR_HOVER: f64 = 4.5;
const HOVER_MS: u32 = 180;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct PanelIcon {
        /// 0 = rest, 1 = hovered.
        pub progress: Cell<f64>,
        pub animation: RefCell<Option<adw::TimedAnimation>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PanelIcon {
        const NAME: &'static str = "CesarPanelIcon";
        type Type = super::PanelIcon;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for PanelIcon {}

    impl WidgetImpl for PanelIcon {
        fn measure(&self, _orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            (SIZE, SIZE, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let color = obj.color();
            let (w, h) = (obj.width() as f64, obj.height() as f64);
            let (bw, bh) = (14.0, 12.0);
            let (ox, oy) = ((w - bw) / 2.0, (h - bh) / 2.0);
            snapshot.save();
            snapshot.translate(&graphene::Point::new(ox as f32, oy as f32));
            let outline = to_gsk_path(&squircle(bw, bh, OUTLINE_RADIUS, CORNER_SMOOTHING));
            snapshot.append_stroke(&outline, &gsk::Stroke::new(STROKE), &color);
            let bar = BAR_REST + (BAR_HOVER - BAR_REST) * self.progress.get();
            let inset = 3.0;
            snapshot.append_color(
                &color,
                &graphene::Rect::new(inset as f32, inset as f32, bar as f32, (bh - 2.0 * inset) as f32),
            );
            snapshot.restore();
        }
    }
}

glib::wrapper! {
    pub struct PanelIcon(ObjectSubclass<imp::PanelIcon>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl PanelIcon {
    /// Creates the icon and makes it react to the pointer entering/leaving `button`.
    pub fn for_button(button: &gtk::Button) -> Self {
        let icon: Self = glib::Object::new();
        button.set_child(Some(&icon));
        let motion = gtk::EventControllerMotion::new();
        let enter = icon.downgrade();
        motion.connect_enter(move |_, _, _| {
            if let Some(i) = enter.upgrade() {
                i.animate_to(1.0);
            }
        });
        let leave = icon.downgrade();
        motion.connect_leave(move |_| {
            if let Some(i) = leave.upgrade() {
                i.animate_to(0.0);
            }
        });
        button.add_controller(motion);
        icon
    }

    fn animate_to(&self, to: f64) {
        if let Some(old) = self.imp().animation.take() {
            old.pause();
        }
        let weak = self.downgrade();
        let target = adw::CallbackAnimationTarget::new(move |v| {
            if let Some(i) = weak.upgrade() {
                i.imp().progress.set(v);
                i.queue_draw();
            }
        });
        let anim = adw::TimedAnimation::new(self, self.imp().progress.get(), to, HOVER_MS, target);
        anim.set_easing(adw::Easing::EaseOutCubic);
        anim.play();
        self.imp().animation.replace(Some(anim));
    }
}
