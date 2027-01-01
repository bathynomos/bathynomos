# Sheets of controllers

A sheet lists the controls of a controller or a handheld console that BathynomOS has
no drawing of, and where they are. The page that changes the
[buttons of a game](../docs/design/content.md#buttons-of-a-game) shows the machine
from it, as simple shapes, and offers its buttons
([ADR 0071](../docs/adr/0071-the-controls-a-machine-has.md)).

A sheet is a TOML file, `/usr/share/bathynomos/controllers/<name>.toml`. The udev
property `BATHYNOMOS_CONTROLLER_SHEET` of the devices of a controller holds
`<name>`: the image sets it in
`/usr/lib/udev/hwdb.d/70-bathynomos-button-labels.hwdb`, or in a udev rule for
controllers that the hwdb cannot match. A sheet that breaks a rule below is
ignored, and the shell logs why.

Lengths are in millimetres from any point of the machine, right and down, and
no place is more than 1000 from it. Sizes are above 0, and a corner takes at most
half of the shorter side.

## Controls

A control is one of:

| Name | Control |
|---|---|
| `south`, `east`, `north`, `west` | The face buttons, by their place. Every sheet has the four |
| `l1`, `r1`, `l2`, `r2`, `l3`, `r3`, `select`, `start` | The other buttons of a game controller |
| `l4`, `r4`, `l5`, `r5` | Buttons on the back |
| `directions` | The D-pad. Every sheet has it |

`left` and `right` hold the callouts on each side of the drawing, from the top:
a list of groups, each a list of controls. They hold each control of the machine
once. The face buttons follow each other in one group on the right: `north`,
`west`, `east`, `south`. Choose the order in which no two lines cross.

`[controls.<name>]` tells about one of them:

| Key | Value | Required |
|---|---|---|
| `line` | `[x, y]`: where the line from its callout ends | Except for the face buttons, which share a line and have none |
| `turn` | The x at which that line leaves the level of its callout, when it does not do so beside the machine | No, and only with `line` |
| `glyph` | What is printed on it: a file of `interface/bathynomos-design/assets/kenney-input-prompts/`, without its extension | For the buttons on the back, and wherever the labels of the controller do not tell it. Never for `directions` |
| `word` | The word printed on it, of at most 6 letters or digits, in place of a `glyph` | As `glyph`: one of the two |

## Parts

`[[parts]]` are the shapes, from the back to the front:

| Key | Value | Required |
|---|---|---|
| `kind` | `body`; `inset`, for a screen, a trackpad or a button of the system; `button`; `cap`, for the top of a stick | Yes |
| `control` | The control it belongs to. Every control has a part | No |
| `outline` | `{ rectangle = { at = [x, y], size = [width, height], corner = radius } }`, `corner` being 0 by default; `{ circle = { centre = [x, y], radius = r } }`; or `{ cross = { centre = [x, y], length = l } }` | Yes |
| `sign` | A glyph drawn over the whole outline, in place of its edge | No |

The screen may be drawn smaller than it is, to leave room for the controls. No
logo, nor any other mark of the maker.
