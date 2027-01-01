#include "bathynomos-media-pages/chip.h"

#include "bathynomos-media-pages/src/screen.cxx.h"

#include <QtCore/QByteArrayList>
#include <QtGui/QOpenGLContext>
#include <QtGui/QOpenGLFunctions>
#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGRendererInterface>

#if QT_CONFIG(egl)
#define EGL_NO_X11
#include <EGL/egl.h>
#include <EGL/eglext.h>

#include <array>
#include <vector>
#endif

namespace bathynomos::media {

#if QT_CONFIG(egl)

namespace {

using ImageToTexture = void (*)(GLenum target, EGLImageKHR image);

// What EGL calls the parts of each plane.
struct PlaneNames
{
    EGLint file, offset, pitch, modifierLow, modifierHigh;
};

constexpr std::array<PlaneNames, 4> planeNames = { {
    { EGL_DMA_BUF_PLANE0_FD_EXT, EGL_DMA_BUF_PLANE0_OFFSET_EXT, EGL_DMA_BUF_PLANE0_PITCH_EXT,
      EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT, EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT },
    { EGL_DMA_BUF_PLANE1_FD_EXT, EGL_DMA_BUF_PLANE1_OFFSET_EXT, EGL_DMA_BUF_PLANE1_PITCH_EXT,
      EGL_DMA_BUF_PLANE1_MODIFIER_LO_EXT, EGL_DMA_BUF_PLANE1_MODIFIER_HI_EXT },
    { EGL_DMA_BUF_PLANE2_FD_EXT, EGL_DMA_BUF_PLANE2_OFFSET_EXT, EGL_DMA_BUF_PLANE2_PITCH_EXT,
      EGL_DMA_BUF_PLANE2_MODIFIER_LO_EXT, EGL_DMA_BUF_PLANE2_MODIFIER_HI_EXT },
    { EGL_DMA_BUF_PLANE3_FD_EXT, EGL_DMA_BUF_PLANE3_OFFSET_EXT, EGL_DMA_BUF_PLANE3_PITCH_EXT,
      EGL_DMA_BUF_PLANE3_MODIFIER_LO_EXT, EGL_DMA_BUF_PLANE3_MODIFIER_HI_EXT },
} };

template <typename Function>
Function function(const QOpenGLContext &context, const char *name)
{
    return reinterpret_cast<Function>(context.getProcAddress(name));
}

// Without one where the window is not drawn with EGL.
EGLDisplay displayOf(const QOpenGLContext &context)
{
    const auto *egl = context.nativeInterface<QNativeInterface::QEGLContext>();
    return egl == nullptr ? EGL_NO_DISPLAY : egl->display();
}

bool hasExtensions(const QOpenGLContext &context, EGLDisplay display,
                   std::initializer_list<const char *> needed)
{
    const auto query = function<PFNEGLQUERYSTRINGPROC>(context, "eglQueryString");
    if (query == nullptr) {
        return false;
    }
    const QByteArrayList there = QByteArray(query(display, EGL_EXTENSIONS)).split(' ');
    return std::all_of(needed.begin(), needed.end(),
                       [&there](const char *name) { return there.contains(name); });
}

} // namespace

QString chipOf(const QQuickWindow &window)
{
    const QOpenGLContext *context = QOpenGLContext::currentContext();
    if (context == nullptr
        || window.rendererInterface()->graphicsApi() != QSGRendererInterface::OpenGL
        || !context->hasExtension("GL_OES_EGL_image")) {
        return {};
    }
    EGLDisplay display = displayOf(*context);
    if (display == EGL_NO_DISPLAY
        || !hasExtensions(*context, display,
                          { "EGL_EXT_image_dma_buf_import",
                            "EGL_EXT_image_dma_buf_import_modifiers" })) {
        return {};
    }
    const auto queryDisplay =
        function<PFNEGLQUERYDISPLAYATTRIBEXTPROC>(*context, "eglQueryDisplayAttribEXT");
    const auto queryDevice =
        function<PFNEGLQUERYDEVICESTRINGEXTPROC>(*context, "eglQueryDeviceStringEXT");
    EGLAttrib device = 0;
    if (queryDisplay == nullptr || queryDevice == nullptr
        || queryDisplay(display, EGL_DEVICE_EXT, &device) != EGL_TRUE) {
        return {};
    }
    return QString::fromUtf8(
        queryDevice(reinterpret_cast<EGLDeviceEXT>(device), EGL_DRM_RENDER_NODE_FILE_EXT));
}

std::unique_ptr<ChipTexture> ChipTexture::of(const Shown &picture, QQuickWindow &window)
{
    QOpenGLContext *context = QOpenGLContext::currentContext();
    EGLDisplay display = context == nullptr ? EGL_NO_DISPLAY : displayOf(*context);
    if (display == EGL_NO_DISPLAY) {
        return nullptr;
    }
    const auto createImage = function<PFNEGLCREATEIMAGEKHRPROC>(*context, "eglCreateImageKHR");
    const auto destroyImage = function<PFNEGLDESTROYIMAGEKHRPROC>(*context, "eglDestroyImageKHR");
    const auto draw = function<ImageToTexture>(*context, "glEGLImageTargetTexture2DOES");
    if (createImage == nullptr || destroyImage == nullptr || draw == nullptr) {
        return nullptr;
    }
    const QSize size(static_cast<int>(picture.width()), static_cast<int>(picture.height()));
    std::vector<EGLint> attributes = { EGL_WIDTH,
                                       size.width(),
                                       EGL_HEIGHT,
                                       size.height(),
                                       EGL_LINUX_DRM_FOURCC_EXT,
                                       static_cast<EGLint>(picture.format()) };
    const auto planes = picture.planes();
    for (std::size_t place = 0; place < planes.size() && place < planeNames.size(); ++place) {
        const auto &plane = planes[place];
        const PlaneNames &names = planeNames.at(place);
        attributes.insert(attributes.end(),
                          { names.file, plane.file, names.offset, static_cast<EGLint>(plane.offset),
                            names.pitch, static_cast<EGLint>(plane.pitch) });
        if (picture.has_modifier()) {
            const std::uint64_t modifier = picture.modifier();
            attributes.insert(attributes.end(),
                              { names.modifierLow, static_cast<EGLint>(modifier & 0xffffffff),
                                names.modifierHigh, static_cast<EGLint>(modifier >> 32) });
        }
    }
    attributes.push_back(EGL_NONE);
    EGLImageKHR image = createImage(display, EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT, nullptr,
                                    attributes.data());
    if (image == EGL_NO_IMAGE_KHR) {
        return nullptr;
    }
    QOpenGLFunctions *gl = context->functions();
    GLuint name = 0;
    gl->glGenTextures(1, &name);
    std::unique_ptr<ChipTexture> made(new ChipTexture(name));
    gl->glBindTexture(GL_TEXTURE_2D, name);
    while (gl->glGetError() != GL_NO_ERROR) { }
    draw(GL_TEXTURE_2D, image);
    const bool isDrawn = gl->glGetError() == GL_NO_ERROR;
    gl->glBindTexture(GL_TEXTURE_2D, 0);
    // The texture keeps the memory.
    destroyImage(display, image);
    if (!isDrawn) {
        return nullptr;
    }
    made->m_texture.reset(QNativeInterface::QSGOpenGLTexture::fromNative(
        name, &window, size, QQuickWindow::TextureIsOpaque));
    return made->m_texture == nullptr ? nullptr : std::move(made);
}

#else

QString chipOf(const QQuickWindow & /*window*/)
{
    return {};
}

std::unique_ptr<ChipTexture> ChipTexture::of(const Shown & /*picture*/, QQuickWindow & /*window*/)
{
    return nullptr;
}

#endif

ChipTexture::~ChipTexture()
{
    m_texture.reset();
    // Without a context, they are gone with it.
    if (QOpenGLContext *context = QOpenGLContext::currentContext()) {
        context->functions()->glDeleteTextures(1, &m_name);
    }
}

} // namespace bathynomos::media
