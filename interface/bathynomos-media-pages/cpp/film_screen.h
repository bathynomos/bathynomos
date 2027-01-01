#pragma once

#include <QtCore/QObject>
#include <QtCore/QPointer>
#include <QtCore/QVariant>
#include <QtGui/QImage>
#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>

#include <memory>

#include "rust/cxx.h"

namespace bathynomos::media {

struct Shown;

// The picture of a film that is to be seen now. Only the thread of the views uses it.
class FilmScreen : public QObject
{
    Q_OBJECT

public:
    const QImage &picture() const { return m_picture; }
    // The program that draws the film has the picture before back once no view shows it.
    void show(::rust::Box<Shown> picture);
    void clear();
    // For a property of the views.
    QVariant object();

Q_SIGNALS:
    void changed();

private:
    QImage m_picture;
};

std::unique_ptr<FilmScreen> newFilmScreen();

// What is on a screen, over the whole of the item.
class FilmPicture : public QQuickItem
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QObject *screen READ screen WRITE setScreen NOTIFY screenChanged REQUIRED)

public:
    explicit FilmPicture(QQuickItem *parent = nullptr);

    QObject *screen() const { return m_screen; }
    void setScreen(QObject *screen);

Q_SIGNALS:
    void screenChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *node, UpdatePaintNodeData *data) override;

private:
    QPointer<FilmScreen> m_screen;
    // Of the picture that the node has.
    qint64 m_drawn = 0;
};

} // namespace bathynomos::media
