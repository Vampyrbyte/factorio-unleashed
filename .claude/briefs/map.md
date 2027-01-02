# The map: the map view and the minimap (phase 4, step 5a)

Draft: what Factorio does, measured 2027-01-02 in a 1856x1016 window at interface scale 1. The tasks come after it.

## Measured

**The picture.** `LuaForce.get_chunk_chart(surface, chunk)` gives the game's own map of a chunk: 2048 bytes, RGB565,
32x32 pixels, one per tile, in about 4.4 microseconds. `nil` for a chunk that isn't charted. The bridge's present `chart`
has at best two tiles per pixel and is computed from prototypes, so it can't show the ore's one-tile checkerboard.

**Opening.** The map key opens the map centred on the character, always at zoom 0.25 (8 pixels a tile), and the character
stands. The map key and Escape both close it. The world's zoom is then not what it was before (0.28 was read after the map had been zoomed
out; not explained yet).

**Zoom** (pixels a tile = 32 x zoom):
- On the map, one wheel step is a factor of 2^(1/3): 0.25, 0.198, 0.157, 0.125 and so on, down to 1/256. The point under
  the mouse stays in place.
- In the world, one wheel step is 2^(1/7), down to 0.28222 in this window. That is the window's height / 3600 (112.5
  tiles high); measured at one window size only.
- Zooming in from the map at 0.25 goes to 0.28222 and is then the world itself, seen from afar (render mode
  `chart_zoomed_in`), then 0.397, 0.5, 0.63, 0.79, 1. Parts that no radar or character sees stay the darkened map there.

**Moving.** Dragging with the left button moves the map with the mouse, one to one. The middle button does nothing. The
movement keys move it about 2,750 window pixels a second at every zoom (342 tiles at 0.25, 878 at 0.099).

**Look.** Black where nothing is charted. Charted chunks that aren't seen now are darkened; the seen square is round the
character. The character is an orange dot, larger than its tiles at 0.25.

**The frame.** A title bar "Remote view" with search, back to the character, back, forward and close buttons. The quickbar
and shortcut bar stay. At the right: the research box, the small buttons, "Add tag" and "Add ping", and 11 layer switches.

**The minimap** (in the world, and zoomed in from the map): at the right edge under the research box and the small
buttons. The frame is 240 pixels square (`minimap_frame`), the picture 224, starting at half a pixel a tile (448 tiles).
Nothing is darkened on it. The character is a small orange dot. A click opens the map at the character, not at
the point clicked. The mouse over it gives an orange edge and the tooltip "Map (Tab)", "Shift + Mouse wheel to zoom in and out." The wheel
alone zooms the world; Ctrl + wheel doesn't zoom the minimap either.

## Not measured yet

- Shift + wheel on the minimap: its steps and limits.
- The world's zoom after the map is closed.
- How dark the unseen chunks are, and the dots' exact sizes.
- The smallest world zoom at other window sizes and scales.
- When the game draws a chunk's chart again after a change.
