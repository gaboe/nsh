//! Core Animation counters for measuring what NSH hands Core Animation.
//!
//! A measurement aid, not product behavior. It runs only with
//! `NSH_CA_STATS=1`: the variable is read once, and every counting call
//! checks that flag first. With it, one `ca-stats` line goes to stderr at the
//! first surface frame after each second. A second with no frame prints
//! nothing, and its counts join the next line.
//!
//! The counts on each line:
//! - `draws`, `px`: `drawLayer:inContext:` calls (`view.rs`) and text rasters
//!   shown as a layer's contents (`text/raster.rs`, `show`). `px` is each
//!   draw's layer bounds times the contents scale squared, not the dirty clip.
//! - `needs`: `setNeedsDisplay` and `setNeedsDisplayInRect` on a layer.
//! - `frame`: `setFrame`, `setBounds` and `setPosition` on a layer.
//! - `contents`, `opacity`, `bg`: `setContents`, `setOpacity` and
//!   `setBackgroundColor` on a layer.
//! - `commits`: `surface::quiet` calls, nested ones too. The implicit
//!   transactions Core Animation commits itself are not counted.
//! - `top`: the transactions committed to the render server, none inside
//!   another: the outermost `quiet` calls, or with `NSH_ONE_COMMIT=1` the
//!   turn transactions the run loop commits before it waits.
//! - `layers`, `opaque`: the layers in the surface's root layer tree and how
//!   many are opaque, walked once per line.
//!
//! The counted setters are those in `decor.rs`, `view.rs` and the text
//! raster's `show`. Layer setters in other modules are not counted.

use std::{
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::CGColor;
use objc2_quartz_core::CALayer;

static DRAWS: AtomicU64 = AtomicU64::new(0);
static PX: AtomicU64 = AtomicU64::new(0);
static NEEDS: AtomicU64 = AtomicU64::new(0);
static FRAME: AtomicU64 = AtomicU64::new(0);
static CONTENTS: AtomicU64 = AtomicU64::new(0);
static OPACITY: AtomicU64 = AtomicU64::new(0);
static BG: AtomicU64 = AtomicU64::new(0);
static COMMITS: AtomicU64 = AtomicU64::new(0);
static TOP: AtomicU64 = AtomicU64::new(0);
/// When the last line was printed; `None` until the first frame.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether the counts run: `NSH_CA_STATS=1`, read once.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("NSH_CA_STATS").is_ok_and(|v| v == "1"))
}

fn count(counter: &AtomicU64) {
    if on() {
        counter.fetch_add(1, Relaxed);
    }
}

/// One draw of `layer`: a `drawLayer:inContext:` call or a text raster shown in it.
pub(crate) fn draw(layer: &CALayer) {
    if !on() {
        return;
    }
    let size = layer.bounds().size;
    let scale = layer.contentsScale();
    DRAWS.fetch_add(1, Relaxed);
    let px = (size.width * size.height * scale * scale).max(0.0);
    PX.fetch_add(px as u64, Relaxed);
}

/// One `surface::quiet` call ended; `top`: it was a transaction of its own.
pub(crate) fn commit(top: bool) {
    count(&COMMITS);
    if top {
        count(&TOP);
    }
    if on() {
        tick(None);
    }
}

/// One turn transaction committed (`NSH_ONE_COMMIT=1`).
pub(crate) fn turn_commit() {
    count(&TOP);
}

/// Prints the counts since the last line once a second, with the layer census
/// of `view`'s layer tree. Main thread only, from a surface frame.
pub(crate) fn tick(view: Option<&NSView>) {
    let now = Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match *last {
        None => {
            // The first frame starts the first second: its counts start at zero.
            *last = Some(now);
            reset();
            return;
        }
        Some(at) if now.duration_since(at) < Duration::from_secs(1) => return,
        Some(_) => *last = Some(now),
    }
    drop(last);
    // A commit outside a display frame has no view: it repeats the last census.
    static CENSUS: Mutex<(u64, u64)> = Mutex::new((0, 0));
    let mut census_now = CENSUS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(root) = view.and_then(|v| v.layer()) {
        *census_now = census(&root);
    }
    let (layers, opaque) = *census_now;
    drop(census_now);
    let line = format!(
        "ca-stats draws={} px={} needs={} frame={} contents={} opacity={} bg={} commits={} top={} layers={} opaque={}",
        DRAWS.swap(0, Relaxed),
        PX.swap(0, Relaxed),
        NEEDS.swap(0, Relaxed),
        FRAME.swap(0, Relaxed),
        CONTENTS.swap(0, Relaxed),
        OPACITY.swap(0, Relaxed),
        BG.swap(0, Relaxed),
        COMMITS.swap(0, Relaxed),
        TOP.swap(0, Relaxed),
        layers,
        opaque,
    );
    eprintln!("{line}");
}

fn reset() {
    for counter in [
        &DRAWS, &PX, &NEEDS, &FRAME, &CONTENTS, &OPACITY, &BG, &COMMITS, &TOP,
    ] {
        counter.store(0, Relaxed);
    }
}

/// The layers under `root` (itself included), and how many are opaque.
fn census(root: &CALayer) -> (u64, u64) {
    let (mut layers, mut opaque) = (0, 0);
    walk(root, &mut layers, &mut opaque);
    (layers, opaque)
}

fn walk(layer: &CALayer, layers: &mut u64, opaque: &mut u64) {
    *layers += 1;
    if layer.isOpaque() {
        *opaque += 1;
    }
    // SAFETY: a getter on the main thread; the sublayers stay retained while
    // this walk looks at them.
    if let Some(subs) = unsafe { layer.sublayers() } {
        for sub in subs.iter() {
            walk(&sub, layers, opaque);
        }
    }
}

/// The `CALayer` setters that count. Each does what the setter of the same
/// name does, and counts one of its kind first while [`on`] is set.
///
/// A setter writes only a change: a layer that already holds the value is
/// left alone, as each write is a property Core Animation records and
/// commits. Not the contents: setting an object again, an IOSurface changed
/// in place, shows what changed. A clear of empty contents is skipped.
pub(crate) trait CountedLayer {
    fn counted_set_frame(&self, frame: CGRect);
    fn counted_set_bounds(&self, bounds: CGRect);
    fn counted_set_position(&self, position: CGPoint);
    fn counted_set_opacity(&self, opacity: f32);
    fn counted_set_background_color(&self, color: Option<&CGColor>);
    /// Sets the contents as `CALayer::setContents` does.
    ///
    /// # Safety
    ///
    /// The same as `CALayer::setContents`'s.
    unsafe fn counted_set_contents(&self, contents: Option<&AnyObject>);
    fn counted_set_needs_display(&self);
    fn counted_set_needs_display_in_rect(&self, rect: CGRect);
}

impl CountedLayer for CALayer {
    fn counted_set_frame(&self, frame: CGRect) {
        if self.frame() == frame {
            return;
        }
        count(&FRAME);
        self.setFrame(frame);
    }

    fn counted_set_bounds(&self, bounds: CGRect) {
        if self.bounds() == bounds {
            return;
        }
        count(&FRAME);
        self.setBounds(bounds);
    }

    fn counted_set_position(&self, position: CGPoint) {
        if self.position() == position {
            return;
        }
        count(&FRAME);
        self.setPosition(position);
    }

    fn counted_set_opacity(&self, opacity: f32) {
        if self.opacity() == opacity {
            return;
        }
        count(&OPACITY);
        self.setOpacity(opacity);
    }

    fn counted_set_background_color(&self, color: Option<&CGColor>) {
        if CGColor::equal_to_color(self.backgroundColor().as_deref(), color) {
            return;
        }
        count(&BG);
        self.setBackgroundColor(color);
    }

    unsafe fn counted_set_contents(&self, contents: Option<&AnyObject>) {
        // SAFETY: a getter on the main thread.
        if contents.is_none() && unsafe { self.contents() }.is_none() {
            return;
        }
        count(&CONTENTS);
        // SAFETY: the caller upholds `setContents`'s contract.
        unsafe { self.setContents(contents) };
    }

    fn counted_set_needs_display(&self) {
        count(&NEEDS);
        self.setNeedsDisplay();
    }

    fn counted_set_needs_display_in_rect(&self, rect: CGRect) {
        count(&NEEDS);
        self.setNeedsDisplayInRect(rect);
    }
}
