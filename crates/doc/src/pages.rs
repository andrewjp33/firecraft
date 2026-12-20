//! A document's pages (Fireworks CS). The [`Document`] is the page shown: its size, canvas, layers,
//! frames and export settings are that page's, and [`Pages`] keeps the others. Symbols, tiles and
//! the document's settings (color math...) are common to all.

use firecraft_fwpng::Node;

use crate::{CanvasColor, Document, ExportSettings, Frame, Layer};

/// What a page has of its own: the [`Document`]'s fields of the same names while it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct PageContent {
    pub width: u32,
    pub height: u32,
    pub resolution: f64,
    pub resolution_cm: bool,
    pub canvas: CanvasColor,
    pub layers: Vec<Layer>,
    pub frames: Vec<Frame>,
    pub current_layer: usize,
    pub current_sublayer: Option<u32>,
    pub current_frame: usize,
    pub raw: Option<Node>,
    pub export: ExportSettings,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub name: String,
    /// The master page, whose objects the other pages show in a layer of their own.
    pub master: bool,
    /// The page follows the master page's size, resolution and canvas (Link to Master Page).
    pub linked: bool,
    /// Its id in the file (`PIDs`), if other than `node`'s: pages link to the master page by it.
    pub id: Option<String>,
    /// Another number whenever the page may look different than before (thumbnails).
    pub stamp: u32,
    /// Fireworks CS's node for the page (`PDCv`) as read; `None` for a page made here.
    pub node: Option<Node>,
    /// The page's layers as read, each with Fireworks CS's own node for it. A layer that is
    /// still the same is saved as that node, which holds what FireCraft's layer doesn't: the link
    /// to the master page, sharing between pages.
    pub layers: Vec<(Layer, Node)>,
    /// What the page holds while another is shown. `None` for the page shown, and for one that
    /// hasn't been since the file was opened: that one is still all in `node`.
    pub content: Option<PageContent>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pages {
    pub list: Vec<Page>,
    /// The page shown.
    pub current: usize,
    /// What Fireworks CS keeps once for all pages (nodes of `MKBv`: symbols, shared layers...),
    /// as read.
    pub common: Option<Node>,
    /// Layers shared between pages, as last changed on any page.
    pub shared: Vec<SharedLayer>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SharedLayer {
    /// Its id in the file (`UIDs`).
    pub id: String,
    /// Its objects in document coordinates: the pages' canvases can start at different ones.
    pub layer: Layer,
    /// Pages made from now on get it too (it was shared with all pages).
    pub on_new_pages: bool,
}

impl Page {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            master: false,
            linked: false,
            id: None,
            stamp: crate::new_sublayer_id(),
            node: None,
            layers: Vec::new(),
            content: None,
        }
    }
}

impl Pages {
    /// The page Fireworks shows where it can show only one (the picture in the file, Fireworks
    /// MX): the first that isn't the master page.
    pub fn first(&self) -> usize {
        self.list.iter().position(|p| !p.master).unwrap_or(0)
    }
}

impl PageContent {
    /// An empty page like `doc`'s: its size, resolution and canvas, a layer and the Web Layer.
    pub fn blank(doc: &Document) -> Self {
        let mut new = Document::new(doc.width, doc.height, doc.resolution, doc.canvas);
        new.resolution_cm = doc.resolution_cm;
        new.page_content()
    }
}

impl Document {
    /// The page shown.
    pub fn page_content(&self) -> PageContent {
        PageContent {
            width: self.width,
            height: self.height,
            resolution: self.resolution,
            resolution_cm: self.resolution_cm,
            canvas: self.canvas,
            layers: self.layers.clone(),
            frames: self.frames.clone(),
            current_layer: self.current_layer,
            current_sublayer: self.current_sublayer,
            current_frame: self.current_frame,
            raw: self.raw.clone(),
            export: self.export.clone(),
        }
    }

    /// Show `page`.
    pub fn set_page_content(&mut self, page: PageContent) {
        let PageContent {
            width,
            height,
            resolution,
            resolution_cm,
            canvas,
            layers,
            frames,
            current_layer,
            current_sublayer,
            current_frame,
            raw,
            export,
        } = page;
        (self.width, self.height) = (width, height);
        (self.resolution, self.resolution_cm, self.canvas) = (resolution, resolution_cm, canvas);
        (self.layers, self.frames) = (layers, frames);
        (self.current_layer, self.current_sublayer, self.current_frame) = (current_layer, current_sublayer, current_frame);
        (self.raw, self.export) = (raw, export);
    }
}
