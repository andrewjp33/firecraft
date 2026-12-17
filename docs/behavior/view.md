# View: zoom and display

* **100% is one screen pixel per document pixel, or a whole number of them on high-DPI
  displays**: the system's display scaling rounded to a whole number (`pixels::canvas_scale`),
  so 1 at 100%, 125% and 150%, 2 at 175% to 250%, 3 at 300%. At 200% the document is as large
  beside the interface as on a standard display (the user's call, 2026-12-17, after trying a
  2880 x 1800 laptop, where one screen pixel each was too small). The UI Scale preference doesn't
  change it. The canvas is placed on whole screen pixels and drawn without smoothing, so fine
  patterns (stroke textures such as Crosshatch, 1-pixel lines) show exactly as rendered. At 125%
  and 150% the document therefore looks smaller at 100% than the scaled interface around it.
  (Before 2026-11-04 the zoom counted interface points, so at 125% scaling "100%" stretched
  each document pixel to 1.25 screen pixels and textures aliased.)
* **No outline around the canvas**: Fireworks MX's pasteboard runs straight into the canvas
  (a canvas in the pasteboard's #E3E3E3 blends in). FireCraft drew a dark 1 px outline until
  2026-11-26; it hid a crop box or marquee on the canvas's edge pixels, so it went (the user's
  call).
* Fireworks MX itself is unaware of display scaling: Windows enlarges its whole window, so at
  125% its "100%" is blurred rather than aliased.
* **Tool cursors and the startup splash** follow the display scaling exactly (a 32 px Windows
  cursor is 64 px at 200%), as system cursors do. On X11 a set `XCURSOR_SIZE` already counts
  screen pixels and is used as it is; macOS enlarges cursors itself.
* View > 100% (Ctrl+1), Zoom In/Out, Fit All; Ctrl+wheel zooms at the pointer; the Zoom tool
  zooms in on a click or to fit a dragged box (Alt or right button: out). New documents open
  fitted to their window, at most 100%.
* The zoom list, the menus and the zoom keys zoom around the **middle of the view** (the user's
  report, 2026-12-17: they used to zoom around the document's middle, so the picture slid
  sideways), near the canvas's edges too, where the pasteboard then shows beside it (the user's
  choice over shifting the canvas to fill the view). A canvas that fits the view whole is centered.

## Document window footer

As in Fireworks MX: First frame, Play/Stop, Last frame, the frame number, Previous frame, Next
frame, Exit Bitmap Mode, the canvas size and the zoom. First and Last are disabled on the first
and last frame; Previous and Next wrap round (also Ctrl+Page Up / Ctrl+Page Down, from Fireworks
MX's shortcut set). The frame number is editable (a FireCraft addition): click it (the number is
selected), type a frame and press Enter to go there, Escape to leave it; the field keeps its size,
so the footer doesn't move while editing.

Playback stops when First, Last, Previous or Next (or their shortcuts) go to a frame, and on
Escape (when no dialog or text field wants it; otherwise Escape ends bitmap editing as before).
A frame is drawn once and kept: what is the same in every frame (a shared layer) is drawn once
for all of them, and a symbol's contents are kept while only its own effects change from frame
to frame (tubes.png: 1 s per new frame before, 27 ms now).

