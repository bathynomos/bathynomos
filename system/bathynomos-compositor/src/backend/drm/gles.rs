//! EGL display and OpenGL ES renderer creation on a GBM device.
//!
//! Smithay marks both constructors `unsafe`; this module is the only place
//! that calls them.
#![allow(unsafe_code)]

use anyhow::Context;
use smithay::backend::allocator::gbm::GbmDevice;
use smithay::backend::drm::DrmDeviceFd;
use smithay::backend::egl::{EGLContext, EGLDisplay};
use smithay::backend::renderer::gles::GlesRenderer;

/// Creates a GLES renderer that draws into buffers of `gbm`.
pub fn renderer(gbm: &GbmDevice<DrmDeviceFd>) -> anyhow::Result<GlesRenderer> {
    // SAFETY: the compositor creates EGL displays only through smithay, so no
    // foreign code can terminate the display smithay tracks for this device.
    let display =
        unsafe { EGLDisplay::new(gbm.clone()) }.context("cannot create an EGL display")?;
    let context = EGLContext::new(&display).context("cannot create an EGL context")?;
    // SAFETY: the context was just created on this thread and is not current
    // on any other thread; the renderer becomes its only user.
    unsafe { GlesRenderer::new(context) }.context("cannot create the OpenGL ES renderer")
}

#[cfg(test)]
mod tests {
    use smithay::backend::egl::EGLDevice;
    use smithay::backend::renderer::Color32F;
    use smithay::backend::renderer::element::Kind;
    use smithay::backend::renderer::element::solid::{SolidColorBuffer, SolidColorRenderElement};
    use smithay::backend::renderer::gles::GlesTexture;
    use smithay::utils::Size;

    use super::*;
    use crate::remote;

    /// Mesa's renderer on the processor, which needs no device.
    fn software() -> anyhow::Result<GlesRenderer> {
        let device = EGLDevice::enumerate()?
            .find(EGLDevice::is_software)
            .context("EGL has no software device")?;
        // SAFETY: as in `renderer`.
        let display = unsafe { EGLDisplay::new(device) }?;
        let context = EGLContext::new(&display)?;
        // SAFETY: as in `renderer`.
        Ok(unsafe { GlesRenderer::new(context) }?)
    }

    #[test]
    fn a_picture_for_another_device_is_read_from_its_top_row() -> anyhow::Result<()> {
        let top = SolidColorBuffer::new((8, 2), Color32F::new(1.0, 0.0, 0.0, 1.0));
        let top = SolidColorRenderElement::from_buffer(&top, (0, 0), 1.0, 1.0, Kind::Unspecified);
        remote::draw::<_, GlesTexture, _>(&mut software()?, &[top], Size::from((8, 6)), |picture| {
            assert_eq!(picture.len(), 4 * 8 * 6);
            let (rows, _) = picture.as_chunks::<4>();
            for (index, [blue, green, red, _]) in rows.iter().enumerate() {
                let expected = if index < 2 * 8 { [0, 0, 255] } else { [0; 3] };
                assert_eq!([*blue, *green, *red], expected, "pixel {index}");
            }
            Ok(())
        })
    }
}
