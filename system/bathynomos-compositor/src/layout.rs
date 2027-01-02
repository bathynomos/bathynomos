//! Where each toplevel goes and what each output shows, from the roles of
//! `bathynomos-shell-v1`, the screens of `bathynomos-game-v1` and the stage.
//!
//! Every output shows, from bottom to top: the compositor's image, the
//! foreground (cross-faded during a transition), on the primary output the
//! keyboard over a program, the dimming layer, then on the primary output
//! overlays and notices. A retained frame (ADR 0017) is
//! the home of its output until a live home replaces it, whether or not the
//! shell is bound. Output 0 is the primary output; the others follow in
//! connection order.

use std::time::Instant;

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle, Size};

use crate::retained::ToplevelId;
use crate::stage::{Crossfade, Foreground, Stage};

/// Opacity of the dimming layer over the home of an output that a
/// single-screen game leaves unused.
pub const IDLE_OUTPUT_DIM: f32 = 0.6;

/// What a toplevel is, as far as placement is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    /// Home screen of an output.
    Home {
        output: usize,
    },
    /// Home screen of an output that is gone: that of the primary output
    /// while it has no other.
    StrayHome,
    /// The on-screen keyboard over the program in front.
    Keyboard,
    Overlay,
    Notice,
    /// Screen 0 or 1 of a game, its size in the console's pixels if the game
    /// told it, and how the player arranged both.
    Game {
        instance_id: String,
        screen: u32,
        size: Option<(u32, u32)>,
        /// The automatic layout leaves it out.
        optional: bool,
        arrangement: Arrangement,
    },
    /// Never shown: a shell toplevel without a role, or an untrusted client.
    Hidden,
}

impl Role {
    /// The output this role is the home of, if it is one.
    pub fn home_output(&self) -> Option<usize> {
        match self {
            Role::Home { output } => Some(*output),
            Role::StrayHome => Some(0),
            Role::Keyboard | Role::Overlay | Role::Notice | Role::Game { .. } | Role::Hidden => {
                None
            }
        }
    }
}

/// A toplevel known to the layout: its role, whether it has a buffer, and
/// its opacity, below 1 while a home fades in.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub role: Role,
    pub mapped: bool,
    pub opacity: f32,
}

/// A retained frame, as far as the layout is concerned: the toplevel whose
/// snapshot it shows, and where that toplevel was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retained {
    pub toplevel: ToplevelId,
    pub output: usize,
    pub rect: Rectangle<i32, Logical>,
}

/// One layer of an output, bottom to top.
#[derive(Debug, Clone, PartialEq)]
pub enum Layer {
    /// Toplevel `window` (an index into the entries) at `rect`, relative to
    /// the output, with `alpha` as opacity.
    Window {
        window: usize,
        rect: Rectangle<i32, Logical>,
        alpha: f32,
    },
    /// The snapshot of `toplevel` at `rect`, relative to the output, with
    /// `alpha` as opacity.
    Retained {
        toplevel: ToplevelId,
        rect: Rectangle<i32, Logical>,
        alpha: f32,
    },
    /// Black over the whole output with `alpha` as opacity.
    Dim { alpha: f32 },
    /// The picture of the pointer of the program in front, which
    /// [`arrange`] leaves out.
    Cursor(Cursor),
}

/// The picture of the pointer: `surface` at `scale`, with its corner at
/// `origin` of the output.
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    pub surface: WlSurface,
    pub origin: Point<i32, Logical>,
    pub scale: f64,
}

/// The rectangle of a toplevel, relative to the output it is placed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub output: usize,
    pub rect: Rectangle<i32, Logical>,
    /// Not for a screen that the player left out: it keeps its place.
    pub shown: bool,
}

/// How a toplevel's picture is drawn in its place: at `scale`, with the
/// corner of its window geometry at `origin`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    pub origin: Point<i32, Logical>,
    pub scale: f64,
}

/// Fits a picture of `size` in `place`. One of another size, the last frame
/// a client drew before its place changed or a game window that chose its own
/// size, is scaled to the largest size that keeps its shape, and centred.
pub fn fit(size: Size<i32, Logical>, place: Rectangle<i32, Logical>) -> Fit {
    if size == place.size || size.is_empty() {
        return Fit {
            origin: place.loc,
            scale: 1.0,
        };
    }
    let scale = f64::min(
        f64::from(place.size.w) / f64::from(size.w),
        f64::from(place.size.h) / f64::from(size.h),
    );
    centre(size, scale, place)
}

/// The size at which a game that is offered at most `height` lines sees a place of `size`: of
/// the same shape, so that its picture fills the place.
pub fn offered(size: Size<i32, Logical>, height: Option<u32>) -> Size<i32, Logical> {
    let height = height
        .and_then(|height| i32::try_from(height).ok())
        .filter(|&height| height > 0 && height < size.h);
    let Some(height) = height else {
        return size;
    };
    let width = f64::from(size.w) * f64::from(height) / f64::from(size.h);
    // Even, as the widths of displays are.
    let width = 2 * (width / 2.0).round() as i32;
    (width.max(2), height).into()
}

/// Fits a dialog of `size` over its main window, of size `main` in the same
/// `place`: at the scale of that window, so that both read as one picture,
/// or smaller if it would not fit.
pub fn fit_dialog(
    size: Size<i32, Logical>,
    main: Size<i32, Logical>,
    place: Rectangle<i32, Logical>,
) -> Fit {
    let main = fit(main, place);
    let alone = fit(size, place);
    if alone.scale < main.scale {
        alone
    } else {
        centre(size, main.scale, place)
    }
}

/// A picture of `size` at `scale` in the middle of `place`.
fn centre(size: Size<i32, Logical>, scale: f64, place: Rectangle<i32, Logical>) -> Fit {
    let shown: Size<i32, Logical> = size.to_f64().upscale(scale).to_i32_round();
    let margin = place.size - shown;
    Fit {
        origin: place.loc + Point::from((margin.w / 2, margin.h / 2)),
        scale,
    }
}

/// How the two screens of a game share one output. The first is the one the player chose.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScreenLayout {
    /// Along the longer side of the output, or the first alone when a screen is optional.
    #[default]
    Automatic,
    SideBySide,
    Stacked,
    LargeAndSmall,
    /// The first alone.
    Single,
}

/// How the player arranged the two screens of a game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Arrangement {
    /// On one output.
    pub layout: ScreenLayout,
    /// The first screen on one output.
    pub first_together: u32,
    /// The screen on the primary output, of several.
    pub first_apart: u32,
}

impl Arrangement {
    /// The screen that the primary output, of `outputs`, shows or shows first.
    pub fn main_screen(self, outputs: usize) -> u32 {
        if outputs > 1 {
            self.first_apart
        } else {
            self.first_together
        }
    }
}

/// The two screens of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DualScreen {
    pub arrangement: Arrangement,
    /// Of screen 0, then of screen 1, in the console's pixels.
    pub sizes: [(u32, u32); 2],
}

/// Where a toplevel goes. The screens of a game are each on an output, or
/// both on the primary output when it is alone, as `dual` says for a
/// dual-screen game; it is none for a game of one screen, which has the
/// primary output.
pub fn place(
    role: &Role,
    outputs: &[Size<i32, Logical>],
    dual: Option<DualScreen>,
) -> Option<Placement> {
    let primary = *outputs.first()?;
    let full = |output: usize, size: Size<i32, Logical>| Placement {
        output,
        rect: Rectangle::from_size(size),
        shown: true,
    };
    match role {
        Role::Home { output } => outputs.get(*output).map(|&size| full(*output, size)),
        Role::StrayHome | Role::Keyboard | Role::Overlay | Role::Notice => Some(full(0, primary)),
        Role::Game { screen, .. } => {
            let Some(DualScreen { arrangement, sizes }) = dual else {
                return Some(full(0, primary));
            };
            let main = arrangement.main_screen(outputs.len());
            let first = *screen == main;
            Some(match outputs.get(1) {
                Some(&second) if !first => full(1, second),
                Some(_) => full(0, primary),
                None => {
                    let [upper, lower] = sizes;
                    let sizes = if main == 0 {
                        [upper, lower]
                    } else {
                        [lower, upper]
                    };
                    share(primary, arrangement.layout, sizes, first)
                }
            })
        }
        Role::Hidden => None,
    }
}

/// The part of the only output, of `size`, that `layout` gives to the first
/// screen of a game, or to the other. `screens` are their sizes, in that order.
fn share(
    size: Size<i32, Logical>,
    layout: ScreenLayout,
    screens: [(u32, u32); 2],
    first: bool,
) -> Placement {
    let wide = size.w >= size.h;
    let (w, h) = (size.w, size.h);
    let (x, y, w, h) = match (layout, first) {
        (ScreenLayout::Automatic, _) => {
            let layout = if wide {
                ScreenLayout::SideBySide
            } else {
                ScreenLayout::Stacked
            };
            return share(size, layout, screens, first);
        }
        (ScreenLayout::SideBySide, _) => at_one_scale((w, h), screens, first),
        (ScreenLayout::Stacked, _) => {
            let turned = screens.map(|(width, height)| (height, width));
            let (y, x, h, w) = at_one_scale((h, w), turned, first);
            (x, y, w, h)
        }
        // A 4:3 screen fills three quarters of a 16:9 output.
        (ScreenLayout::LargeAndSmall, true) if wide => (0, 0, w - w / 4, h),
        (ScreenLayout::LargeAndSmall, false) if wide => (w - w / 4, 0, w / 4, h),
        (ScreenLayout::LargeAndSmall, true) => (0, 0, w, h - h / 4),
        (ScreenLayout::LargeAndSmall, false) => (0, h - h / 4, w, h / 4),
        (ScreenLayout::Single, _) => (0, 0, w, h),
    };
    Placement {
        output: 0,
        rect: Rectangle::new((x, y).into(), (w, h).into()),
        shown: first || layout != ScreenLayout::Single,
    }
}

/// The part of an output that goes to the first of two screens in a row, or to
/// the other, for their pictures to be as large as they fit at one scale. All
/// sizes are along the row, then across it.
fn at_one_scale(
    (length, breadth): (i32, i32),
    [first, second]: [(u32, u32); 2],
    is_first: bool,
) -> (i32, i32, i32, i32) {
    let (along, across) = (
        f64::from(first.0) + f64::from(second.0),
        f64::from(first.1.max(second.1)),
    );
    // Each part keeps a pixel, whatever sizes the game told.
    let cut = (f64::from(length) * f64::from(first.0) / along).round() as i32;
    let cut = cut.clamp(1, (length - 1).max(1));
    let (start, end, screen) = if is_first {
        (0, cut, first)
    } else {
        (cut, length, second)
    };
    // Where the breadth limits the scale, a screen with less across would be
    // shown larger than the other in the whole of it.
    let breadth_limits = f64::from(breadth) * along < f64::from(length) * across;
    let taken = if breadth_limits {
        ((f64::from(breadth) * f64::from(screen.1) / across).round() as i32).max(1)
    } else {
        breadth
    };
    (start, (breadth - taken) / 2, end - start, taken)
}

/// The screens of the game `role` is one of, if it has two. They count as
/// equal unless the game told the size of both.
pub fn dual_screen(entries: &[Entry], role: &Role) -> Option<DualScreen> {
    let Role::Game {
        instance_id,
        arrangement,
        ..
    } = role
    else {
        return None;
    };
    let size = |wanted: u32| {
        entries.iter().rev().find_map(|entry| match &entry.role {
            Role::Game {
                instance_id: id,
                screen,
                size,
                ..
            } if id == instance_id && *screen == wanted => *size,
            _ => None,
        })
    };
    let optional = entries.iter().any(|entry| {
        matches!(&entry.role, Role::Game { instance_id: id, optional: true, .. } if id == instance_id)
    });
    let mut arrangement = *arrangement;
    if optional && arrangement.layout == ScreenLayout::Automatic {
        arrangement.layout = ScreenLayout::Single;
    }
    is_dual_screen(entries, instance_id).then(|| DualScreen {
        arrangement,
        sizes: size(0)
            .zip(size(1))
            .map_or([(1, 1); 2], |(upper, lower)| [upper, lower]),
    })
}

/// Whether the game `instance_id` has a screen-1 toplevel.
pub fn is_dual_screen(entries: &[Entry], instance_id: &str) -> bool {
    entries.iter().any(
        |e| matches!(&e.role, Role::Game { instance_id: id, screen: 1, .. } if id == instance_id),
    )
}

/// The role of the toplevels that are the home of `output`.
pub fn home_role(entries: &[Entry], output: usize) -> Role {
    let own = Role::Home { output };
    if output == 0 && !entries.iter().any(|e| e.mapped && e.role == own) {
        Role::StrayHome
    } else {
        own
    }
}

/// The output whose home the mapped toplevel at `index` is, if any.
pub fn shown_home(entries: &[Entry], index: usize) -> Option<usize> {
    let entry = entries.get(index).filter(|entry| entry.mapped)?;
    let output = entry.role.home_output()?;
    (entry.role == home_role(entries, output)).then_some(output)
}

/// Whether a program is in front: the keyboard is over nothing else.
fn is_program(foreground: &Foreground) -> bool {
    matches!(foreground, Foreground::Game(_))
}

/// The keyboard over the program in front, while it is shown.
pub fn shown_keyboard(
    entries: &[Entry],
    foreground: &Foreground,
    shell_bound: bool,
) -> Option<usize> {
    entries
        .iter()
        .rposition(|e| e.mapped && e.role == Role::Keyboard)
        .filter(|_| shell_bound && is_program(foreground))
}

/// The layers of every output, bottom to top, the compositor's image
/// excluded. Shell toplevels are shown only while `shell_bound`; retained
/// frames always are.
pub fn arrange(
    outputs: &[Size<i32, Logical>],
    entries: &[Entry],
    retained: &[Retained],
    stage: &Stage,
    shell_bound: bool,
    now: Instant,
) -> Vec<Vec<Layer>> {
    let crossfade = stage.crossfade(now);
    (0..outputs.len())
        .map(|output| {
            let shown = |foreground: &Foreground| {
                foreground_layers(output, foreground, outputs, entries, retained, shell_bound)
            };
            let mut layers = match &crossfade {
                Some(fade) => cross_fade(shown(fade.from), shown(stage.foreground()), fade),
                None => shown(stage.foreground()),
            };
            if output == 0 && shell_bound && is_program(stage.foreground()) {
                layers.extend(windows_with(entries, |r| *r == Role::Keyboard, outputs));
            }
            let dim = stage.dim(now);
            if dim > 0.0 {
                layers.push(Layer::Dim { alpha: dim });
            }
            if output == 0 && shell_bound {
                for role in [Role::Overlay, Role::Notice] {
                    layers.extend(windows_with(entries, |r| *r == role, outputs));
                }
            }
            layers
        })
        .collect()
}

/// The toplevel that takes the touches at a position of `output`. While an
/// overlay is mapped it is the topmost one, on the primary output, and
/// nothing on the others, which are under it too. Otherwise it is the
/// keyboard over the program where it covers the position, else the topmost
/// toplevel of `foreground` that covers the position, as `covers`
/// tells from its place. Notices take none.
pub fn touch_target(
    output: usize,
    outputs: &[Size<i32, Logical>],
    entries: &[Entry],
    foreground: &Foreground,
    shell_bound: bool,
    covers: impl Fn(usize, Rectangle<i32, Logical>) -> bool,
) -> Option<usize> {
    let overlay = entries
        .iter()
        .rposition(|e| shell_bound && e.mapped && e.role == Role::Overlay);
    if overlay.is_some() {
        return overlay.filter(|_| output == 0);
    }
    let keyboard = shown_keyboard(entries, foreground, shell_bound)
        .filter(|&window| output == 0 && covers(window, Rectangle::from_size(outputs[0])));
    if keyboard.is_some() {
        return keyboard;
    }
    foreground_layers(output, foreground, outputs, entries, &[], shell_bound)
        .into_iter()
        .rev()
        .find_map(|layer| match layer {
            Layer::Window { window, rect, .. } => covers(window, rect).then_some(window),
            Layer::Retained { .. } | Layer::Dim { .. } | Layer::Cursor(_) => None,
        })
}

/// The layers of an output during `fade`, from those it showed to those it
/// will show. Home is on top whether it comes or goes: it hides all under it,
/// so the game it uncovers, whose windows and black are several layers, is
/// opaque and looks as it does alone. An output without a home shows the new
/// layers over the old ones.
fn cross_fade(from: Vec<Layer>, to: Vec<Layer>, fade: &Crossfade<'_>) -> Vec<Layer> {
    let (below, above, opacity) = if *fade.from == Foreground::Home && !from.is_empty() {
        (to, from, 1.0 - fade.progress)
    } else {
        (from, to, fade.progress)
    };
    let above = above.into_iter().map(|layer| layer.faded(opacity));
    below.into_iter().chain(above).collect()
}

/// What `foreground` shows on `output`.
fn foreground_layers(
    output: usize,
    foreground: &Foreground,
    outputs: &[Size<i32, Logical>],
    entries: &[Entry],
    retained: &[Retained],
    shell_bound: bool,
) -> Vec<Layer> {
    let home = |output: usize| {
        let mut layers: Vec<Layer> = retained_on(retained, output).collect();
        if shell_bound {
            let role = home_role(entries, output);
            layers.extend(windows_with(entries, |r| *r == role, outputs));
        }
        layers
    };
    match foreground {
        Foreground::Home => home(output),
        Foreground::Game(instance_id) => {
            let game = windows_with(
                entries,
                |r| matches!(r, Role::Game { instance_id: id, .. } if id == instance_id),
                outputs,
            );
            let mut on_output: Vec<Layer> = game
                .into_iter()
                .filter(|layer| match layer {
                    Layer::Window { window, .. } => entries
                        .get(*window)
                        .and_then(|e| place(&e.role, outputs, dual_screen(entries, &e.role)))
                        .is_some_and(|p| p.output == output),
                    Layer::Retained { .. } | Layer::Dim { .. } | Layer::Cursor(_) => false,
                })
                .collect();
            // Two screens do not always fill the output that they share.
            if outputs.len() == 1 && !on_output.is_empty() && is_dual_screen(entries, instance_id) {
                on_output.insert(0, Layer::Dim { alpha: 1.0 });
            }
            if output == 0 || !on_output.is_empty() {
                on_output
            } else {
                let mut layers = home(output);
                layers.push(Layer::Dim {
                    alpha: IDLE_OUTPUT_DIM,
                });
                layers
            }
        }
    }
}

/// The retained frame of `output`, if it holds one.
fn retained_on(retained: &[Retained], output: usize) -> impl Iterator<Item = Layer> + '_ {
    retained
        .iter()
        .filter(move |r| r.output == output)
        .map(|r| Layer::Retained {
            toplevel: r.toplevel,
            rect: r.rect,
            alpha: 1.0,
        })
}

/// Mapped toplevels whose role satisfies `matches`, in mapping order, but for
/// a screen that the player left out.
fn windows_with(
    entries: &[Entry],
    matches: impl Fn(&Role) -> bool,
    outputs: &[Size<i32, Logical>],
) -> Vec<Layer> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.mapped && matches(&e.role))
        .filter_map(|(window, e)| {
            place(&e.role, outputs, dual_screen(entries, &e.role))
                .filter(|p| p.shown)
                .map(|p| Layer::Window {
                    window,
                    rect: p.rect,
                    alpha: e.opacity,
                })
        })
        .collect()
}

impl Layer {
    fn faded(self, factor: f32) -> Layer {
        match self {
            Layer::Window {
                window,
                rect,
                alpha,
            } => Layer::Window {
                window,
                rect,
                alpha: alpha * factor,
            },
            Layer::Retained {
                toplevel,
                rect,
                alpha,
            } => Layer::Retained {
                toplevel,
                rect,
                alpha: alpha * factor,
            },
            Layer::Dim { alpha } => Layer::Dim {
                alpha: alpha * factor,
            },
            Layer::Cursor(cursor) => Layer::Cursor(cursor),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{TRANSITION, eased_progress};

    fn size(w: i32, h: i32) -> Size<i32, Logical> {
        Size::from((w, h))
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn a_smaller_display_has_the_shape_of_the_real_one() {
        for (real, height, shown) in [
            (size(3840, 2160), 1080, size(1920, 1080)),
            (size(3440, 1440), 1080, size(2580, 1080)),
            (size(1366, 768), 720, size(1280, 720)),
            (size(1280, 800), 800, size(1280, 800)),
            (size(1280, 800), 1080, size(1280, 800)),
        ] {
            assert_eq!(offered(real, Some(height)), shown);
        }
        assert_eq!(offered(size(3840, 2160), None), size(3840, 2160));
    }

    #[test]
    fn a_stray_home_is_the_home_of_the_primary_output_only_without_its_own() {
        let stray = entry(Role::StrayHome);
        let own = entry(Role::Home { output: 0 });
        let other = entry(Role::Home { output: 1 });
        let entries = [stray.clone(), other.clone()];
        assert_eq!(shown_home(&entries, 0), Some(0));
        assert_eq!(shown_home(&entries, 1), Some(1));
        let entries = [stray, own.clone(), other];
        assert_eq!(shown_home(&entries, 0), None);
        assert_eq!(shown_home(&entries, 1), Some(0));
        let unmapped = Entry {
            mapped: false,
            ..own
        };
        assert_eq!(shown_home(&[unmapped], 0), None);
        assert_eq!(shown_home(&[entry(Role::Overlay)], 0), None);
    }

    fn entry(role: Role) -> Entry {
        Entry {
            role,
            mapped: true,
            opacity: 1.0,
        }
    }

    fn game(screen: u32) -> Role {
        Role::Game {
            instance_id: "g".into(),
            screen,
            size: None,
            optional: false,
            arrangement: Arrangement::default(),
        }
    }

    const EQUAL: [(u32, u32); 2] = [(256, 192); 2];
    const UNEQUAL: [(u32, u32); 2] = [(400, 240), (320, 240)];

    const DUAL: Option<DualScreen> = Some(DualScreen {
        arrangement: Arrangement {
            layout: ScreenLayout::Automatic,
            first_together: 0,
            first_apart: 0,
        },
        sizes: EQUAL,
    });

    /// Where screens of these sizes are on the only output, screen 0 first,
    /// with screen `first` the first.
    fn shares(
        sizes: [(u32, u32); 2],
        layout: ScreenLayout,
        first: u32,
        output: Size<i32, Logical>,
    ) -> [Option<Rectangle<i32, Logical>>; 2] {
        let dual = DualScreen {
            arrangement: Arrangement {
                layout,
                first_together: first,
                first_apart: 0,
            },
            sizes,
        };
        [0, 1].map(|screen| {
            place(&game(screen), &[output], Some(dual))
                .filter(|p| p.shown)
                .map(|p| p.rect)
        })
    }

    fn window(window: usize, rect: Rectangle<i32, Logical>) -> Layer {
        Layer::Window {
            window,
            rect,
            alpha: 1.0,
        }
    }

    #[test]
    fn a_picture_of_the_size_of_its_place_is_not_scaled() {
        let place = rect(640, 0, 640, 800);
        for content in [size(640, 800), size(0, 0)] {
            assert_eq!(
                fit(content, place),
                Fit {
                    origin: (640, 0).into(),
                    scale: 1.0
                }
            );
        }
    }

    #[test]
    fn a_picture_of_another_size_fits_centred_with_its_shape_kept() {
        assert_eq!(
            fit(size(1280, 800), rect(0, 0, 1920, 1080)),
            Fit {
                origin: (96, 0).into(),
                scale: 1.35
            }
        );
        assert_eq!(
            fit(size(1920, 1080), rect(0, 0, 1280, 800)),
            Fit {
                origin: (0, 40).into(),
                scale: 1280.0 / 1920.0
            }
        );
        assert_eq!(
            fit(size(1920, 1080), rect(960, 0, 960, 1080)),
            Fit {
                origin: (960, 270).into(),
                scale: 0.5
            }
        );
    }

    #[test]
    fn a_dialog_is_centred_at_the_scale_of_its_main_window() {
        let place = rect(0, 0, 1920, 1080);
        assert_eq!(
            fit_dialog(size(200, 100), size(960, 540), place),
            Fit {
                origin: (760, 440).into(),
                scale: 2.0
            }
        );
        assert_eq!(
            fit_dialog(size(200, 100), size(1920, 1080), place),
            Fit {
                origin: (860, 490).into(),
                scale: 1.0
            }
        );
    }

    #[test]
    fn a_dialog_too_large_for_its_place_is_reduced_to_fit() {
        let place = rect(0, 0, 1920, 1080);
        assert_eq!(
            fit_dialog(size(1920, 1080), size(960, 540), place),
            Fit {
                origin: (0, 0).into(),
                scale: 1.0
            }
        );
    }

    #[test]
    fn screens_go_to_their_outputs_or_side_by_side() {
        let two = [size(1280, 800), size(1920, 1080)];
        let one = [size(1280, 800)];
        assert_eq!(
            place(&game(1), &two, DUAL),
            Some(Placement {
                output: 1,
                rect: rect(0, 0, 1920, 1080),
                shown: true,
            })
        );
        assert_eq!(
            place(&game(0), &two, DUAL).map(|p| p.rect),
            Some(rect(0, 0, 1280, 800))
        );
        assert_eq!(
            place(&game(0), &one, DUAL).map(|p| p.rect),
            Some(rect(0, 0, 640, 800))
        );
        assert_eq!(
            place(&game(1), &one, DUAL).map(|p| p.rect),
            Some(rect(640, 0, 640, 800))
        );
        assert_eq!(
            place(&game(0), &one, None).map(|p| p.rect),
            Some(rect(0, 0, 1280, 800))
        );
        assert_eq!(place(&Role::Overlay, &two, None).map(|p| p.output), Some(0));
        assert_eq!(place(&Role::Home { output: 2 }, &two, None), None);
        assert_eq!(place(&Role::Hidden, &two, None), None);
        assert_eq!(place(&Role::Overlay, &[], None), None);
    }

    #[test]
    fn each_layout_shares_the_only_output() {
        let wide = size(1920, 1080);
        let high = size(800, 1280);
        let shares = |layout, output| shares(EQUAL, layout, 1, output);
        let side_by_side = [Some(rect(960, 0, 960, 1080)), Some(rect(0, 0, 960, 1080))];
        assert_eq!(shares(ScreenLayout::SideBySide, wide), side_by_side);
        assert_eq!(shares(ScreenLayout::Automatic, wide), side_by_side);
        let stacked = [Some(rect(0, 640, 800, 640)), Some(rect(0, 0, 800, 640))];
        assert_eq!(shares(ScreenLayout::Stacked, high), stacked);
        assert_eq!(shares(ScreenLayout::Automatic, high), stacked);
        assert_eq!(
            shares(ScreenLayout::LargeAndSmall, wide),
            [Some(rect(1440, 0, 480, 1080)), Some(rect(0, 0, 1440, 1080))]
        );
        assert_eq!(
            shares(ScreenLayout::LargeAndSmall, high),
            [Some(rect(0, 960, 800, 320)), Some(rect(0, 0, 800, 960))]
        );
        assert_eq!(
            shares(ScreenLayout::Single, wide),
            [None, Some(rect(0, 0, 1920, 1080))]
        );
    }

    #[test]
    fn screens_of_two_sizes_are_shown_at_one_scale() {
        use ScreenLayout::{SideBySide, Stacked};
        let handheld = size(1280, 800);
        let places = |layout, first, output| shares(UNEQUAL, layout, first, output);
        assert_eq!(
            places(SideBySide, 0, handheld),
            [Some(rect(0, 0, 711, 800)), Some(rect(711, 0, 569, 800))]
        );
        assert_eq!(
            places(SideBySide, 1, handheld),
            [Some(rect(569, 0, 711, 800)), Some(rect(0, 0, 569, 800))]
        );
        assert_eq!(
            places(Stacked, 0, handheld),
            [Some(rect(0, 0, 1280, 400)), Some(rect(0, 400, 1280, 400))]
        );
        // In the whole width, the narrower one would be the larger.
        assert_eq!(
            places(Stacked, 0, size(800, 1280)),
            [Some(rect(0, 0, 800, 640)), Some(rect(80, 640, 640, 640))]
        );

        assert_eq!(
            places(Stacked, 1, size(800, 1280)),
            [Some(rect(0, 640, 800, 640)), Some(rect(80, 0, 640, 640))]
        );
        // One less high than the other is centred beside it.
        assert_eq!(
            shares([(400, 240), (400, 120)], SideBySide, 0, size(3000, 600)),
            [
                Some(rect(0, 0, 1500, 600)),
                Some(rect(1500, 150, 1500, 300))
            ]
        );

        for output in [
            handheld,
            size(1920, 1080),
            size(3840, 2160),
            size(3440, 1440),
            size(640, 480),
            size(800, 1280),
            size(1080, 1920),
        ] {
            for (layout, first) in [(SideBySide, 0), (SideBySide, 1), (Stacked, 0), (Stacked, 1)] {
                let sizes = places(layout, first, output)
                    .map(|place| place.map(|place| (place.size.w, place.size.h)));
                let [Some(upper), Some(lower)] = sizes else {
                    panic!("a screen is left out");
                };
                let shown = |(w, h): (i32, i32), (width, height): (u32, u32)| {
                    let scale = f64::min(
                        f64::from(w) / f64::from(width),
                        f64::from(h) / f64::from(height),
                    );
                    scale * f64::from(height)
                };
                let apart = shown(upper, UNEQUAL[0]) - shown(lower, UNEQUAL[1]);
                assert!(apart.abs() < 1.0, "{output:?} {layout:?} {first}: {apart}");
            }
        }
    }

    #[test]
    fn no_screen_is_left_without_a_pixel() {
        let extremes = [(1, 1), (u32::MAX, 1), (1, u32::MAX), (u32::MAX, u32::MAX)];
        for sizes in extremes.iter().flat_map(|a| extremes.map(|b| [*a, b])) {
            for layout in [ScreenLayout::SideBySide, ScreenLayout::Stacked] {
                let output = size(1280, 800);
                let [Some(one), Some(other)] = shares(sizes, layout, 0, output) else {
                    panic!("a screen is left out");
                };
                for place in [one, other] {
                    assert!(place.size.w > 0 && place.size.h > 0, "{sizes:?} {place:?}");
                    assert!(Rectangle::from_size(output).contains_rect(place));
                }
                assert!(!one.overlaps(other), "{sizes:?}");
            }
        }
    }

    #[test]
    fn screens_count_as_equal_until_the_game_told_both_sizes() {
        let sized = |screen, size| {
            entry(Role::Game {
                instance_id: "g".into(),
                screen,
                size,
                optional: false,
                arrangement: Arrangement::default(),
            })
        };
        let sizes = |upper, lower| {
            let entries = [sized(0, upper), sized(1, lower)];
            dual_screen(&entries, &entries[0].role).map(|dual| dual.sizes)
        };
        let [upper, lower] = UNEQUAL;
        assert_eq!(sizes(Some(upper), Some(lower)), Some(UNEQUAL));
        assert_eq!(sizes(None, Some(lower)), Some([(1, 1); 2]));
    }

    #[test]
    fn an_optional_screen_shares_an_output_only_when_the_player_asks() {
        let places = |layout, outputs: &[Size<i32, Logical>]| {
            let entries = [0, 1].map(|screen| {
                entry(Role::Game {
                    instance_id: "g".into(),
                    screen,
                    size: None,
                    optional: screen == 1,
                    arrangement: Arrangement {
                        layout,
                        ..Arrangement::default()
                    },
                })
            });
            entries.each_ref().map(|entry| {
                place(&entry.role, outputs, dual_screen(&entries, &entry.role))
                    .filter(|place| place.shown)
                    .map(|place| (place.output, place.rect))
            })
        };
        let wide = size(1920, 1080);
        let whole = Some((0, rect(0, 0, 1920, 1080)));
        assert_eq!(places(ScreenLayout::Automatic, &[wide]), [whole, None]);
        assert_eq!(
            places(ScreenLayout::LargeAndSmall, &[wide]),
            [
                Some((0, rect(0, 0, 1440, 1080))),
                Some((0, rect(1440, 0, 480, 1080)))
            ]
        );
        assert_eq!(
            places(ScreenLayout::Automatic, &[wide, size(1280, 800)]),
            [whole, Some((1, rect(0, 0, 1280, 800)))]
        );
    }

    #[test]
    fn swapped_screens_trade_outputs() {
        let outputs = [size(1280, 800), size(1920, 1080)];
        let swapped = Some(DualScreen {
            arrangement: Arrangement {
                first_apart: 1,
                ..Arrangement::default()
            },
            sizes: UNEQUAL,
        });
        let output = |screen| place(&game(screen), &outputs, swapped).map(|p| p.output);
        assert_eq!((output(0), output(1)), (Some(1), Some(0)));
    }

    #[test]
    fn touches_go_to_what_is_shown_under_them() {
        let two = [size(1280, 800), size(1920, 1080)];
        let one = [size(1280, 800)];
        let home = Foreground::Home;
        let playing = Foreground::Game("g".into());
        let mut entries = vec![
            entry(Role::Home { output: 0 }),
            entry(Role::Home { output: 1 }),
            entry(game(0)),
            entry(Role::Notice),
            entry(Role::Hidden),
        ];
        let left = Point::from((100.0, 100.0));
        let right = Point::from((1000.0, 100.0));
        let target = |output, position, outputs: &[_], entries: &[_], foreground, bound| {
            touch_target(output, outputs, entries, foreground, bound, |_, place| {
                place.to_f64().contains(position)
            })
        };
        assert_eq!(target(0, left, &two, &entries, &home, true), Some(0));
        assert_eq!(target(1, left, &two, &entries, &home, true), Some(1));
        assert_eq!(target(0, left, &two, &entries, &playing, true), Some(2));
        assert_eq!(target(1, left, &two, &entries, &playing, true), Some(1));
        assert_eq!(target(0, left, &two, &entries, &home, false), None);

        entries.push(entry(game(1)));
        assert_eq!(target(1, left, &two, &entries, &playing, true), Some(5));
        assert_eq!(target(0, left, &one, &entries, &playing, true), Some(2));
        assert_eq!(target(0, right, &one, &entries, &playing, true), Some(5));

        let dialog = [entry(game(0)), entry(game(0))];
        let beside = |position| {
            touch_target(0, &one, &dialog, &playing, true, |index, place| {
                let covered = if index == 1 {
                    rect(900, 0, 200, 200)
                } else {
                    place
                };
                covered.to_f64().contains(position)
            })
        };
        assert_eq!((beside(left), beside(right)), (Some(0), Some(1)));

        entries.insert(0, entry(Role::Overlay));
        assert_eq!(target(0, left, &two, &entries, &playing, true), Some(0));
        assert_eq!(target(1, left, &two, &entries, &playing, true), None);
        assert_eq!(target(0, left, &two, &entries, &playing, false), Some(3));
    }

    #[test]
    fn the_keyboard_is_between_a_program_and_the_dimming() {
        let now = Instant::now();
        let mut stage = Stage::new(now);
        stage.set_dim(0.3, now);
        let later = now + crate::stage::DIM_FADE;
        let one = [size(1280, 800)];
        let place = rect(0, 0, 1280, 800);
        let entries = [
            entry(Role::Keyboard),
            entry(Role::Home { output: 0 }),
            entry(game(0)),
        ];
        let layers = arrange(&one, &entries, &[], &stage, true, later);
        assert_eq!(layers[0], [window(1, place), Layer::Dim { alpha: 0.3 }]);

        stage.show_game("g", true, true, now);
        stage.finish();
        let layers = arrange(&one, &entries, &[], &stage, true, later);
        assert_eq!(
            layers[0],
            [
                window(2, place),
                window(0, place),
                Layer::Dim { alpha: 0.3 }
            ]
        );
        let layers = arrange(&one, &entries, &[], &stage, false, later);
        assert_eq!(layers[0], [window(2, place), Layer::Dim { alpha: 0.3 }]);
    }

    #[test]
    fn an_overlay_on_the_primary_dims_every_output() {
        let now = Instant::now();
        let mut stage = Stage::new(now);
        stage.set_dim(0.3, now);
        let outputs = [size(1280, 800), size(1920, 1080)];
        let entries = [
            entry(Role::Home { output: 0 }),
            entry(Role::Home { output: 1 }),
            entry(Role::Overlay),
            entry(Role::Hidden),
        ];
        let later = now + crate::stage::DIM_FADE;
        let layers = arrange(&outputs, &entries, &[], &stage, true, later);
        assert_eq!(
            layers[0],
            vec![
                window(0, rect(0, 0, 1280, 800)),
                Layer::Dim { alpha: 0.3 },
                window(2, rect(0, 0, 1280, 800)),
            ]
        );
        assert_eq!(
            layers[1],
            vec![window(1, rect(0, 0, 1920, 1080)), Layer::Dim { alpha: 0.3 },]
        );
    }

    #[test]
    fn without_the_shell_only_games_are_shown() {
        let now = Instant::now();
        let stage = Stage::new(now);
        let entries = [entry(Role::Home { output: 0 }), entry(Role::Notice)];
        let layers = arrange(&[size(800, 600)], &entries, &[], &stage, false, now);
        assert_eq!(layers, vec![Vec::new()]);
    }

    #[test]
    fn a_single_screen_game_dims_the_other_output() {
        let now = Instant::now();
        let mut stage = Stage::new(now);
        stage.show_game("g", true, true, now);
        let entries = [
            entry(Role::Home { output: 0 }),
            entry(Role::Home { output: 1 }),
            entry(game(0)),
        ];
        let outputs = [size(1280, 800), size(1920, 1080)];
        stage.finish();
        let layers = arrange(&outputs, &entries, &[], &stage, true, now + TRANSITION);
        assert_eq!(layers[0], vec![window(2, rect(0, 0, 1280, 800))]);
        assert_eq!(
            layers[1],
            vec![
                window(1, rect(0, 0, 1920, 1080)),
                Layer::Dim {
                    alpha: IDLE_OUTPUT_DIM
                }
            ]
        );
    }

    #[test]
    fn a_dual_screen_game_takes_both_outputs() {
        let now = Instant::now();
        let mut stage = Stage::new(now);
        stage.show_game("g", true, true, now);
        let entries = [
            entry(Role::Home { output: 1 }),
            entry(game(0)),
            entry(game(1)),
        ];
        let outputs = [size(1280, 800), size(1920, 1080)];
        stage.finish();
        let layers = arrange(&outputs, &entries, &[], &stage, true, now + TRANSITION);
        assert_eq!(layers[0], vec![window(1, rect(0, 0, 1280, 800))]);
        assert_eq!(layers[1], vec![window(2, rect(0, 0, 1920, 1080))]);
    }

    /// The windows of the primary output, bottom to top, with their opacity.
    fn windows(entries: &[Entry], stage: &Stage, now: Instant) -> Vec<(usize, f32)> {
        arrange(&[size(1280, 800)], entries, &[], stage, true, now)[0]
            .iter()
            .map(|layer| match layer {
                Layer::Window { window, alpha, .. } => (*window, *alpha),
                other => panic!("unexpected layer {other:?}"),
            })
            .collect()
    }

    #[test]
    fn home_fades_over_the_opaque_game_both_ways() {
        let now = Instant::now();
        let quarter = eased_progress(now, now + TRANSITION / 4, TRANSITION);
        let mut stage = Stage::new(now);
        let entries = [entry(Role::Home { output: 0 }), entry(game(0))];
        stage.show_game("g", true, true, now);
        assert_eq!(
            windows(&entries, &stage, now + TRANSITION / 4),
            [(1, 1.0), (0, 1.0 - quarter)]
        );

        stage.finish();
        stage.show_home(now);
        assert_eq!(
            windows(&entries, &stage, now + TRANSITION / 4),
            [(1, 1.0), (0, quarter)]
        );
    }

    #[test]
    fn a_game_fades_in_where_there_is_no_home() {
        let now = Instant::now();
        let quarter = eased_progress(now, now + TRANSITION / 4, TRANSITION);
        let mut stage = Stage::new(now);
        stage.show_game("g", true, true, now);
        assert_eq!(
            windows(&[entry(game(0))], &stage, now + TRANSITION / 4),
            [(0, quarter)]
        );
    }

    fn retained(output: usize, rect: Rectangle<i32, Logical>) -> Retained {
        Retained {
            toplevel: ToplevelId::default(),
            output,
            rect,
        }
    }

    fn retained_layer(frame: &Retained) -> Layer {
        Layer::Retained {
            toplevel: frame.toplevel,
            rect: frame.rect,
            alpha: 1.0,
        }
    }

    #[test]
    fn a_retained_frame_is_the_home_of_its_output_without_the_shell() {
        let now = Instant::now();
        let stage = Stage::new(now);
        let outputs = [size(1280, 800), size(1920, 1080)];
        let second = retained(1, rect(0, 0, 1920, 1080));
        let layers = arrange(
            &outputs,
            &[],
            std::slice::from_ref(&second),
            &stage,
            false,
            now,
        );
        assert_eq!(layers[0], Vec::new());
        assert_eq!(layers[1], vec![retained_layer(&second)]);
    }

    #[test]
    fn a_retained_frame_lies_under_the_live_home() {
        let now = Instant::now();
        let stage = Stage::new(now);
        let full = rect(0, 0, 800, 600);
        let home = retained(0, full);
        let entries = [entry(Role::Home { output: 0 })];
        let layers = arrange(
            &[size(800, 600)],
            &entries,
            std::slice::from_ref(&home),
            &stage,
            true,
            now,
        );
        assert_eq!(layers, vec![vec![retained_layer(&home), window(0, full)]]);
    }

    #[test]
    fn a_home_that_fades_in_shows_what_was_there_through_it() {
        let now = Instant::now();
        let stage = Stage::new(now);
        let full = rect(0, 0, 800, 600);
        let frame = retained(0, full);
        let entries = [Entry {
            opacity: 0.5,
            ..entry(Role::Home { output: 0 })
        }];
        let layers = arrange(
            &[size(800, 600)],
            &entries,
            std::slice::from_ref(&frame),
            &stage,
            true,
            now,
        );
        let home = Layer::Window {
            window: 0,
            rect: full,
            alpha: 0.5,
        };
        assert_eq!(layers, vec![vec![retained_layer(&frame), home]]);
    }

    #[test]
    fn a_retained_frame_shows_dimmed_on_the_output_a_game_leaves_unused() {
        let now = Instant::now();
        let mut stage = Stage::new(now);
        stage.show_game("g", true, true, now);
        stage.finish();
        let second = retained(1, rect(0, 0, 1920, 1080));
        let entries = [entry(game(0))];
        let outputs = [size(1280, 800), size(1920, 1080)];
        let layers = arrange(
            &outputs,
            &entries,
            std::slice::from_ref(&second),
            &stage,
            false,
            now + TRANSITION,
        );
        assert_eq!(
            layers[1],
            vec![
                retained_layer(&second),
                Layer::Dim {
                    alpha: IDLE_OUTPUT_DIM
                }
            ]
        );
    }

    #[test]
    fn unmapped_toplevels_are_not_shown() {
        let now = Instant::now();
        let stage = Stage::new(now);
        let entries = [Entry {
            role: Role::Home { output: 0 },
            mapped: false,
            opacity: 1.0,
        }];
        let layers = arrange(&[size(800, 600)], &entries, &[], &stage, true, now);
        assert_eq!(layers, vec![Vec::new()]);
    }
}
