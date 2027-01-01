import QtQuick
import QtQuick.Shapes
import BathynomOS.Design

// The woodlouse of the logo as it walks in and rolls up, before it is a `LogoBall`. Its
// origin is on the ground, under the middle of its body.
Item {
    id: root

    // The height of the capitals of the name that it joins.
    required property real size
    // How it stands: walking at 0, then from 1 the poses in which it rolls up, its eye
    // shut.
    property int pose: 0
    // How long it has walked, in seconds.
    property real walked: 0
    property real shut: 0
    property color color: Tokens.textPrimary
    property real bodyOpacity: 1
    property real eyeOpacity: 1

    component Limbs: ShapePath {
        id: limbs

        required property string path

        fillColor: "transparent"
        strokeColor: root.color
        capStyle: ShapePath.RoundCap
        joinStyle: ShapePath.RoundJoin

        PathSvg {
            path: limbs.path
        }
    }

    Item {
        scale: root.size / Logo.height
        transformOrigin: Item.TopLeft

        Shape {
            preferredRendererType: Shape.CurveRenderer
            opacity: root.bodyOpacity
            visible: opacity > 0

            ShapePath {
                fillColor: root.color
                strokeWidth: -1

                PathSvg {
                    path: root.pose > 0 ? Logo.curl(root.pose) : Logo.walking(root.shut)
                }
            }
        }

        Shape {
            preferredRendererType: Shape.CurveRenderer
            opacity: root.bodyOpacity
            visible: opacity > 0 && root.pose === 0

            Limbs {
                path: Logo.legs(root.walked)
                strokeWidth: Logo.legWidth
            }
            Limbs {
                path: Logo.antennae
                strokeWidth: Logo.antennaWidth
            }
        }

        Shape {
            preferredRendererType: Shape.CurveRenderer
            opacity: root.eyeOpacity
            visible: opacity > 0 && root.pose === 0

            ShapePath {
                fillColor: Logo.eyeColor
                strokeWidth: -1

                PathSvg {
                    path: Logo.walkingEye(root.shut)
                }
            }
        }
    }
}
