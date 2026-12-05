//! Animated "sidebar" icon for the fold buttons: a squircle panel outline with an inner
//! bar that is thin when the sidebar is folded and wide when it is expanded. Clicking the
//! button animates it to the other state (as in Linear).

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
/// Inner bar width when folded and when expanded (px).
const BAR_FOLDED: f64 = 1.5;
const BAR_EXPANDED: f64 = 4.5;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct PanelIcon {
        /// 0 = folded, 1 = expanded.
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
            let (w, h) = (f64::from(obj.width()), f64::from(obj.height()));
            let (bw, bh) = (14.0, 12.0);
            let (ox, oy) = ((w - bw) / 2.0, (h - bh) / 2.0);
            snapshot.save();
            snapshot.translate(&graphene::Point::new(ox as f32, oy as f32));
            let outline = to_gsk_path(&squircle(bw, bh, OUTLINE_RADIUS, CORNER_SMOOTHING));
            snapshot.append_stroke(&outline, &gsk::Stroke::new(STROKE), &color);
            let bar = BAR_FOLDED + (BAR_EXPANDED - BAR_FOLDED) * self.progress.get();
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
    /// Creates the icon showing `expanded` as `button`'s content.
    pub fn for_button(button: &gtk::Button, expanded: bool) -> Self {
        let icon: Self = glib::Object::new();
        icon.imp().progress.set(if expanded { 1.0 } else { 0.0 });
        button.set_child(Some(&icon));
        icon
    }

    /// Animates to a state over the fold animation's duration.
    pub fn animate_expanded(&self, expanded: bool) {
        self.animate_to(if expanded { 1.0 } else { 0.0 });
    }

    /// Shows a state without animating (used when the layout is rebuilt).
    pub fn set_expanded(&self, expanded: bool) {
        if let Some(old) = self.imp().animation.take() {
            old.pause();
        }
        self.imp().progress.set(if expanded { 1.0 } else { 0.0 });
        self.queue_draw();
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
        let anim = adw::TimedAnimation::new(
            self,
            self.imp().progress.get(),
            to,
            super::metrics::FOLD_ANIMATION_MS,
            target,
        );
        anim.set_easing(adw::Easing::EaseOutCubic);
        anim.play();
        self.imp().animation.replace(Some(anim));
    }
}
