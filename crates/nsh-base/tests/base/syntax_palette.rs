//! The syntax colors of code (`Editor`, `DiffView`) are the app's theme's
//! `syntax-*` tokens when it sets them, else Allsum's palette; and the
//! lines selected in a `DiffView` are drawn under the numbers and the
//! text of their rows, not over them.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use nsh_base::{
    DiffLayout, DiffLineRange, DiffSide, DiffView, DiffViewApi, Theme, diff_view, editor::editor,
};
use nsh_core::{
    Color, MountItem, Size,
    platform::{Idiom, Os},
    prelude::*,
};
use nsh_engine::EngineConfig;
use nsh_testing::Headless;

/// A rust line with a keyword (`fn`), a string and a comment.
const CODE: &str = "fn main() { let s = \"text\"; } // comment";

/// A theme that sets the keyword and the comment colors, light and dark.
const THEME: &str = r##"{ "cssVars": {
    "light": { "syntax-keyword": "#123456", "syntax-comment": "#234567" },
    "dark": { "syntax-keyword": "#654321", "syntax-comment": "#765432" }
} }"##;

#[derive(Clone, PartialEq, Props)]
struct HarnessProps {
    diff: bool,
}

/// The code in an editor or in a diff view (an added line), 700 × 200,
/// and a button `select` that selects its first line of the new side.
#[component]
fn Harness(props: HarnessProps) -> impl IntoElement {
    let dv = component_ref::<DiffView>();
    let shown = match props.diff {
        true => diff_view()
            .layout(DiffLayout::Unified)
            .language("rs")
            .old_value("let a = 1;\n")
            .new_value(format!("let a = 1;\n{CODE}\n"))
            .component_ref(&dv)
            .size_full()
            .into_element(),
        false => editor()
            .language("rs")
            .default_value(CODE)
            .size_full()
            .into_element(),
    };
    view()
        .child(
            view()
                .test_id("code")
                .w(px(700.0))
                .h(px(200.0))
                .child(shown),
        )
        .child(
            view()
                .test_id("select")
                .w(px(20.0))
                .h(px(20.0))
                .on_press(move || {
                    if let Some(api) = dv.api::<DiffViewApi>() {
                        let mut range = DiffLineRange::default();
                        range.side = DiffSide::New;
                        range.start = 1;
                        range.end = 1;
                        api.set_selected_lines(Some(range));
                    }
                }),
        )
}

fn start(diff: bool, theme: Option<&str>) -> Headless {
    let mut root = nsh_testing::windowed_root_with::<Harness>(move || HarnessProps { diff });
    if let Some(json) = theme {
        root = root.tokens(Theme::from_json(json).unwrap().into_tokens());
    }
    let mut config = EngineConfig {
        viewport: Size::new(px(800.0), px(600.0)),
        ..EngineConfig::new(root)
    };
    config.environment.os = Os::Linux;
    config.environment.idiom = Idiom::Desktop;
    Headless::start(config).expect("the engine starts")
}

/// The color of the first character of `word` in the code, once it is
/// highlighted (a keyword and a comment each differ from the plain text
/// around them).
fn colors(app: &mut Headless, words: &[&str]) -> Vec<Color> {
    app.wait_until("the code highlighted", Duration::from_secs(10), |screen| {
        let color = |word: &str| {
            screen
                .span_style(&format!("id:code >> text:{word}"))
                .map(|s| s.color)
        };
        matches!((color("fn"), color("main")), (Ok(a), Ok(b)) if a != b)
    })
    .unwrap();
    let screen = app.screen();
    words
        .iter()
        .map(|word| {
            screen
                .span_style(&format!("id:code >> text:{word}"))
                .unwrap()
                .color
        })
        .collect()
}

/// The colors of the keyword and the comment of `THEME`, light and dark.
fn themed(color: Color) -> bool {
    [0x1234_56ff, 0x6543_21ff, 0x2345_67ff, 0x7654_32ff].contains(&color.0)
}

fn allsums(color: Color) -> bool {
    [0x8250_dfff, 0xc4a7_ffff, 0x6e77_81ff, 0x7d7a_72ff].contains(&color.0)
}

#[test]
fn the_editor_colors_code_with_the_themes_syntax_tokens() {
    let mut app = start(false, Some(THEME));
    let found = colors(&mut app, &["fn", "comment"]);
    assert!(found.iter().all(|c| themed(*c)), "{found:?}");
    // The two kinds differ, so the tokens (not one color) are read.
    assert_ne!(found[0], found[1]);
}

#[test]
fn the_diff_view_colors_code_with_the_themes_syntax_tokens() {
    let mut app = start(true, Some(THEME));
    let found = colors(&mut app, &["fn", "comment"]);
    assert!(found.iter().all(|c| themed(*c)), "{found:?}");
}

#[test]
fn a_theme_without_syntax_tokens_keeps_allsums_palette() {
    for diff in [false, true] {
        let mut app = start(diff, None);
        let found = colors(&mut app, &["fn", "comment"]);
        assert!(found.iter().all(|c| allsums(*c)), "{found:?}");
    }
}

#[test]
fn a_selected_line_is_drawn_under_its_numbers_and_text() {
    let mut app = start(true, None);
    app.wait_for("text:main").ok();
    let items: Arc<Mutex<Vec<MountItem>>> = Arc::default();
    let into = items.clone();
    app.observe(move |_, batch| into.lock().unwrap().extend(batch.items.clone()));
    app.press("id:select").unwrap();
    app.wait(Duration::from_millis(300)).unwrap();
    let items = items.lock().unwrap();
    let inserts: Vec<_> = items
        .iter()
        .filter_map(|item| match item {
            MountItem::Insert {
                parent,
                child,
                before,
            } => Some((*parent, *child, *before)),
            _ => None,
        })
        .collect();
    // Selecting mounts the ground of the line in its gutter and in its text,
    // nothing else; each goes in below a sibling that was there (the
    // numbers, the text), so it is drawn under it. Over it, the ground is
    // added last (`before: None`).
    assert_eq!(inserts.len(), 2, "{inserts:?}");
    for (parent, child, before) in &inserts {
        assert!(
            before.is_some(),
            "{child:?} is on top in {parent:?}: {inserts:?}"
        );
    }
}
