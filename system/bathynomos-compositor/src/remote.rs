//! The display that another device shows (ADR 0047), beside those of the
//! backend: an output that refreshes by itself, and whose picture is drawn
//! only when the program that sends it asks for one.

use std::time::Instant;

use anyhow::Context;
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::RenderElement;
use smithay::backend::renderer::element::utils::RescaleRenderElement;
use smithay::backend::renderer::{Bind, Color32F, ExportMem, ImportAll, ImportMem, Offscreen};
use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::utils::{Physical, Rectangle, Size, Transform};

use crate::backend::RenderOutcome;
use crate::layout::Layer;
use crate::refresh::{REFRESH_MHZ, next_refresh};
use crate::remote_protocol::Capture;
use crate::retained::Snapshots;
use crate::scene;
use crate::state::{Bathynomos, FrameId, OutputOwner, State};

/// Its name as an output and as a touch screen.
pub const NAME: &str = "Remote-1";

const FORMAT: Fourcc = Fourcc::Xrgb8888;

pub struct RemoteDisplay {
    output: Output,
    size: Size<i32, Physical>,
    /// Follows what the display shows, drawn or not.
    damage: OutputDamageTracker,
    /// Whether something on it has changed since the last capture.
    has_news: bool,
    capture: Option<Capture>,
    /// Whether the last capture could not be drawn, which is logged once.
    is_failing: bool,
    since: Instant,
}

impl RemoteDisplay {
    fn new(size: Size<i32, Physical>) -> RemoteDisplay {
        let output = Output::new(
            NAME.to_owned(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "BathynomOS".into(),
                model: "Remote display".into(),
            },
        );
        let mode = Mode {
            size,
            refresh: REFRESH_MHZ,
        };
        output.add_mode(mode);
        output.set_preferred(mode);
        output.change_current_state(
            Some(mode),
            Some(Transform::Normal),
            Some(Scale::Integer(1)),
            None,
        );
        RemoteDisplay {
            output,
            size,
            damage: OutputDamageTracker::new(size, 1.0, Transform::Normal),
            has_news: false,
            capture: None,
            is_failing: false,
            since: Instant::now(),
        }
    }

    pub fn output(&self) -> &Output {
        &self.output
    }

    /// Notes what the display shows from `frame` on, and draws it for the
    /// capture that waits, if there is one. `B` is what `renderer` draws in.
    pub fn render<R, B>(
        &mut self,
        renderer: &mut R,
        bathynomos: &Bathynomos,
        frame: FrameId,
        layers: &[Layer],
        snapshots: &Snapshots<R>,
        now: Instant,
    ) -> anyhow::Result<RenderOutcome>
    where
        R: ImportAll + ImportMem + Offscreen<B> + Bind<B> + ExportMem,
        R::TextureId: Clone + 'static,
        R::Error: Send + Sync + 'static,
    {
        let elements =
            scene::output_elements(renderer, bathynomos, &self.output, layers, snapshots, now)?;
        let (damage, _) = self.damage.damage_output(1, &elements)?;
        let mut changed = damage.is_some();
        self.has_news |= changed;
        if self.has_news
            && let Some(capture) = self.capture.take()
        {
            let scale = capture.size().to_f64() / self.size.to_f64();
            let elements: Vec<_> = elements
                .into_iter()
                .map(|element| RescaleRenderElement::from_element(element, (0, 0).into(), scale))
                .collect();
            let drawn = draw(renderer, &elements, capture.size(), |picture| {
                capture.write(picture)
            });
            if let Err(error) = &drawn
                && !self.is_failing
            {
                tracing::error!("cannot draw the remote display: {error:#}");
            }
            self.is_failing = drawn.is_err();
            self.has_news = drawn.is_err();
            capture.finish(drawn.is_ok());
            changed = true;
        }
        if !changed {
            return Ok(RenderOutcome::NoDamage);
        }
        let output = self.output.clone();
        let refresh = Timer::from_deadline(next_refresh(self.since, Instant::now()));
        bathynomos
            .loop_handle
            .insert_source(refresh, move |_, _, state| {
                state.bathynomos.frame_done(&output, frame, true);
                TimeoutAction::Drop
            })
            .map_err(|e| e.error)?;
        Ok(RenderOutcome::Submitted)
    }
}

/// Draws `elements` in a picture of `size`, and has `read` read it: rows of
/// pixels in `FORMAT`, the top one first, with nothing between them.
pub fn draw<R, B, E>(
    renderer: &mut R,
    elements: &[E],
    size: Size<i32, Physical>,
    read: impl FnOnce(&[u8]) -> anyhow::Result<()>,
) -> anyhow::Result<()>
where
    R: Offscreen<B> + Bind<B> + ExportMem,
    R::Error: Send + Sync + 'static,
    E: RenderElement<R>,
{
    let area = size.to_logical(1).to_buffer(1, Transform::Normal);
    let mut buffer = renderer
        .create_buffer(FORMAT, area)
        .context("cannot allocate a picture")?;
    let mut framebuffer = renderer.bind(&mut buffer)?;
    OutputDamageTracker::new(size, 1.0, Transform::Normal).render_output(
        renderer,
        &mut framebuffer,
        0,
        elements,
        Color32F::BLACK,
    )?;
    let picture = renderer.copy_framebuffer(&framebuffer, Rectangle::from_size(area), FORMAT)?;
    read(renderer.map_texture(&picture)?)
}

impl State {
    /// Connects the remote display, with its touch screen.
    pub fn connect_remote_display(&mut self, size: Size<i32, Physical>) {
        let remote = RemoteDisplay::new(size);
        let primary = self.bathynomos.primary_output().cloned();
        self.bathynomos
            .add_output(OutputOwner::Remote, remote.output.clone(), false);
        self.remote = Some(remote);
        self.bathynomos.outputs_changed(primary.as_ref());
        self.touch_screen_added(NAME, Some(NAME));
    }

    /// Disconnects the remote display: its touches are cancelled and the
    /// screen of the game goes to another output.
    pub fn disconnect_remote_display(&mut self) {
        let Some(remote) = self.remote.take() else {
            return;
        };
        self.touch_screen_removed(NAME);
        let primary = self.bathynomos.primary_output().cloned();
        self.bathynomos.remove_output(&remote.output);
        self.bathynomos.outputs_changed(primary.as_ref());
    }

    /// Has the next picture of the remote display drawn for `capture`;
    /// false if another capture waits already.
    pub fn capture_remote_display(&mut self, capture: Capture) -> bool {
        let Some(remote) = &mut self.remote else {
            return true;
        };
        if remote.capture.is_some() {
            return false;
        }
        remote.capture = Some(capture);
        self.bathynomos.queue_redraw(&remote.output);
        true
    }
}
