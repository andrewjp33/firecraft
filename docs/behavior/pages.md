# Pages

Fireworks CS documents can have several pages, each with its own size, resolution, canvas, layers,
frames and export settings; symbols are common to all. Fireworks MX has none. How they are stored:
[fireworks-png.md](../fireworks-png.md#pages).

## Fireworks CS6

Measured on 2026-12-19 by script and in the Pages panel (`tools/fwcs6-oracle`):

* **New page**: empty, of the current page's size, resolution and canvas, after it, and shown. Its
  name is the next "Page n" no page has (with pages 1 and 2, made while on page 1: Page 3, in between).
* **Duplicate**: after the page, named "Home Copy", then "Home Copy 1".
* **Delete**: the page before becomes the one shown, if the one shown went. The only page is replaced
  by an empty one with the next name.
* Pages can be **moved**, also above the master page.
* The **master page**'s objects show in a Master Page Layer at the bottom of every other page, new
  ones too. Deleting it takes them from all pages.
* The **picture in the file** (and `MKBv`, all that Fireworks MX sees) is the first page that isn't
  the master page, whichever was shown when saving.
* Canvas Size has a "current page only" option.
* The panel lists "01 Page 1" with a thumbnail, and has New and Delete buttons.

## FireCraft

The **Pages** tab of the Pages, Frames and History group (in Fireworks CS it is beside Layers; here
it is with the frames, the user's choice). A click shows a page, a double-click renames it, a drag
moves it. New Page is also in Edit > Insert and the rows' right-click menu, which has Duplicate,
Delete and Rename too. Page Up and Page Down show the previous and next page.

New, copied, deleted and moved pages are as in CS6. A copied page is shown. Copied objects lose their
parameters, like other copies.

* **Undo** covers the whole document: undoing an edit made on another page shows that page. Adding,
  copying, deleting, renaming and moving pages are steps; showing one isn't, as picking a layer isn't.
* Commands work on the page shown: Export, Canvas Size, Image Size, Crop, Select All, the Parameters
  panel. **Save** writes every page.
* The **Master Page Layer** is locked, and follows the master page, where its objects are edited.
  Unlocked and changed on a page, it becomes that page's own layer.
* A layer **shared between pages** changes on all of them.
* Deleting a symbol removes its instances from the pages shown since the file was opened. Another page
  keeps its instances, and the file the symbol.
* A page is read when it is first shown. Until then it is saved exactly as Fireworks wrote it.

Not built: making a master page or unlinking one, sharing layers between pages, thumbnails, exporting
all pages, and Canvas Size for all pages at once.
