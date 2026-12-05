//! `WidthClip`: shows its child through a window whose width can be animated, while the
//! child keeps its own layout width. Used so the sidebar does not re-flow on every frame
//! of the fold animation.

use gtk::glib;
use gtk::glib::subclass::prelude::*;
use gtk::graphene;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    pub struct WidthClip {
        pub child: RefCell<Option<gtk::Widget>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WidthClip {
        const NAME: &'static str = "CesarWidthClip";
        type Type = super::WidthClip;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for WidthClip {
        fn dispose(&self) {
            if let Some(child) = self.child.take() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for WidthClip {
        /// Horizontally the clip asks for nothing: its width comes from `width-request`,
        /// which the fold animation drives. Vertically it follows the child.
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            match (orientation, self.child.borrow().as_ref()) {
                (gtk::Orientation::Vertical, Some(c)) => c.measure(orientation, -1),
                _ => {
                    let _ = for_size;
                    (0, 0, -1, -1)
                }
            }
        }

        /// The child gets at least its own minimum width, so it never squeezes.
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(c) = self.child.borrow().as_ref() {
                let (min, _, _, _) = c.measure(gtk::Orientation::Horizontal, height);
                c.allocate(width.max(min), height, baseline, None);
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, obj.width() as f32, obj.height() as f32));
            if let Some(c) = self.child.borrow().as_ref() {
                obj.snapshot_child(c, snapshot);
            }
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct WidthClip(ObjectSubclass<imp::WidthClip>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl WidthClip {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let obj: Self = glib::Object::new();
        let c = child.as_ref().clone();
        c.set_parent(&obj);
        obj.imp().child.replace(Some(c));
        obj
    }
}
