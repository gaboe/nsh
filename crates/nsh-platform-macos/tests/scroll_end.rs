//! `onScrollEnd` for what cuts a scroll: wheel or trackpad input ends the
//! animated scroll it cuts where it cut it, and a scroll command that ends
//! the user's drag says so though it moves nothing. The view is in no
//! window (nothing opens): the events go to it directly, and its frames
//! run on the surface's timer. AppKit views live on the main thread, so
//! this test runs without libtest's harness.

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        cell::Cell,
        rc::Rc,
        sync::Mutex,
        time::{Duration, Instant},
    };

    use nsh_core::{element::Root, prelude::*};
    use nsh_platform_macos::{
        AppOptions, AppView,
        objc2::{MainThreadMarker, rc::Retained},
        objc2_app_kit::{
            NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventModifierFlags,
            NSEventType, NSScreen, NSView,
        },
        objc2_foundation::{NSDate, NSPoint, NSProcessInfo, NSRunLoop},
    };
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{CGEvent, CGEventField, CGScrollEventUnit};

    /// What the list told the app, in order.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Heard {
        DragStart,
        End(f32),
    }

    static HEARD: Mutex<Vec<Heard>> = Mutex::new(Vec::new());
    /// The offset the list reported last.
    static AT: Mutex<f32> = Mutex::new(0.0);
    /// The scroll the test asks the app for: to `Some(y)`, or where the
    /// list is, with an animation or not.
    static ASK: Mutex<Option<(Option<f32>, bool)>> = Mutex::new(None);

    /// The size of the app's view, and where the events land in it.
    const SIZE: (i32, i32) = (400, 240);
    const POINTER: (f64, f64) = (200.0, 120.0);

    #[component]
    fn List() -> impl IntoElement {
        let list = element_ref();
        spawn(async move {
            loop {
                timer(Duration::from_millis(2)).await;
                if let Some((to, animated)) = ASK.lock().unwrap().take() {
                    let y = to.unwrap_or_else(|| *AT.lock().unwrap());
                    list.scroll_to(point(px(0.0), px(y)), animated);
                }
            }
        });
        let heard = |event: Heard| HEARD.lock().unwrap().push(event);
        scroll()
            .element_ref(&list)
            .flex_1()
            .on_scroll(|e: &ScrollEvent| *AT.lock().unwrap() = e.offset.y.0)
            .on_scroll_drag_start(move |_: &Point<Points>| heard(Heard::DragStart))
            .on_scroll_end(move |at: &Point<Points>| heard(Heard::End(at.y.0)))
            .child(view().children((0..200).map(|i| text(format!("Row {i}")).h(px(40.0)))))
    }

    fn pump(ms: u64) {
        let deadline = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < deadline {
            NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.002));
        }
    }

    /// Runs the main run loop until `done` holds, for at most 5 s.
    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < deadline, "{what} never happened");
            pump(2);
        }
    }

    struct Rig {
        mtm: MainThreadMarker,
        app: Rc<AppView>,
        sent: Cell<isize>,
    }

    impl Rig {
        /// The view AppKit hands the pointer's events to.
        fn hit(&self) -> Retained<NSView> {
            self.app
                .view()
                .hitTest(NSPoint::new(POINTER.0, POINTER.1))
                .expect("a view under the pointer")
        }

        fn ask(&self, to: Option<f32>, animated: bool) {
            *ASK.lock().unwrap() = Some((to, animated));
            until("the app's scroll", || ASK.lock().unwrap().is_none());
        }

        /// The list at rest at `y`, nothing heard.
        fn rest_at(&self, y: f32) {
            self.ask(Some(y), false);
            until("the list there", || (*AT.lock().unwrap() - y).abs() < 0.5);
            pump(250);
            HEARD.lock().unwrap().clear();
        }

        /// An animated scroll to `y` on its way.
        fn animate_to(&self, y: f32) {
            let from = *AT.lock().unwrap();
            self.ask(Some(y), true);
            until("the animation", || (*AT.lock().unwrap() - from).abs() > 0.5);
            let at = *AT.lock().unwrap();
            assert!((at - y).abs() > 1.0, "the animation arrived at once: {at}");
        }

        /// A scroll of `dy` points (content up): a trackpad's in gesture
        /// phase `phase` (`CGScrollPhase`), or a mouse wheel's lines.
        fn wheel(&self, dy: i32, phase: Option<i64>) {
            let unit = match phase {
                Some(_) => CGScrollEventUnit::Pixel,
                None => CGScrollEventUnit::Line,
            };
            let event = CGEvent::new_scroll_wheel_event2(None, unit, 2, -dy, 0, 0).unwrap();
            // A window-less event's `locationInWindow` is its screen point
            // (y up from the primary display's bottom).
            let main_height = NSScreen::screens(self.mtm)
                .firstObject()
                .map_or(0.0, |s| s.frame().size.height);
            CGEvent::set_location(
                Some(&event),
                CGPoint::new(POINTER.0, main_height - POINTER.1),
            );
            if let Some(phase) = phase {
                CGEvent::set_integer_value_field(
                    Some(&event),
                    CGEventField::ScrollWheelEventScrollPhase,
                    phase,
                );
            }
            let at = NSProcessInfo::processInfo().systemUptime();
            CGEvent::set_timestamp(Some(&event), (at * 1e9) as u64);
            self.hit()
                .scrollWheel(&NSEvent::eventWithCGEvent(&event).unwrap());
        }

        /// A press or a release of the left button at `(x, y)`, to `view`.
        fn mouse(&self, view: &NSView, kind: NSEventType, x: f64, y: f64) {
            self.sent.set(self.sent.get() + 1);
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                NSPoint::new(x, y),
                NSEventModifierFlags::empty(),
                NSProcessInfo::processInfo().systemUptime(),
                0,
                None,
                self.sent.get(),
                1,
                1.0,
            )
            .unwrap();
            if kind == NSEventType::LeftMouseDown {
                view.mouseDown(&event);
            } else {
                view.mouseUp(&event);
            }
        }
    }

    fn ends() -> Vec<f32> {
        HEARD
            .lock()
            .unwrap()
            .iter()
            .filter_map(|heard| match heard {
                Heard::End(y) => Some(*y),
                Heard::DragStart => None,
            })
            .collect()
    }

    fn a_wheel_step_ends_the_animation_it_cuts(rig: &Rig) {
        rig.rest_at(0.0);
        rig.animate_to(4000.0);
        rig.wheel(1, None);
        // Well before the wheel comes to rest.
        pump(60);
        let cut = ends();
        assert_eq!(
            cut.len(),
            1,
            "no `onScrollEnd` for the cut animation: {cut:?}"
        );
        assert!(cut[0] > 0.0 && cut[0] < 4000.0, "cut at {}", cut[0]);
        // The wheel rests: its own end, further on.
        pump(400);
        let all = ends();
        assert_eq!(all.len(), 2, "the wheel's own end: {all:?}");
        assert!(
            all[1] > all[0],
            "the end came after the wheel moved: {all:?}"
        );
    }

    fn a_trackpad_ends_the_animation_it_cuts(rig: &Rig) {
        rig.rest_at(0.0);
        rig.animate_to(4000.0);
        // Fingers rest on the trackpad (`MayBegin`): the view stops there.
        rig.wheel(0, Some(128));
        pump(60);
        let heard = HEARD.lock().unwrap().clone();
        assert!(
            matches!(heard[..], [Heard::End(y), Heard::DragStart] if y > 0.0 && y < 4000.0),
            "the cut animation's end, then the drag: {heard:?}"
        );
        // They lift without a scroll (`Cancelled`).
        rig.wheel(0, Some(8));
        pump(400);
    }

    fn a_scroll_command_ends_no_animation_it_cuts(rig: &Rig) {
        rig.rest_at(0.0);
        rig.animate_to(4000.0);
        rig.ask(Some(1000.0), false);
        pump(400);
        assert_eq!(ends(), [1000.0], "the command's own end alone");
    }

    fn a_scroll_to_where_it_is_ends_a_trackpad_gesture(rig: &Rig) {
        for animated in [false, true] {
            // Fingers down and moving.
            rig.rest_at(0.0);
            rig.wheel(0, Some(1));
            rig.wheel(30, Some(2));
            pump(60);
            rig.ask(None, animated);
            pump(400);
            assert_eq!(ends().len(), 1, "fingers down, animated {animated}");
            rig.wheel(0, Some(4));
            pump(400);
            assert_eq!(ends().len(), 1, "after the lift, animated {animated}");

            // Fingers lifted, the system's momentum not there yet.
            rig.rest_at(0.0);
            rig.wheel(0, Some(1));
            rig.wheel(30, Some(2));
            pump(60);
            rig.wheel(0, Some(4));
            rig.ask(None, animated);
            pump(400);
            assert_eq!(ends().len(), 1, "fingers lifted, animated {animated}");
        }
    }

    fn a_scroll_to_where_it_is_ends_a_thumb_drag(rig: &Rig) {
        for animated in [false, true] {
            rig.rest_at(0.0);
            // A scroll shows the indicator; the thumb is at the top of the
            // right edge.
            rig.rest_at(10.0);
            rig.ask(Some(0.0), false);
            until("the top", || *AT.lock().unwrap() < 0.5);
            pump(20);
            HEARD.lock().unwrap().clear();
            let (x, y) = (f64::from(SIZE.0) - 5.0, f64::from(SIZE.1) - 8.0);
            let view = rig
                .app
                .view()
                .hitTest(NSPoint::new(x, y))
                .expect("a view under the thumb");
            rig.mouse(&view, NSEventType::LeftMouseDown, x, y);
            until("the grabbed thumb", || {
                HEARD.lock().unwrap().contains(&Heard::DragStart)
            });
            rig.ask(None, animated);
            pump(100);
            assert_eq!(ends().len(), 1, "a held thumb, animated {animated}");
            rig.mouse(&view, NSEventType::LeftMouseUp, x, y);
            pump(400);
            assert_eq!(ends().len(), 1, "the thumb let go, animated {animated}");
        }
    }

    fn a_scroll_to_where_it_rests_says_nothing(rig: &Rig) {
        rig.rest_at(100.0);
        rig.ask(None, false);
        pump(100);
        assert_eq!(ends(), [0.0; 0]);
    }

    pub(super) fn run() {
        let mtm = MainThreadMarker::new().expect("the main thread");
        NSApplication::sharedApplication(mtm)
            .setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
        let app = AppView::new(
            mtm,
            AppOptions {
                size: SIZE,
                ..AppOptions::default()
            },
        );
        app.load(Root::of::<List>().into());
        let rig = Rig {
            mtm,
            app,
            sent: Cell::new(0),
        };
        rig.ask(Some(100.0), false);
        until("the first mount", || {
            (*AT.lock().unwrap() - 100.0).abs() < 0.5
        });
        type Case = fn(&Rig);
        let cases: [(&str, Case); 6] = [
            (
                "a_wheel_step_ends_the_animation_it_cuts",
                a_wheel_step_ends_the_animation_it_cuts,
            ),
            (
                "a_trackpad_ends_the_animation_it_cuts",
                a_trackpad_ends_the_animation_it_cuts,
            ),
            (
                "a_scroll_command_ends_no_animation_it_cuts",
                a_scroll_command_ends_no_animation_it_cuts,
            ),
            (
                "a_scroll_to_where_it_is_ends_a_trackpad_gesture",
                a_scroll_to_where_it_is_ends_a_trackpad_gesture,
            ),
            (
                "a_scroll_to_where_it_is_ends_a_thumb_drag",
                a_scroll_to_where_it_is_ends_a_thumb_drag,
            ),
            (
                "a_scroll_to_where_it_rests_says_nothing",
                a_scroll_to_where_it_rests_says_nothing,
            ),
        ];
        let failed: Vec<&str> = cases
            .iter()
            .filter(|(name, case)| {
                let failed =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&rig))).is_err();
                println!("test {name} ... {}", if failed { "FAILED" } else { "ok" });
                failed
            })
            .map(|(name, _)| *name)
            .collect();
        assert!(failed.is_empty(), "failed: {failed:?}");
    }
}
