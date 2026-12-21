# Auto Shapes (Fireworks CS)

Fireworks MX 2004 and later have shapes drawn from a few values and reshaped by dragging control
points: thirteen share the Rectangle tool's flyout (Arrow, Arrow Line, Beveled, Chamfer and Rounded
Rectangle, Connector Line, Doughnut, L-Shape, Measure Tool, Pie, Smart Polygon, Spiral, Star), more
are in the Auto Shapes panel. Fireworks MX opens them as groups.

**FireCraft has all 13 of the Rectangle tool's flyout**; other Auto Shapes (the Auto Shapes panel's)
are kept as they are, shown and saved, not editable. The code is
`crates/doc/src/auto_shape.rs` (the shapes and their data), `crates/engine/src/shapes.rs` and
`crates/ui-egui/src/shape_handles.rs`. FirePixel's scripts (v0.2.24, Apache-2.0) were the starting
point for the geometry, checked against Fireworks CS6 (measurements in
`~/Documents/work/probes/auto_shapes/`, 2026-12-20).

## In the file

A group (`GRPv`, `GRTi` 0) whose `ELMv` holds the drawn paths, and:

| Node | What |
|---|---|
| `ISSv/FILs` | the shape's name, `Star` |
| `ISSv/JSVv/JSSs` | its JavaScript, in pieces of at most 32767 characters |
| `ISSv/MTXv` | its matrix, from the shape's own coordinates to the canvas |
| `ISSv/CPSv/CPTv` | its control points: `XLCf`, `YLCf` on the canvas, `TTPs` tip, `TTDb` tip follows the drag, `OBNs` name, `VISb` shown |
| `DTAv/DCEv` | its values: `DCKs` name, `DCVs` the value as text, or `GDTv` with entries of its own |

* **Moving** a shape moves its control points and leaves the matrix; **turning** it maps the control
  points and puts the transform in the matrix (measured). FireCraft does the same; until 2026-12-20 it
  left the control points where they were, so a Fireworks shape moved in FireCraft came apart when
  it was next dragged in Fireworks.
* FireCraft draws known shapes with its own code and never runs a file's script. It changes values,
  control points and matrix, and keeps everything else, so Adobe's script goes on working.
* A **new** shape gets a script of FireCraft's own (`crates/doc/src/auto_shape/*.js`), which
  Fireworks CS runs when a control point is dragged or clicked. It must be complete in itself (FirePixel's
  scripts call helpers that aren't in the file, and CS6 can't edit its shapes), and wrapped in a
  function: scripts share their global names with every other script that runs. A script gets the
  control points, nodes and pointer in the shape's own coordinates, and Fireworks applies the matrix
  itself (measured with a turned star; converting them in the script turns the shape twice).
* CS6 fails some drags of a FireCraft script's control points (error -2147216361) when the script
  asks for the drag's moves (`getsDragEvents`): the Smart Polygon's center and hole, the Spiral's
  center, in a shape that isn't turned. The script itself runs without an error, and CS6's own script
  doesn't trip over them. Those control points take only where they are let go (as everywhere, only
  that counts); the others keep CS6's live preview.
  The Arrow Line's, Connector Line's, Doughnut's and Pie's scripts take only the end of every drag:
  CS6 failed all their drags in a shape that isn't turned otherwise.
* A script must give CS6 whole brushes and fills (`pathAttributes.brush` from another path, a fill
  with all its fields): a partial one throws.
* A shape numbers its paths, then its texts, in the file's order, as Fireworks' scripts do; FireCraft
  keeps a group's members the other way round (until 2026-12-21 the shapes with more than one path
  took them in FireCraft's order: CS6's Arrow Lines got their heads swapped in FireCraft, and its
  scripts painted FireCraft's the wrong way round).
* The Layers panel and the Property inspector call a shape "Star Auto Shape" (Fireworks CS's names).
  Fill and stroke changes on a selected shape go to all its paths but those it keeps unpainted (an
  Arrow Line's end without a head), as in CS6; the Property inspector shows its first path's.
* The Smart Polygon's script is wrapped in a `try`: with the mouse (not with the script call) CS6
  dropped every drag of it, something throwing after the script had done its work; the cause wasn't
  found.
* After a fill or stroke change a shape's members are painted again as it wants (nothing else
  changes): its fill colors its secondary parts. An Arrow Line's line keeps the fill (an open line
  draws none) and its filled heads (Head2, Tail, Box) take it; a Measure Tool's length takes its
  fill color, the line staying unfilled.
* Where a shape's control point does nothing when dragged (the Spiral's center), letting go counts as
  a click, as in CS6.
* Arrow Line, Connector Line, Doughnut and Pie were measured with the mouse in CS6 (its script call
  `dragControlPoint` fails for them, and keys need the mouse anyway): a private Xvfb, the drag
  fix, one document kept open (closing documents left CS6 deaf to later drags), the pointer
  hovering a control point before the press. Where two control points are on top of each other,
  a drag takes the first; FireCraft does the same.

## Star

Values: `radius0`, `radius1` (points, inner corners), `round0`, `round1` (how far their anchors are
drawn; different from the radius: rounded), `nodes` (points, 3 to 50) and `constants`, its limits
(`maxNodes` 50, `minNodes` 3). CS6 won't let the control points be dragged without `constants`,
whatever the script.

| Control point | At | Dragged |
|---|---|---|
| 0 | the top point | `radius0` is its distance from the center; `round0` keeps its difference |
| 1 | the first inner corner | `radius1`, `round1` likewise |
| 2 | the next point's anchor | `round0` |
| 3 | the next inner corner's anchor | `round1` |
| 4 | left of the star | the number of points, by its height: 3 at the bottom, 50 at the top, rounded down, whatever the star's size; it follows the longer radius |
| 5 | the center, hidden | |

Shift, Ctrl and Alt change nothing in a drag run by script (with the mouse: not measured). A click
with the tool gives 5 points, radius 100 and 50, its box starting at the click. A drag gives a
radius of half the longer side, growing from where it began; Alt draws from the center (as
FirePixel measured). FireCraft's stars match CS6's values, control points and nodes as inserted and
in the 35 drags and pairs of drags measured (`star_cs6.txt`). The other way round, CS6 drags the
control points of FireCraft's saved stars (a new one, one turned and stretched, and CS6's own
reshaped in FireCraft) exactly as FireCraft does, 30 drags within 0.005 pixels
(`crates/engine/examples/auto_shape_file.rs`).

**FireCraft differs** in one case: 3 points with an inner radius exactly half the outer have flat
inner corners; rounding them divides by zero, and CS6 draws spikes 3000 pixels long. FireCraft keeps
such a corner sharp.

## Rounded, Beveled and Chamfer Rectangle

One shape (`shapeName` `rectangle`) under three names; the name only decides the corners it starts
with. Values: `width`, `height`, `corner0` to `corner3` (each corner's size, clockwise from the top
left) and `locked` (the corners change together). A corner's type is its control point's name:
`0` beveled (cut straight), `1` rounded (a quarter circle), `2` chamfered (a quarter circle bent
inward). The shape has 8 nodes, two per corner, from the top left's lower one clockwise; a corner
without size has its two on top of each other.

| Control point | At | Dragged | Clicked |
|---|---|---|---|
| 0 to 3 | on the top or bottom side, the corner's size from its corner | its size, its distance along the side, and every other corner's by as much (with `locked`; unequal corners stay unequal), each 0 to half the shorter side; Alt: its own only, `locked` staying true. A drag that doesn't move it along the side is a click | every corner's type to the one after its own: beveled, rounded, chamfered; Alt: its own only |
| 4 | 10 right of and below the bottom right corner | width and height; the top left stays | |

A click inserts 200 by 150 with its top left at the click and corners of 37.5 (a quarter of the
shorter side); a drag draws the box, Shift a square, Alt around the start. In Fireworks CS6 a drag
by script that doesn't move a corner's control point sideways counts as a click.

FireCraft's rectangles match CS6's in the 56 cases measured for each name
(`*_rectangle_cs6.txt`), and CS6 drags and clicks FireCraft's saved rectangles (new, turned and
stretched, CS6's own reshaped in FireCraft) as FireCraft does: 120 of 126 within 0.02 pixels; the
other 6 are CS6's own rectangle, whose script has the quirk below.

**FireCraft differs:**
* CS6 moves a rounded corner's handles by 0.55 of a drag where a quarter circle needs 0.45, so once
  a corner was dragged its corners are no longer round (7.3 pixels long instead of 4.1 at a size
  of 7.5). FireCraft keeps them quarter circles.

Alt, clicks and drags were measured with the mouse in CS6 (2026-12-21; its script call ignores
keys): until then FireCraft unlocked the corners with Alt and set all four to the same size.

## L-Shape

Values: `width`, `height` (its box), `thickness` (of its arm along the top and its leg down the
left) and `roundness` (its outer, top left corner's radius). 8 nodes from the top left after its
rounding, clockwise, the inner corner twice.

| Control point | At | Dragged |
|---|---|---|
| 0 | on the top, the roundness from the left | the roundness, its distance from the left: up to the thickness; a drag starting there goes on up to the shorter side, the inner corner rounding by the rest (measured with the mouse) |
| 1 | the leg's inner bottom corner | the thickness: the L grows out to the top and left by the drag across (its right and bottom staying), twice as thick, no thicker than it is wide or high; a roundness up to the thickness stays within it (measured with the mouse: CS6's script call refuses this one) |
| 2 | the middle of the arm's end | the arm's end: the width, and the top (the height with it); never shorter than the thickness |
| 3 | the middle of the leg's end | the leg's end: the left side (the width with it), and the height |

A click inserts 200 by 200, 100 thick. FireCraft matches the 28 CS6 cases measured
(`l_shape_cs6.txt`), and CS6 drags FireCraft's saved L-Shapes as FireCraft does.

## Smart Polygon

Values: `radius0` (the corners'), `radius1` (a hole's; 0: none), `nodes` (sides, 3 to 25; CS6 may
write the number with a tip after it, `6; Alt/Opt-drag to split`), `sides` (how many sections are
drawn), `rotation` (degrees, the first corner clockwise from straight up), `split`, `maxNodes`,
`minNodes`. Its corners from the first, clockwise, the hole's the other way round; drawn in part, the
sections' corners and back through the hole's corners (or the center).

| Control point | At | Dragged |
|---|---|---|
| 0 | the center | a hole, its distance from the center plus 1 (up to the radius); a click fills it in again (FireCraft's choice: CS6's script call can't click) |
| 1 | the hole's first corner (the center without one) | the hole's radius; nothing without a hole |
| 2 | the first corner | radius and rotation; the hole keeps its share of the radius. Alt: rotation only (CS6 adds up the mouse's steps, 0.1 to 0.2 degrees off the pointer's angle) |
| 3 | on the left, up and down the polygon's height | the sides: 3 at the bottom to 25 at the top, rounded; the sections are counted again where their control point is (CS6's one measured case is the same either way; FirePixel drew them all). Alt splits it: a closed path per drawn section, two corners and the center twice, `split` true and the control point named `split`; without Alt it's whole again |
| 4 | on the right, likewise | the sections: 1 at the bottom to all at the top, rounded |

Control points 3 and 4 stay where they are let go (within the height); a drag of 2 puts them where
their numbers fall. A click inserts 7 sides, radius 100, its box starting at the click. FireCraft
matches 54 of the 56 CS6 cases measured (`smart_polygon_cs6.txt`); in the other 2 CS6's path
disagrees with its own values; and the 4 Alt-drags of the sides measured with the mouse. A click on the
center fills the hole in again, as CS6 does with Alt (without, CS6 makes a hole of 1 it doesn't
draw).

## Spiral

Values: `radius`, `c2y` (its winding: where control point 2 is up and down its left side, -1 to 1)
and `clockwise`; control point 0's name says `open` or `closed`. A logarithmic spiral from half a
pixel out to the radius, a node every quarter turn; how fast it grows comes from `c2y` (FirePixel's
formula, checked). Handles are 0.5523 of the radius there, along the curve; the last part of a turn
has handles of that part of 0.5523 of the radius at both ends. Closed, it runs straight in to one
turn inside its end, then back along the spiral to the center (the first handles on the way in are
those of the last part, a turn and a quarter turn smaller).

| Control point | At | Dragged | Clicked |
|---|---|---|---|
| 0 | the center | (CS6: as a click) | opens or closes it |
| 1 | the end, hidden | nothing | |
| 2 | on the left, up and down its height | the winding | |

A click inserts radius 100; a drag draws it at 100 and scales it with its matrix, so it keeps its
turns. Without a stroke in the tool settings a new spiral gets a black 1-pixel line. FireCraft
matches the 28 CS6 cases measured (`spiral_cs6.txt`, within their 3 decimals), and CS6 drags and
clicks FireCraft's saved spirals as FireCraft does.

CS6 checked FireCraft's saved L-Shapes, Smart Polygons and Spirals (new, turned and stretched, and
CS6's own reshaped in FireCraft): 65 of 69 drags and clicks the same within 0.02 pixels; the other 4
are the L-Shape's thickness, which CS6 refuses to drag.

## Arrow Line

Values: `x1`, `y1`, `x2`, `y2` (its ends, control points 0 and 1) and `t1`, `t2`: each end's head,
then the list a click goes through (`Head1,None,Head1,Head2,Tail,Box`). Three paths: the line and
each end's head, all with the tool's stroke (a black 1-pixel hard line without one; CS6's
inserted by script are always that black line, but later ones taking the last style is what the user
expects). A head switched back on takes the line's stroke. With `u` the way toward
the end and `n` across it:

| Head | Nodes | Paint |
|---|---|---|
| None | three on the end | no stroke, no fill |
| Head1 | end - 8.66u - 5n, end, end - 8.66u + 5n | open, stroke |
| Head2 | the same | closed, filled |
| Tail | end + 7.071(u + n), end, end + 7.071(u - n), end - 7.929u - 7.071n, end - 20u, end - 7.929u + 7.071n | closed, filled |
| Box | a square of 7.07 around the end, turned with the line from the start to the end | closed, filled |

Dragging an end moves it; clicking it gives the next head. A click with the tool draws 100 to the
right, an open head at the end. Filled heads take the shape's fill (the tool's when drawn; the line keeps it),
as CS6's take the path's fill color; without one, the stroke's color. Measured: CS6's script drags (17 cases) and each head
redrawn.

## Connector Line

Values: `mode` (quarter turns, 0 to 3), `offset1`, `offset2` (the ends from the middle line),
`corner1`, `corner2` (the corners' radius, signed toward the start and the end), `height` or
`width` (the span across, the other -1). Control points: 0 the middle, 1 the start, 2 the end, 3
and 4 the corners. One open path of 6 nodes: the start, two at each corner, the end; in even modes
the legs go across, down the upright middle line and across, in odd modes the other way round.
Rounded corners have handles of 0.5523 of the radius, rounded to whole pixels.

| Control point | Dragged | Clicked |
|---|---|---|
| 0, on the middle line halfway (rounded) | the middle line, between the ends | the whole connector a quarter turn clockwise about it |
| 1, 2 | that end, anywhere | |
| 3, 4 | that corner's radius, along its leg from the middle line, 0 to the shortest leg, and the other's by as much; Alt: its own only (each corner has its own: `corner1`, `corner2`) | |

A click with the tool draws 200 by 200; it takes the tool's stroke as the Arrow Line. FireCraft
matches the 51 mouse cases measured
(`connector_line_cs6.txt`).

## Doughnut and Pie

Values: `radius0` (the circle's) and `radius1` (the Doughnut's hole; a Pie's stays 0). Control
points: 0 the center, 1 the hole's edge to the right, then cuts on the edge. A sector from one cut
clockwise to the next is the hole's edge one way and the outer edge back, each in as many equal parts
as it takes quarter turns (handles 0.5523 of the radius for a quarter, in proportion for less).

* **Doughnut:** two cuts; the sector from the first to the second, or, with the cuts together,
  the whole ring (two circles; one without a hole). The center's control point makes a hole of the
  drag to the right plus 1 (none to the left); a click removes the hole. The hole's control point
  sets it, its distance to the right. A cut follows the pointer around the edge.
* **Pie:** three cuts and two slices, the first cut to the second and the second to the third
  (nothing from the third back to the first); at first the top, the right and the top. A cut can't
  go past its neighbors (CS6 ignores such a drag). Clicking or dragging the center resets it to one
  whole disk: a path and a control point fewer. Its hole's control point does nothing.

**Alt on a cut** adds a cut where the pointer is, kept in order round from the first cut (the one
dragged stays), and a slice with it (measured with the mouse). A click on a doughnut's center also
takes it back to its first two cuts. CS6's pie draws only two slices after an Alt-drag, losing the
last one; FireCraft draws them all (and so does its script in CS6). FireCraft
matches the 66 cases measured (`doughnut_cs6.txt`, `pie_cs6.txt`).

CS6 drags and clicks FireCraft's saved Arrow Lines, Connector Lines, Doughnuts and Pies (new, turned
and stretched) as FireCraft does: 74 of 74, exactly.

## Arrow

Values: `width` (from the tail's left to the shaft's end), `height` (the tail's), `thickness` (the
shaft's, and the tail's width), `roundness` (the top left corner's), `arrowWidth` (the head's
height), `arrowTip` (the tip from the shaft's end), `arrowLength` (the head's back pulled back over
the shaft); `awMin`, `atMin` are kept while dragging (FireCraft leaves them). One path of 11 nodes:
the top left (after its rounding), the shaft's top, the head's back, tip and back, the shaft's
bottom, the tail's inner corner (twice) and bottom, the tail's left.

| Control point | At | Dragged |
|---|---|---|
| 0 | the top, the roundness from the left | the roundness: up to the thickness; a drag starting there goes on up to the length and the tail's height, the inner corner rounding by the rest (as in the user's CS6 file: 129 on a thickness of 26) |
| 1 | the tail's inner bottom corner | the thickness, from the head's middle both ways; the tail's left and top go out by the same, no thicker than the tail is high; a roundness up to the thickness stays within it (measured with the mouse) |
| 2 | the shaft's end | the length across; the shaft and the head up or down, the tail's bottom staying, no lower than leaves the tail as high as the shaft |
| 3 | the tail's bottom, under its middle | the tail's left side and its bottom, never shorter than the thickness |
| 4 | the head's back, at its top | the head's height (both ways) and its back, only back over the shaft |
| 5 | the tip | its length |

A click inserts a 300 by 200 box: the head a third of the length and the box's height, the shaft
half as high. FireCraft matches 60 of the 61 CS6 cases measured (`arrow_cs6.txt`); in the other one
CS6's values go wrong (the head dragged forward past the tip: `atMin` NaN).

## Measure Tool

Values: `x1`, `y1`, `x2`, `y2`, its ends. One path of 6 open contours (the line's two parts from
each end, an arrowhead at each end, a tick across each end) and a text, its length rounded, "84 px":
Arial 12, centered in a 58 by 13 block at the middle of the line, rounded to whole pixels, in the
tool's fill color. The line has a gap of 60 for the text; with less room than an arrowhead (6.93)
on each side, its parts and the arrowheads go outside the ends, 15 out, pointing in. The ticks reach
15 past the line and 15 past the points it measures: moving the line across itself leaves those
behind, which Fireworks keeps only in the ticks (FireCraft reads it back from them).

| Control point | Dragged |
|---|---|
| 0, 1, the ends | that end; Shift: in steps of 45 degrees from the other, as the Line tool (and when drawing it; CS6's not measured) |
| 2, 3, where the line's parts end | the whole line, across itself only |

FireCraft matches the 24 mouse cases measured (`measure_tool_cs6.txt`), and CS6 drags FireCraft's
saved Arrows and Measure Tools (new, turned and stretched, CS6's own Arrow reshaped in FireCraft) as
FireCraft does: 90 of 92, the other 2 the Arrow's thickness in CS6's own Arrow, which its script
refuses.
