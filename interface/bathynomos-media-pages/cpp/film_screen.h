#pragma once

#include <QtCore/QObject>
#include <QtCore/QPointer>
#include <QtCore/QVariant>
#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>

#include <memory>

#include "rust/cxx.h"

namespace bathynomos::media {

struct Listener;
struct Shown;

// The picture of a film that is to be seen now. Only the thread of the views uses it.
class FilmScreen : public QObject
{
    Q_OBJECT

public:
    explicit FilmScreen(::rust::Box<Listener> listener);
    ~FilmScreen() override;

    // None while there is nothing to see.
    const std::shared_ptr<::rust::Box<Shown>> &picture() const { return m_picture; }
    const Listener &listener() const { return *m_listener; }
    // The program that draws the film has the picture before back once no view shows it.
    void show(::rust::Box<Shown> picture);
    void clear();
    // For a property of the views.
    QVariant object();

Q_SIGNALS:
    void changed();

private:
    ::rust::Box<Listener> m_listener;
    std::shared_ptr<::rust::Box<Shown>> m_picture;
};

std::unique_ptr<FilmScreen> newFilmScreen(::rust::Box<Listener> listener);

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
    void itemChange(ItemChange change, const ItemChangeData &data) override;
    QSGNode *updatePaintNode(QSGNode *node, UpdatePaintNodeData *data) override;

private:
    // Tells the screen which chip draws the window, once it is known.
    void lookForChip();

    QPointer<FilmScreen> m_screen;
};

} // namespace bathynomos::media
