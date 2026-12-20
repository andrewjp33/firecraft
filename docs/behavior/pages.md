# Pages

Fireworks CS documents can have several pages, each with its own size, resolution, canvas, layers,
frames and export settings; symbols are common to all. Fireworks MX has none. How they are stored:
[fireworks-png.md](../fireworks-png.md#pages).

## Fireworks CS6

Measured on 2026-12-19 by script and in the Pages panel (`tools/fwcs6-oracle`):

* **New page**: empty, of the current page's size, resolution and canvas, after it, and shown. Its
  name is the first "Page n" no page has (with pages 1 and 2, made while on page 1: Page 3, in between).
* **Duplicate**: after the page, named "Home Copy", then "Home Copy 1".
* **Delete**: the page before becomes the one shown, if the one shown went. The only page is replaced
  by an empty one with the next name.
* Pages can be **moved**, also above the master page.
* The **master page**'s objects show in a Master Page Layer at the bottom of every other page, new
  ones too. Deleting it, or **Reset Master Page**, takes them from all pages.
* **Set As Master Page** moves the page to the front; the one that was the master page is an ordinary
  page again. It is listed as "One [Master Page]" and not counted: the next page is 01.
* The Master Page Layer can be deleted from one page, and put back with **Add Master Page Layer** in the
  Layers panel's menu.
* **Link to Master Page** is about the canvas, not the objects: the page takes the master page's size,
  resolution and canvas color and follows them when they change. Resizing the linked page ends the link
  (`PILb` in the file). A page isn't linked until it is told to.
* **Share Layer To Pages...** has two lists, the pages with and without the layer; they get it on top.
  The menu item is ticked while the layer is shared. The page shown can lose the layer like any other;
  a layer that new pages get keeps that (also when only one page is left with it).
  With no page left it asks "Do you want to place a detached copy of the shared layer on the current
  page?"; Cancel there removes the layer from every page. A page left without layers gets an empty one.
  **Share Layer To All Pages** also gives it to pages made later (`ISPb`). A change to it is for all its
  pages. **Exclude Shared Layer**, or deleting it, takes it off one page; **Detach Shared Layer** makes
  it that page's own.
* The **picture in the file** (and `MKBv`, all that Fireworks MX sees) is the first page that isn't
  the master page, whichever was shown when saving.
* Canvas Size and Image Size have a **Current page only** checkbox: see
  [canvas-size.md](canvas-size.md#all-pages-fireworks-cs6).
* **Several pages** are selected with Ctrl+click (joins or leaves; the page shown can leave too) and
  Shift+click (all from the page shown to that one join). The page shown stays, with a blue frame
  around its thumbnail. A right-click on a page that isn't selected selects and shows it. Duplicate,
  Delete and Link to Master Page are for all the selected pages, each in one undo step: every copy
  comes after its page, and the copy of the page shown is shown; after a delete the page before the one
  shown is, or else the one after; if all are deleted the first one stays, with its objects. Rename and
  Set As Master Page are for one page. The link item says Unlink if one of them is linked, and is gray
  with the master page among them. New Page goes after the page shown. A drag moves only the page
  dragged.
* The panel lists "01 Page 1" with a thumbnail, and has New and Delete buttons.

## FireCraft

The **Pages** tab of the Pages, Frames, and History group (in Fireworks CS it is beside Layers; here
it is with the frames, the user's choice). A click shows a page, a double-click renames it, a drag
moves it. New Page is also in Edit > Insert and the rows' right-click menu, which has Duplicate,
Delete and Rename too, and CS6's master page items. Page Up and Page Down show the previous and next
page. Each row has the page's picture; a chain at its right end marks a page linked to the master page.

New, copied, deleted and moved pages are as in CS6. A copied page is shown. Copied objects lose their
parameters, like other copies.

* **Selecting several pages** is as in CS6; a row can be clicked along its whole length, the thumbnail
  too. A drag moves all the selected pages together. **Export Selected Pages...** in the right-click
  menu is for those pages, the master page too if it is selected.
* **Undo** covers the whole document: undoing an edit made on another page shows that page. Adding,
  copying, deleting, renaming and moving pages are steps; showing one isn't, as picking a layer isn't.
* **Canvas Size and Image Size** change all pages when Current Page Only is off.
* Other commands work on the page shown: Export, Crop, Select All, the Parameters
  panel. **Save** writes every page.
* The **Master Page Layer** is locked, and follows the master page, where its objects are edited.
  Unlocked and changed on a page, it becomes that page's own layer.
* **Sharing layers** between pages is in the Layers panel's menu, in documents with several pages, with
  CS6's items; Share Layer To Pages has a checkbox for each page instead of two lists. With no page
  ticked it asks whether to keep a copy on the current page; unlike CS6, Cancel goes back to the pages
  and nothing is lost. Share Layer To All Pages is ticked while every page has the layer and new ones get
  it; choosing it again leaves the layer on its pages, but pages made later don't get it. A shared layer's row shows a sheet between two arrows at its right
  end. The master page's layers can't be shared, as they show on every
  page anyway. A layer left on one page only is an ordinary one again, unless new pages are to get it.
* **File > Export Pages...** writes every page but the master page to a folder, each as a file named
  after the page with its own export settings (Optimize panel), and asks before replacing files. A
  browser gets them in one ZIP file. (CS6 does this in its Export dialog: Pages, All Pages.)
* Deleting a symbol removes its instances from the pages shown since the file was opened. Another page
  keeps its instances, and the file the symbol.
* A page is read when it is first shown or changed. Until then it is saved exactly as Fireworks wrote it.

Not built: turning the numbers off.
