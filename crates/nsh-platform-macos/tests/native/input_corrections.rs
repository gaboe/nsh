//! `autoCorrect: false` on a real input: its text view (multi-line) and its field
//! editor (single line) keep the system from correcting or suggesting while
//! the user types: spelling, smart quotes and dashes, text replacement,
//! text completion and inline predictions. An input without the prop leaves
//! the field editor to the user's settings again once it takes the focus.
//! Read from a real `AppView`, without showing its window.
//!
//! `NSH_INPUT_CORRECTIONS_CHECK_ONLY=1` runs this check alone.

use std::time::{Duration, Instant};

use nsh_base::input;
use nsh_core::prelude::*;
use nsh_platform_macos::{
    self as platform,
    objc2::{MainThreadMarker, MainThreadOnly, Message, rc::Retained},
    objc2_app_kit::{
        NSAccessibility, NSApplication, NSBackingStoreType, NSTextField, NSTextInputTraitType,
        NSTextView, NSView, NSWindow, NSWindowStyleMask,
    },
    objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize},
};

#[component]
fn Page() -> impl IntoElement {
    let field = |id: &'static str| input().test_id(id).w(px(240.0)).h(px(32.0)).p(px(6.0));
    view()
        .size_full()
        .p(px(24.0))
        .gap(px(12.0))
        .child(field("plain-line").auto_correct(false).spell_check(false))
        .child(
            field("plain-area")
                .auto_correct(false)
                .multiline(true)
                .h(px(60.0)),
        )
        .child(field("default-line"))
}

fn find(view: &NSView, matches: &dyn Fn(&NSView) -> bool) -> Option<Retained<NSView>> {
    if matches(view) {
        return Some(view.retain());
    }
    view.subviews()
        .iter()
        .find_map(|child| find(&child, matches))
}

fn input_view(root: &NSView, id: &str) -> Option<Retained<NSView>> {
    find(root, &|v| {
        v.accessibilityIdentifier()
            .is_some_and(|s| s.to_string() == id)
    })
}

fn settle() {
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.05));
}

fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        settle();
    }
}

/// What the text view leaves to the system, as a list of the settings that are on.
fn corrections_on(text: &NSTextView) -> Vec<&'static str> {
    let mut on = Vec::new();
    let mut note = |name, enabled: bool| {
        if enabled {
            on.push(name);
        }
    };
    note(
        "continuous spell checking",
        text.isContinuousSpellCheckingEnabled(),
    );
    note("grammar checking", text.isGrammarCheckingEnabled());
    note(
        "spelling correction",
        text.isAutomaticSpellingCorrectionEnabled(),
    );
    note(
        "quote substitution",
        text.isAutomaticQuoteSubstitutionEnabled(),
    );
    note(
        "dash substitution",
        text.isAutomaticDashSubstitutionEnabled(),
    );
    note("text replacement", text.isAutomaticTextReplacementEnabled());
    note("text completion", text.isAutomaticTextCompletionEnabled());
    note(
        "inline predictions",
        text.inlinePredictionType() != NSTextInputTraitType::No,
    );
    on
}

pub(super) fn run() {
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.finishLaunching();
    // SAFETY: window creation and ownership on the main thread.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(200.0, 200.0), NSSize::new(400.0, 240.0)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: retained here through close.
    unsafe { window.setReleasedWhenClosed(false) };
    let surface = platform::AppView::new(
        mtm,
        platform::AppOptions {
            size: (400, 240),
            ..Default::default()
        },
    );
    let root = surface.view();
    window.setContentView(Some(&root));
    surface.load(platform::App::Rust(platform::Root::of::<Page>()));
    until("inputs did not mount", || {
        input_view(&root, "default-line").is_some()
    });

    let field = |id: &str| {
        let input = input_view(&root, id).unwrap();
        find(&input, &|v| {
            v.downcast_ref::<NSTextField>().is_some() && !v.isHiddenOrHasHiddenAncestor()
        })
        .unwrap()
        .downcast::<NSTextField>()
        .unwrap()
    };
    let editing = |field: &NSTextField| {
        field
            .currentEditor()
            .expect("the field is not being edited")
            .downcast::<NSTextView>()
            .unwrap()
    };

    // The multi-line input is a text view of its own.
    let area = find(&input_view(&root, "plain-area").unwrap(), &|v| {
        v.downcast_ref::<NSTextView>().is_some()
    })
    .expect("the multi-line input has no text view")
    .downcast::<NSTextView>()
    .unwrap();
    assert_eq!(corrections_on(&area), Vec::<&str>::new(), "plain-area");

    // The field editor is shared: `plain-line` turns everything off on its
    // focus, `default-line` leaves it to the user's settings again.
    let plain = field("plain-line");
    assert!(window.makeFirstResponder(Some(&plain)));
    until("plain-line is not edited", || {
        plain.currentEditor().is_some()
    });
    assert_eq!(
        corrections_on(&editing(&plain)),
        Vec::<&str>::new(),
        "plain-line"
    );

    let default = field("default-line");
    assert!(window.makeFirstResponder(Some(&default)));
    until("default-line is not edited", || {
        default.currentEditor().is_some()
    });
    assert!(
        corrections_on(&editing(&default)).contains(&"spelling correction"),
        "default-line kept the corrections of plain-line"
    );

    assert!(window.makeFirstResponder(Some(&plain)));
    until("plain-line is not edited again", || {
        plain.currentEditor().is_some()
    });
    assert_eq!(
        corrections_on(&editing(&plain)),
        Vec::<&str>::new(),
        "plain-line, focused again"
    );

    surface.stop();
    window.close();
}
