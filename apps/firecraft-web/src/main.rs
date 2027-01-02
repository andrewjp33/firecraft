//! FireCraft in the browser: the same app compiled to WebAssembly (`trunk build --release`).
//!
//! File > Open and Save use the browser's file pickers; a file that came from one is saved back
//! in place, as on the desktop. Browsers without them (Firefox, Safari, plain http) get an upload
//! dialog for Open and a name prompt plus download for Save. Files can also be dragged onto the page.

#[cfg(target_arch = "wasm32")]
mod bench;
#[cfg(target_arch = "wasm32")]
mod js_bytes;

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::{Cell, RefCell};
    use std::collections::{HashMap, HashSet};
    use std::rc::Rc;

    use firecraft_io::export::{ExportStep, Exported, picture_len, write_picture};
    use firecraft_text::font::borrow::Cjk;
    use firecraft_ui_egui::{
        ClipboardPicture, FireCraftApp, FolderKind, FontAccess, FontDownload, FontLoading, HostPaste, KeptFonts,
        Platform, SaveStatus, SlowExports, Task, WorkFor, WorkNews,
    };
    use js_sys::{Promise, Reflect, Uint8Array};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::{JsFuture, spawn_local};

    use crate::js_bytes::JsBytes;

    // Each function calls its picker before its first `await`, so the browser still sees the
    // click or key press that asked for it.
    #[wasm_bindgen(inline_js = r#"
const TYPES = [{ description: "Fireworks PNG", accept: { "image/png": [".png"] } }];
const IMAGE_TYPES = [{ description: "Images", accept: { "image/png": [".png"], "image/gif": [".gif"] } }];
// The Optimize panel's Load Palette.
const PALETTE_TYPES = [{
  description: "Palettes",
  accept: { "application/octet-stream": [".act"], "image/gif": [".gif"], "image/png": [".png"] },
}];
// Everything File > Open reads (firecraft_io::formats::OPEN_EXTENSIONS).
const OPEN_TYPES = [{
  description: "Images",
  accept: {
    "image/png": [".png"],
    "image/jpeg": [".jpg", ".jpeg", ".jpe", ".jfif"],
    "image/gif": [".gif"],
    "image/bmp": [".bmp"],
    "image/tiff": [".tif", ".tiff"],
    "image/x-tga": [".tga"],
    "image/webp": [".webp"],
    "image/jxl": [".jxl"],
    "image/avif": [".avif"],
    "image/x-icon": [".ico"],
  },
}];

// null when the user cancelled.
async function orCancelled(picker) {
  try {
    return await picker;
  } catch (e) {
    if (e.name === "AbortError") return null;
    throw e;
  }
}

// A file input for one choice, on the page (hidden) until it answers. Safari forgets an input that
// isn't on the page once nothing refers to it: its window still opens, but what's chosen there
// never arrives if garbage is collected meanwhile, as it is while the kept fonts load after a
// reload (the first File > Open or Fonts folder after a reload did nothing; reproduced in
// WebKitGTK 2.52, 2026-12-22). `answer(input)` gets the input when something was chosen, null
// when cancelled.
let choosing = null;
function chooseWith(setUp, answer) {
  return new Promise((resolve) => {
    if (choosing) choosing.remove();
    const input = document.createElement("input");
    input.type = "file";
    setUp(input);
    input.style.cssText = "position:fixed;left:-10000px;top:0;width:1px;height:1px;opacity:0";
    document.body.appendChild(input);
    choosing = input;
    const done = (value) => {
      input.remove();
      if (choosing === input) choosing = null;
      resolve(value);
    };
    input.onchange = () => done(answer(input));
    input.oncancel = () => done(null);
    input.click();
  });
}

function chooseUpload(types) {
  return chooseWith(
    (input) => { input.accept = Object.entries(types[0].accept).flatMap(([mime, exts]) => [mime, ...exts]).join(","); },
    (input) => input.files[0] ?? null,
  );
}

async function write(handle, bytes) {
  const out = await handle.createWritable();
  try {
    await out.write(bytes);
    await out.close();
  } catch (e) {
    await out.abort();
    throw e;
  }
}

// { name, bytes, handle? }, or null when cancelled. `images`: true for an image, "palette" for a
// palette file, false for a document.
export async function pickAndRead(images) {
  const types = images === "palette" ? PALETTE_TYPES : images ? IMAGE_TYPES : OPEN_TYPES;
  let handle, file;
  if (window.showOpenFilePicker) {
    const picked = await orCancelled(window.showOpenFilePicker({ types }));
    if (!picked) return null;
    handle = picked[0];
    file = await handle.getFile();
  } else {
    file = await chooseUpload(types);
    if (!file) return null;
  }
  return { name: file.name, bytes: new Uint8Array(await file.arrayBuffer()), handle };
}

function chooseFolder() {
  return chooseWith((input) => { input.webkitdirectory = true; }, (input) => Array.from(input.files));
}

const storedFolder = async (kind, create) =>
  (await navigator.storage.getDirectory()).getDirectoryHandle(kind, { create });

// Keep a private copy in the browser's storage so the folder survives a reload. Best effort:
// without it (e.g. plain http) the folder lasts until the page closes.
async function store(kind, files) {
  try {
    const root = await navigator.storage.getDirectory();
    await root.removeEntry(kind, { recursive: true }).catch(() => {});
    const dir = await storedFolder(kind, true);
    for (const { name, bytes } of files) {
      const out = await (await dir.getFileHandle(name, { create: true })).createWritable();
      await out.write(bytes);
      await out.close();
    }
  } catch (e) {
    console.warn("Could not keep the folder in browser storage", e);
  }
}

// What each kind of folder is read for.
const IMAGE_FILE = /\.(png|gif|jpe?g|bmp|tiff?)$/i;
const FONT_FILE = /\.(ttf|otf|ttc)$/i;
const readAll = (files) =>
  Promise.all(files.map(async (f) => ({ name: f.name, bytes: new Uint8Array(await f.arrayBuffer()) })));

// The images directly inside a chosen folder: { folder, files: [{ name, bytes }] }; null when cancelled.
// The Fonts folder: see chooseFonts.
export async function pickFolder(kind) {
  const chosen = await chooseFolder();
  if (!chosen) return null;
  if (kind === "firecraft-fonts") return chooseFonts(kind, chosen);
  // webkitRelativePath is "Folder/file": two parts for files directly inside it.
  const direct = chosen.filter((f) => f.webkitRelativePath.split("/").length === 2 && IMAGE_FILE.test(f.name));
  if (direct.length === 0) throw new Error("That folder has no images in it.");
  const files = await readAll(direct);
  await store(kind, files);
  return { folder: direct[0].webkitRelativePath.split("/")[0], files };
}

// The Fonts folder. It can be the computer's own (C:\\Windows\\Fonts holds hundreds of megabytes, a
// Mac's 826 MB), so its files stay files: only the fonts' names are read, and a font's data when text
// needs it. Subfolders count too (macOS and Linux sort their fonts into them). It's kept in IndexedDB
// for later visits: "folder" holds its files, and FACES the faces read from each.
const NAME_TABLES = ["name", "OS/2", "head", "fvar"];
// How much of each font file is read at once, from its start: the tables that name its faces are
// mostly in there, and one read is quicker than several small ones. Measured with
// tools/web-font-timing.html (2026-12-22), against separate small reads of the header, table list
// and tables 16 files at a time: Safari 17.6 on a Mac's 367 fonts (the user) 0.3 s against 1.8 s;
// Chromium 156 on 339 Windows 11 fonts 0.2 s against 0.6 s; Firefox 159 the same (0.1 s) both ways.
const FIRST_READ = 1 << 18;
// Files read at once.
const READ_TOGETHER = 64;
// The kept folder's entry with the faces read from its files ({ file's key: its faces }, a few MB for
// a Mac's fonts), so a later visit needn't read the files again. (No font file is called that: theirs
// end in .ttf, .otf or .ttc.)
const FACES = "faces";
// FireCraft 0.5.3 and before: there while the copy wasn't complete.
const UNFINISHED = "unfinished";
// Files kept in one transaction, and at most this many bytes: a transaction a file took Safari
// minutes for a Mac's 367 fonts (each waits its turn between the page's other work), where batches
// are few. A copy cut short still has whole batches.
const BATCH_FILES = 16;
const BATCH_BYTES = 64 << 20;
// The Fonts folder's files on offer, in the order of the faces handed out.
let folderFonts = [];

// One font of a file as a font file with only the tables that name it: a few kilobytes. `first`: the
// file's start, already read; only what lies beyond it is read.
async function fontFace(file, start, first) {
  const bytes = (from, length) => (from + length <= first.length
    ? Promise.resolve(first.subarray(from, from + length))
    : readBytes(file.slice(from, from + length)));
  const view = (b) => new DataView(b.buffer, b.byteOffset, b.byteLength);
  const head = await bytes(start, 12);
  const dir = await bytes(start + 12, 16 * view(head).getUint16(4));
  const rows = [];
  for (let at = 0; at + 16 <= dir.length; at += 16) {
    const row = dir.subarray(at, at + 16);
    if (NAME_TABLES.includes(String.fromCharCode(row[0], row[1], row[2], row[3]))) rows.push(row);
  }
  const tables = await Promise.all(rows.map((row) =>
    bytes(view(row).getUint32(8), Math.min(view(row).getUint32(12), 1 << 20))));
  let at = 12 + 16 * rows.length;
  const face = new Uint8Array(tables.reduce((size, table) => size + table.length, at));
  face.set(head);
  view(face).setUint16(4, rows.length);
  rows.forEach((row, i) => {
    face.set(row, 12 + 16 * i);
    view(face).setUint32(12 + 16 * i + 8, at);
    view(face).setUint32(12 + 16 * i + 12, tables[i].length);
    face.set(tables[i], at);
    at += tables[i].length;
  });
  return face;
}

// Every font of a file (a .ttc holds several); none if it can't be read.
async function fontFaces(file) {
  try {
    const first = await readBytes(file.slice(0, FIRST_READ));
    const view = new DataView(first.buffer, first.byteOffset, first.byteLength);
    if (String.fromCharCode(first[0], first[1], first[2], first[3]) !== "ttcf") return [await fontFace(file, 0, first)];
    const faces = [];
    for (let i = 0; i < Math.min(view.getUint32(8), 64); i++) faces.push(await fontFace(file, view.getUint32(12 + 4 * i), first));
    return faces;
  } catch {
    return [];
  }
}

// Told (keeping, done, total) as fonts are read or kept, and +1 / -1 as an import of a chosen, dropped
// or pasted folder starts and ends (set by listenForFontFolders).
let fontsProgress = () => {};
let fontsImporting = () => {};
// Cancel asked for: the import under way stops at its next step.
let importCancelled = false;
const CANCELLED = { cancelled: true };

// For each file, its faces.
async function readFaces(list, importing) {
  const faces = [];
  let done = 0;
  const read = async (file) => {
    const found = await fontFaces(file);
    fontsProgress(false, ++done, list.length);
    return found;
  };
  fontsProgress(false, 0, list.length);
  for (let i = 0; i < list.length; i += READ_TOGETHER) {
    if (importing && importCancelled) throw CANCELLED;
    faces.push(...await Promise.all(list.slice(i, i + READ_TOGETHER).map(read)));
  }
  return faces;
}

// Keep the folder: FACES first, then the files in batches, so a copy cut short (Cancel, the page
// closed) still has whole files, which `storedFonts` offers. Why it couldn't be kept, if it couldn't
// (the fonts still work until the page closes); undefined when it was.
async function keepFolder(kind, files, names, faces) {
  try {
    const read = {};
    names.forEach((name, i) => {
      read[name] = faces[i];
    });
    await withFonts("folder", "readwrite", (kept) => {
      kept.clear();
      return answer(kept.put(read, FACES));
    });
    fontsProgress(true, 0, files.length);
    for (let i = 0; i < files.length;) {
      if (importCancelled) throw CANCELLED;
      let end = i + 1;
      let bytes = files[i].size;
      while (end < files.length && end - i < BATCH_FILES && bytes + files[end].size <= BATCH_BYTES) {
        bytes += files[end].size;
        end++;
      }
      const from = i;
      await withFonts("folder", "readwrite", (kept) => {
        for (let j = from; j < end; j++) kept.put(files[j], names[j]);
        return Promise.resolve();
      });
      i = end;
      fontsProgress(true, i, files.length);
    }
  } catch (e) {
    if (e === CANCELLED) throw e;
    console.warn("Could not keep the fonts in browser storage", e);
    return String((e && (e.message || e.name)) || e);
  }
  try {
    // Where FireCraft 0.5.2 kept them.
    await (await navigator.storage.getDirectory()).removeEntry(kind, { recursive: true });
  } catch {
    // Nothing there, or a browser without it.
  }
  return undefined;
}

// Cancel: the import under way stops at its next step. The files kept by then stay kept, and the app
// asks for the kept fonts again (storedFonts).
export function cancelFontImport() {
  importCancelled = true;
}

// A chosen, dropped or pasted folder's key for a file: its path inside, without the folder's name.
const keptName = (file) => file.webkitRelativePath.split("/").slice(1).join("_");

// { folder, fonts, notKept }: the chosen folder's name and its fonts' faces, once they're read and
// kept; `notKept`: why they couldn't be kept, if they couldn't.
async function chooseFonts(kind, chosen) {
  const files = chosen.filter((f) => FONT_FILE.test(f.name));
  if (files.length === 0) throw new Error("That folder has no fonts in it.");
  importCancelled = false;
  fontsImporting(1);
  try {
    const faces = await readFaces(files, true);
    const notKept = await keepFolder(kind, files, files.map(keptName), faces);
    folderFonts = files;
    return { folder: files[0].webkitRelativePath.split("/")[0], fonts: faces, notKept };
  } finally {
    fontsImporting(-1);
  }
}

// The fonts kept from an earlier visit: { faces, kept, total, error }, for the `kept` files there are
// of the `total` the folder had (fewer when its import didn't finish); `error`: why the kept fonts
// couldn't be read, if they couldn't. Their faces as read when they were kept (FACES), or read now
// and kept for next time (fonts kept by FireCraft 0.5.3 and before).
export async function storedFonts(kind) {
  const none = { faces: [], kept: 0, total: 0 };
  let list = [];
  let names = [];
  let read = null;
  try {
    const [keys, kept] = await withFonts("folder", "readonly", (all) =>
      Promise.all([answer(all.getAllKeys()), answer(all.getAll())]));
    if (keys.includes(UNFINISHED)) return none;
    keys.forEach((key, i) => {
      if (key === FACES) read = kept[i];
      else {
        names.push(key);
        list.push(kept[i]);
      }
    });
  } catch (e) {
    console.warn("Could not read the fonts kept in browser storage", e);
    return { ...none, error: String((e && (e.message || e.name)) || e) };
  }
  if (list.length === 0 && !read) {
    try {
      // From FireCraft 0.5.2.
      for await (const handle of (await storedFolder(kind, false)).values()) list.push(await handle.getFile());
    } catch {
      // Nothing kept.
    }
  }
  if (read) {
    const have = [];
    names.forEach((name, i) => {
      if (read[name]) have.push(i);
    });
    folderFonts = have.map((i) => list[i]);
    return { faces: have.map((i) => read[names[i]]), kept: have.length, total: Object.keys(read).length };
  }
  if (list.length === 0) return none;
  const faces = await readFaces(list, false);
  folderFonts = list;
  if (names.length === list.length) {
    const keep = {};
    names.forEach((name, i) => {
      keep[name] = faces[i];
    });
    withFonts("folder", "readwrite", (kept) => answer(kept.put(keep, FACES)))
      .catch((e) => console.warn("Could not keep the fonts' names in browser storage", e));
  }
  return { faces, kept: list.length, total: list.length };
}

// These files of the Fonts folder, whole: [{ name, bytes }]. All of a family's styles together: with
// only Arial Bold there for a moment, text in Arial would become bold.
export async function readFolderFonts(indices) {
  const files = folderFonts;
  const read = await Promise.all(Array.from(indices).filter((i) => files[i]).map(async (i) => {
    try {
      // (twice: a read can fail for a moment)
      return { name: `${i}/${files[i].name}`, bytes: await readBytes(files[i]).catch(() => readBytes(files[i])) };
    } catch (e) {
      console.warn(`Could not read the font ${files[i].name}`, e);
      return null;
    }
  }));
  return read.filter((file) => file);
}

// The files in a dropped or pasted folder, with the paths a chosen folder's files have.
async function filesUnder(entry) {
  if (entry.isFile) {
    const file = await new Promise((resolve, reject) => entry.file(resolve, reject));
    Object.defineProperty(file, "webkitRelativePath", { value: entry.fullPath.replace(/^\//, "") });
    return [file];
  }
  const reader = entry.createReader();
  const files = [];
  for (;;) {
    // A browser gives a folder's entries some at a time.
    const some = await new Promise((resolve, reject) => reader.readEntries(resolve, reject));
    if (some.length === 0) return files;
    for (const under of await Promise.all(some.map(filesUnder))) files.push(...under);
  }
}

// A folder dropped on the page or pasted is the Fonts folder: the way to Windows' own, which no
// browser's folder window opens. onFonts gets what chooseFonts gives; other drops and pastes go on as
// they were. onImporting, onProgress: see fontsImporting.
export function listenForFontFolders(kind, onFonts, onError, onImporting, onProgress) {
  fontsImporting = onImporting;
  fontsProgress = onProgress;
  const take = (event, data) => {
    const folders = Array.from((data && data.items) || [])
      .map((item) => (item.kind === "file" && item.webkitGetAsEntry ? item.webkitGetAsEntry() : null))
      .filter((entry) => entry && entry.isDirectory);
    if (folders.length === 0) return false;
    event.preventDefault();
    event.stopImmediatePropagation();
    Promise.all(folders.map(filesUnder))
      .then((files) => chooseFonts(kind, [].concat(...files)))
      .then(onFonts, onError);
    return true;
  };
  document.addEventListener("paste", (event) => take(event, event.clipboardData), true);
  document.addEventListener("drop", (event) => {
    // eframe doesn't see this drop: tell it the drag is over.
    if (take(event, event.dataTransfer)) event.target.dispatchEvent(new DragEvent("dragleave"));
  }, true);
}

// Fonts kept for later visits: "folder" holds the Fonts folder's files, "site" the fonts downloaded from
// FireCraft's site. In IndexedDB, which old browsers have too (writing files as `store` does needs Safari 26).
function fontDb() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open("firecraft-fonts", 1);
    req.onupgradeneeded = () => {
      req.result.createObjectStore("folder");
      req.result.createObjectStore("site");
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}
const answer = (req) => new Promise((resolve, reject) => {
  req.onsuccess = () => resolve(req.result);
  req.onerror = () => reject(req.error);
});
// What `act` (given the object store, returning a promise) answers, once everything is written.
async function withFonts(name, mode, act) {
  const db = await fontDb();
  try {
    const tx = db.transaction(name, mode);
    const [result] = await Promise.all([act(tx.objectStore(name)), finished(tx)]);
    return result;
  } finally {
    db.close();
  }
}

// The free fonts FireCraft's site offers (fetch_fonts.py): kept in the browser once downloaded.
export async function siteFontKept(file) {
  try {
    return (await withFonts("site", "readonly", (kept) => answer(kept.count(file)))) > 0;
  } catch {
    return false;
  }
}
// The kept one's bytes; null when there is none.
export async function keptSiteFont(file) {
  try {
    return (await withFonts("site", "readonly", (kept) => answer(kept.get(file)))) || null;
  } catch {
    return null;
  }
}
export async function downloadSiteFont(file) {
  const reply = await fetch(`fonts/${file}`);
  if (!reply.ok) throw new Error(`${reply.status} ${reply.statusText}`);
  return new Uint8Array(await reply.arrayBuffer());
}
export async function keepSiteFont(file, bytes) {
  try {
    await withFonts("site", "readwrite", (kept) => answer(kept.put(bytes, file)));
  } catch (e) {
    console.warn("Could not keep the font in browser storage", e);
  }
}

// The computer's installed fonts (Chrome and Edge, with the visitor's permission).
let localFonts = [];
export const canUseLocalFonts = () => !!window.queryLocalFonts;
export async function localFontsGranted() {
  try {
    return window.queryLocalFonts && (await navigator.permissions.query({ name: "local-fonts" })).state === "granted";
  } catch {
    return false;
  }
}
// The families whose names may not be the fonts' own, with those fonts. Windows (DirectWrite) takes
// weight and width words off a family's name: "Gill Sans Ultra Bold" is the family "Gill Sans" there,
// which no font file says, so FireCraft couldn't find it once loaded (2026-12-19). A family with a
// plain font ("Arial", "Cascadia Code Regular") does have that name.
function unclearFamilies(fonts) {
  if (!/Windows/.test(navigator.userAgent)) return [];
  const families = new Map();
  for (const font of fonts) families.set(font.family, (families.get(font.family) || []).concat(font));
  return [...families].filter(([family, all]) =>
    !all.some((f) => f.fullName === family || f.fullName === `${family} Regular`));
}
// What's on offer: { families, names, unclear }. Only the fonts of `unclear` families are read, for
// their own names: [{ family, faces }] (see fontFace; few and small, 32 fonts and 4 MB of Windows 11's).
export async function queryLocalFontNames() {
  localFonts = await window.queryLocalFonts();
  if (localFonts.length === 0) throw new Error("The browser didn't share any fonts. Check the site's font permission.");
  const unclear = [];
  for (const [family, fonts] of unclearFamilies(localFonts)) {
    const faces = await Promise.all(fonts.map((f) => f.blob().then(fontFaces).catch(() => [])));
    unclear.push({ family, faces: faces.flat() });
  }
  return {
    families: [...new Set(localFonts.map((f) => f.family))],
    names: [...new Set(localFonts.flatMap((f) => [f.family, f.postscriptName, f.fullName]))],
    unclear,
  };
}
// Every style of the family with this name: [{ name, bytes }].
export async function readLocalFont(name) {
  const match = localFonts.find((f) => f.family === name || f.postscriptName === name || f.fullName === name);
  if (!match) return [];
  const faces = localFonts.filter((f) => f.family === match.family);
  return Promise.all(faces.map(async (f) => ({
    name: `${f.postscriptName}.ttf`,
    bytes: new Uint8Array(await (await f.blob()).arrayBuffer()),
  })));
}

// The stored copy of a folder: [{ name, bytes }], empty if there is none.
export async function storedFiles(kind) {
  try {
    const files = [];
    for await (const handle of (await storedFolder(kind, false)).values()) files.push(await handle.getFile());
    return await readAll(files);
  } catch {
    return [];
  }
}

// A blob's bytes (FileReader: Blob.arrayBuffer needs Safari 14).
const readBytes = (blob) => new Promise((resolve, reject) => {
  const reader = new FileReader();
  reader.onload = () => resolve(new Uint8Array(reader.result));
  reader.onerror = () => reject(reader.error);
  reader.readAsArrayBuffer(blob);
});

// HTML that may carry copied objects: an <img> with a PNG data URL (see copyPicture).
const carriesPng = (html) => !!html && /data:image\/png;base64,/i.test(html);

// Pictures pasted with Ctrl+V. eframe passes on only a paste's text, so a picture is taken here
// first (capture phase) when FireCraft wants one (accepts(): a document is open and no text is
// being typed), and eframe doesn't see that paste. The HTML pasted with it goes along: it holds
// the Fireworks PNG of objects copied in a FireCraft (onPicture(bytes, html or null)).
export function listenForPictures(accepts, onPicture) {
  document.addEventListener("paste", (event) => {
    const data = event.clipboardData;
    if (!data || !accepts()) return;
    let file = Array.from(data.files || []).find((f) => f.type.startsWith("image/"));
    if (!file && data.items) {
      const item = Array.from(data.items).find((i) => i.kind === "file" && i.type.startsWith("image/"));
      file = item ? item.getAsFile() : null;
    }
    let html = data.getData("text/html");
    if (!carriesPng(html)) html = null;
    if (!file && !html) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    (file ? readBytes(file) : Promise.resolve(new Uint8Array(0)))
      .then((bytes) => onPicture(bytes, html), (e) => console.warn("Could not read the pasted picture", e));
  }, true);
}

// Edit > Copy: copied objects' Fireworks PNG goes on the clipboard as a picture, which other
// applications paste. Browsers decode and re-encode it, dropping Fireworks' chunks (Chromium 156,
// Firefox 159), so the PNG also goes in HTML as an <img> data URL, which comes through
// unchanged: FireCraft (desktop, or another tab) pastes the objects from it. Fireworks MX reads
// only the picture. False where pictures can't be copied (ClipboardItem: Safari 13.1, Chrome 76,
// Firefox 127); FireCraft copies a note instead. Called during the copy event (eframe runs the
// app then), as Safari wants.
export function copyPicture(bytes) {
  if (!window.ClipboardItem || !navigator.clipboard || !navigator.clipboard.write) return false;
  try {
    const png = () => new Blob([bytes], { type: "image/png" });
    let text = "";
    for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    const html = new Blob([`<img src="data:image/png;base64,${btoa(text)}">`], { type: "text/html" });
    const write = (items) => navigator.clipboard.write([new ClipboardItem(items)]);
    write({ "image/png": png(), "text/html": html })
      // Chrome before 86 takes only a picture or text in a ClipboardItem.
      .catch(() => write({ "image/png": png() }))
      .catch((e) => console.warn("Could not copy the picture", e));
    return true;
  } catch (e) {
    console.warn("Could not copy the picture", e);
    return false;
  }
}

// Edit > Paste: the Clipboard API (the browser may ask the visitor first).
export const clipboardReadable = () => !!(navigator.clipboard && navigator.clipboard.read);
// The clipboard's first picture, and the HTML beside it, as { bytes, html }; null when it holds
// neither.
export async function readClipboardPicture() {
  for (const item of await navigator.clipboard.read()) {
    const type = item.types.find((t) => t.startsWith("image/"));
    let html = null;
    if (item.types.includes("text/html")) {
      html = new TextDecoder().decode(await readBytes(await item.getType("text/html")));
      if (!carriesPng(html)) html = null;
    }
    if (type || html) return { bytes: type ? await readBytes(await item.getType(type)) : new Uint8Array(0), html };
  }
  return null;
}

// File > New: the same, but only where the visitor has allowed reading the clipboard before, so
// nothing is ever asked (Chrome and Edge remember it; Firefox and Safari ask at every read and
// don't know this permission). Null otherwise, or when it can't be read now.
export async function peekClipboardPicture() {
  try {
    if (!clipboardReadable() || !navigator.permissions) return null;
    if ((await navigator.permissions.query({ name: "clipboard-read" })).state !== "granted") return null;
    return await readClipboardPicture();
  } catch {
    return null;
  }
}

// The interface's language, for the page and for the canvas egui has the browser draw characters on
// that its own fonts lack. By language the browser picks among fonts that draw a character
// differently: without it, Japanese punctuation and kanji came from Chinese fonts (2026-12-19). That
// canvas isn't on the page, so the page's language doesn't count for it; it needs its own.
const offPage = new Set();
const getContext = HTMLCanvasElement.prototype.getContext;
HTMLCanvasElement.prototype.getContext = function (kind, ...options) {
  if (kind === "2d" && !this.isConnected && !offPage.has(this)) {
    offPage.add(this);
    this.lang = document.documentElement.lang;
  }
  return getContext.call(this, kind, ...options);
};
export function setPageLanguage(code) {
  document.documentElement.lang = code;
  for (const canvas of offPage) {
    canvas.lang = code;
    canvas.width = canvas.width; // (forgets the font it found for the old language)
  }
}

export function canPickSave() {
  return !!window.showSaveFilePicker;
}

// Save picker types for an export, from its file name's extension.
const EXPORT_TYPES = {
  gif: { description: "GIF image", accept: { "image/gif": [".gif"] } },
  jpg: { description: "JPEG image", accept: { "image/jpeg": [".jpg", ".jpeg"] } },
  webp: { description: "WebP image", accept: { "image/webp": [".webp"] } },
  jxl: { description: "JPEG XL image", accept: { "image/jxl": [".jxl"] } },
  avif: { description: "AVIF image", accept: { "image/avif": [".avif"] } },
  tif: { description: "TIFF image", accept: { "image/tiff": [".tif", ".tiff"] } },
  bmp: { description: "BMP image", accept: { "image/bmp": [".bmp"] } },
  ico: { description: "Icon", accept: { "image/x-icon": [".ico"] } },
  act: { description: "Color table", accept: { "application/octet-stream": [".act"] } },
};
function typesFor(name) {
  const ext = (name.split(".").pop() || "").toLowerCase();
  return EXPORT_TYPES[ext] ? [EXPORT_TYPES[ext]] : TYPES;
}

// The chosen handle, or null when cancelled.
export async function pickAndWrite(suggestedName, bytes) {
  const handle = await orCancelled(window.showSaveFilePicker({ suggestedName, types: typesFor(suggestedName) }));
  if (handle) await write(handle, bytes);
  return handle;
}

// Whether the browser would still open a save window for the last click or key press. (Browsers with
// that window say so; the others download instead, which needs no click.)
export function canAskToSave() {
  const activation = navigator.userActivation;
  return !canPickSave() || !activation || activation.isActive;
}

// The slow part of exports (src/bin/export_worker.rs), in a worker. The page's loader sets
// firecraftExportWorker, which finds its files; the build for older browsers has none.
export function hasExportWorker() {
  return typeof window.firecraftExportWorker === "function" && typeof Worker === "function";
}

// Each message is a function to call and what it's given: { glue, wasm, work, args }. Its answer, if it
// has one, is the finished file. `glue` and `wasm`: addresses, or for the one-file build a Blob and bytes
// (opened from disk, a worker can't load an address its page made).
const EXPORT_WORKER = `
  let ready = null, start = 0, goes = false;
  onmessage = async (e) => {
    try {
      const { glue, wasm, work, args } = e.data;
      if (!ready) {
        importScripts(typeof glue === "string" ? glue : URL.createObjectURL(glue));
        ready = wasm_bindgen({ module_or_path: wasm });
      }
      await ready;
      // (From the first message, if it's all one piece of work.)
      if (!goes) start = performance.now();
      const tell = (from, to) => postMessage({ from, to, elapsed: (performance.now() - start) / 1000 });
      const done = wasm_bindgen[work](...args, tell);
      goes = done === true || (goes && !done);
      if (done && done.buffer) postMessage({ done }, [done.buffer]);
    } catch (error) {
      postMessage({ error: String((error && error.message) || error) });
    }
  };
`;
// A worker for each that wants one ("export", "preview"), while it has work or its program may be of
// use again.
const exportWorkers = {};

// `args`: bytes first (handed over, not copied).
export function startExportWork(what, work, args, onStep, onDone, onError) {
  if (!exportWorkers[what]) {
    const address = URL.createObjectURL(new Blob([EXPORT_WORKER], { type: "text/javascript" }));
    try {
      exportWorkers[what] = new Worker(address);
    } catch (e) {
      onError(String(e.message || e));
      return;
    } finally {
      // (Not at once: the worker may not have read it yet.)
      setTimeout(() => URL.revokeObjectURL(address), 60000);
    }
  }
  const worker = exportWorkers[what];
  // A message may still be on its way from a worker that was stopped.
  const current = (f) => (e) => { if (worker === exportWorkers[what]) f(e); };
  worker.onmessage = current(({ data }) => {
    if (data.done) onDone(data.done);
    else if (data.error !== undefined) onError(data.error);
    else onStep(data.from, data.to, data.elapsed);
  });
  worker.onerror = current((e) => {
    e.preventDefault();
    onError(e.message || "the worker stopped");
  });
  // (One promise for all its messages, which so keep their order.)
  worker.files = worker.files || window.firecraftExportWorker();
  worker.files.then(
    current(({ glue, wasm }) => worker.postMessage({ glue, wasm, work, args }, [args[0].buffer])),
    current((e) => onError(String((e && e.message) || e))));
}

export function stopExportWork(what) {
  if (exportWorkers[what]) exportWorkers[what].terminate();
  exportWorkers[what] = null;
}

// File > Open Recent: the recent files' handles, kept in IndexedDB (which can store file handles)
// so they can be opened again on a later visit.
function recentDb() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open("firecraft-recent", 1);
    req.onupgradeneeded = () => req.result.createObjectStore("handles");
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}
const finished = (tx) => new Promise((resolve, reject) => {
  tx.oncomplete = resolve;
  tx.onerror = () => reject(tx.error);
  tx.onabort = () => reject(tx.error);
});

// Keep `entries` ([{ path, handle }]) and forget the handles of paths no longer in `paths`.
export async function keepRecent(paths, entries) {
  try {
    const db = await recentDb();
    const tx = db.transaction("handles", "readwrite");
    const store = tx.objectStore("handles");
    for (const { path, handle } of entries) store.put(handle, path);
    const keys = store.getAllKeys();
    keys.onsuccess = () => {
      for (const k of keys.result) if (!paths.includes(k)) store.delete(k);
    };
    await finished(tx);
    db.close();
  } catch (e) {
    console.warn("Could not keep the recent files", e);
  }
}

// A recent file read again: { bytes, handle }. `handle`: the one held this visit, or null to
// look it up. The browser may ask the visitor for permission to read it.
export async function reopenFile(path, handle) {
  if (!handle) {
    const db = await recentDb();
    const tx = db.transaction("handles");
    const req = tx.objectStore("handles").get(path);
    await finished(tx);
    db.close();
    handle = req.result;
    if (!handle) throw new Error("the browser no longer has this file");
  }
  if ((await handle.queryPermission({ mode: "read" })) !== "granted" &&
      (await handle.requestPermission({ mode: "read" })) !== "granted") {
    throw new Error("permission to read it was refused");
  }
  const file = await handle.getFile();
  return { bytes: new Uint8Array(await file.arrayBuffer()), handle };
}

// The handle, or null when the user refused write access. (A file from Open is read-only until
// its first save; the browser asks then.)
export async function writeTo(handle, bytes) {
  if ((await handle.requestPermission({ mode: "readwrite" })) !== "granted") return null;
  await write(handle, bytes);
  return handle;
}
"#)]
    extern "C" {
        #[wasm_bindgen(js_name = pickAndRead)]
        fn pick_and_read(images: bool) -> Promise;
        #[wasm_bindgen(js_name = pickAndRead)]
        fn pick_palette_and_read(kind: &str) -> Promise;
        #[wasm_bindgen(js_name = setPageLanguage)]
        fn set_page_language(code: &str);
        #[wasm_bindgen(js_name = canPickSave)]
        fn can_pick_save() -> bool;
        #[wasm_bindgen(js_name = canAskToSave)]
        fn can_ask_to_save() -> bool;
        #[wasm_bindgen(js_name = hasExportWorker)]
        fn has_export_worker() -> bool;
        #[wasm_bindgen(js_name = startExportWork)]
        fn start_export_work(
            what: &str,
            work: &str,
            args: &js_sys::Array,
            on_step: &Closure<dyn Fn(f32, f32, f64)>,
            on_done: &Closure<dyn Fn(Uint8Array)>,
            on_error: &Closure<dyn Fn(String)>,
        );
        #[wasm_bindgen(js_name = stopExportWork)]
        fn stop_export_work(what: &str);
        #[wasm_bindgen(js_name = pickAndWrite)]
        fn pick_and_write(suggested: &str, bytes: &Uint8Array) -> Promise;
        #[wasm_bindgen(js_name = pickFolder)]
        fn pick_folder(kind: &str) -> Promise;
        #[wasm_bindgen(js_name = storedFiles)]
        fn stored_files(kind: &str) -> Promise;
        #[wasm_bindgen(js_name = storedFonts)]
        fn stored_fonts(kind: &str) -> Promise;
        #[wasm_bindgen(js_name = listenForFontFolders)]
        fn listen_for_font_folders(
            kind: &str,
            on_fonts: &Closure<dyn Fn(JsValue)>,
            on_error: &Closure<dyn Fn(JsValue)>,
            on_importing: &Closure<dyn Fn(i32)>,
            on_progress: &Closure<dyn Fn(bool, u32, u32)>,
        );
        #[wasm_bindgen(js_name = cancelFontImport)]
        fn cancel_font_import();
        #[wasm_bindgen(js_name = siteFontKept)]
        fn site_font_kept(file: &str) -> Promise;
        #[wasm_bindgen(js_name = keptSiteFont)]
        fn kept_site_font(file: &str) -> Promise;
        #[wasm_bindgen(js_name = downloadSiteFont)]
        fn download_site_font(file: &str) -> Promise;
        #[wasm_bindgen(js_name = keepSiteFont)]
        fn keep_site_font(file: &str, bytes: &Uint8Array) -> Promise;
        #[wasm_bindgen(js_name = readFolderFonts)]
        fn read_folder_fonts(indices: &[u32]) -> Promise;
        #[wasm_bindgen(js_name = canUseLocalFonts)]
        fn can_use_local_fonts() -> bool;
        #[wasm_bindgen(js_name = localFontsGranted)]
        fn local_fonts_granted() -> Promise;
        #[wasm_bindgen(js_name = queryLocalFontNames)]
        fn query_local_font_names() -> Promise;
        #[wasm_bindgen(js_name = readLocalFont)]
        fn read_local_font(name: &str) -> Promise;
        #[wasm_bindgen(js_name = writeTo)]
        fn write_to(handle: &JsValue, bytes: &Uint8Array) -> Promise;
        #[wasm_bindgen(js_name = listenForPictures)]
        fn listen_for_pictures(accepts: &Closure<dyn Fn() -> bool>, on_picture: &Closure<dyn Fn(Uint8Array, JsValue)>);
        #[wasm_bindgen(js_name = copyPicture)]
        fn copy_picture(bytes: &Uint8Array) -> bool;
        #[wasm_bindgen(js_name = clipboardReadable)]
        fn clipboard_readable() -> bool;
        #[wasm_bindgen(js_name = readClipboardPicture)]
        fn read_clipboard_picture() -> Promise;
        #[wasm_bindgen(js_name = peekClipboardPicture)]
        fn peek_clipboard_picture() -> Promise;
        #[wasm_bindgen(js_name = keepRecent)]
        fn keep_recent(paths: &js_sys::Array, entries: &js_sys::Array) -> Promise;
        #[wasm_bindgen(js_name = reopenFile)]
        fn reopen_file(path: &str, handle: &JsValue) -> Promise;
    }

    /// (document path or name, bytes), or why the file could not be read.
    type OpenedFile = Result<(String, Vec<u8>), String>;

    /// (file name, contents) of the images in a folder.
    type FolderFiles = Vec<(String, Vec<u8>)>;

    /// Which folder setting was browsed for, and the folder's name or why it could not be read.
    type PickedFolder = (FolderKind, Result<String, String>);

    /// Prefix of the document path of a file we hold a handle for. Browsers don't reveal real
    /// paths; this one is unique (two files can share a name; the number starts from the time
    /// of the visit, so paths kept for File > Open Recent stay unique across visits) and still
    /// ends in the file name.
    const HANDLE_PATH: &str = "browser-file:/";

    /// A font file of the Fonts folder: what its fonts are called (lower case), and their families.
    #[derive(Default)]
    struct FolderFont {
        names: HashSet<String>,
        families: Vec<String>,
    }

    /// The file with a language's free font on FireCraft's site (fetch_fonts.py).
    fn site_file(language: Cjk) -> &'static str {
        match language {
            Cjk::Japanese => "NotoSansJP.ttf.gz",
            Cjk::Korean => "NotoSansKR.ttf.gz",
            Cjk::Chinese => "NotoSansSC.ttf.gz",
        }
    }

    /// A font file from the site, unpacked (a server may have done that already). Done here, not
    /// by the browser: only newer ones can.
    fn unpack_font(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
        use std::io::Read as _;
        let font = if bytes.starts_with(&[0x1f, 0x8b]) {
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(bytes.as_slice())
                .read_to_end(&mut out)
                .map_err(|e| e.to_string())?;
            out
        } else {
            bytes
        };
        // (a site's "not found" page isn't a font)
        if firecraft_text::Font::names_in(&font).is_empty() {
            return Err("the file isn't a font".to_owned());
        }
        Ok(font)
    }

    /// State the asynchronous browser callbacks share with the app.
    struct Shared {
        ctx: egui::Context,
        opened: RefCell<Vec<OpenedFile>>,
        image: RefCell<Option<OpenedFile>>,
        palette: RefCell<Option<OpenedFile>>,
        saved: RefCell<Option<SaveStatus>>,
        handles: RefCell<HashMap<String, JsValue>>,
        next_handle: Cell<u64>,
        folders: RefCell<HashMap<FolderKind, FolderFiles>>,
        folder_revision: Cell<u64>,
        picked_folder: RefCell<Option<PickedFolder>>,
        local_families: RefCell<Vec<String>>,
        local_names: RefCell<HashSet<String>>,
        local_requested: RefCell<HashSet<String>>,
        /// The Fonts folder's files, in the order the page's script keeps them.
        folder_fonts: RefCell<Vec<FolderFont>>,
        folder_requested: RefCell<HashSet<u32>>,
        /// The site's fonts; none listed: whether an earlier visit kept it isn't known yet.
        site_fonts: RefCell<HashMap<Cjk, FontDownload>>,
        fonts_status: RefCell<Option<Result<usize, String>>>,
        /// How many readings of fonts are under way (`FontAccess::Loading`): the kept Fonts
        /// folder, one chosen, dropped or pasted, the browser's installed fonts.
        fonts_loading: Cell<i32>,
        /// How many imports of a chosen, dropped or pasted Fonts folder are under way (one).
        fonts_importing: Cell<i32>,
        /// Whether the import under way is keeping the files (else reading their names).
        fonts_keeping: Cell<bool>,
        /// An import was cancelled: the restore after it says nothing about the files not kept.
        import_cancelled: Cell<bool>,
        /// How many of how many font files the reading under way has read (0, 0: not known).
        fonts_progress: Cell<(u32, u32)>,
        /// The kept Fonts folder lacked files (kept, of total): the page was left before all were
        /// kept. Told once.
        kept_fonts: RefCell<Option<KeptFonts>>,
        /// Whether a pasted picture should come in now (`Platform::set_accepts_pictures`).
        accepts_pictures: Cell<bool>,
        pasted: RefCell<Vec<HostPaste>>,
        work_news: RefCell<Vec<(WorkFor, WorkNews)>>,
    }

    fn worker_name(what: WorkFor) -> &'static str {
        match what {
            WorkFor::Export => "export",
            WorkFor::Preview => "preview",
        }
    }

    /// What a worker for slow exports calls.
    struct WorkerCalls {
        step: Closure<dyn Fn(f32, f32, f64)>,
        optimized: Closure<dyn Fn(Uint8Array)>,
        encoded: Closure<dyn Fn(Uint8Array)>,
        error: Closure<dyn Fn(String)>,
    }

    impl WorkerCalls {
        fn new(shared: &Rc<Shared>, what: WorkFor) -> Self {
            let tell = |shared: &Rc<Shared>| {
                let shared = shared.clone();
                move |news| {
                    shared.work_news.borrow_mut().push((what, news));
                    shared.ctx.request_repaint();
                }
            };
            let (step, optimized, encoded, error) = (tell(shared), tell(shared), tell(shared), tell(shared));
            Self {
                step: Closure::new(move |from, to, elapsed| step(WorkNews::Step { step: ExportStep { from, to }, elapsed })),
                optimized: Closure::new(move |bytes: Uint8Array| optimized(WorkNews::Optimized(bytes.to_vec()))),
                encoded: Closure::new(move |bytes: Uint8Array| {
                    encoded(match Exported::read(&mut JsBytes::new(bytes)) {
                        Ok(e) => WorkNews::Encoded(Box::new(e)),
                        Err(e) => WorkNews::Failed(e.to_string()),
                    });
                }),
                error: Closure::new(move |e| error(WorkNews::Failed(e))),
            }
        }
    }

    impl Shared {
        /// Keep `handle` and return the document path that refers to it.
        fn remember(&self, handle: JsValue, name: &str) -> String {
            let id = self.next_handle.get();
            self.next_handle.set(id + 1);
            let path = format!("{HANDLE_PATH}{id}/{name}");
            self.handles.borrow_mut().insert(path.clone(), handle);
            path
        }

        fn finish_open(&self, file: OpenedFile) {
            self.opened.borrow_mut().push(file);
            self.ctx.request_repaint();
        }

        fn finish_image(&self, file: OpenedFile) {
            *self.image.borrow_mut() = Some(file);
            self.ctx.request_repaint();
        }

        fn set_folder(&self, kind: FolderKind, files: FolderFiles) {
            self.folders.borrow_mut().insert(kind, files);
            self.folder_revision.set(self.folder_revision.get() + 1);
            self.ctx.request_repaint();
        }

        /// The Fonts folder's fonts, from the faces the script's worker read (`readFaces`).
        fn set_folder_fonts(&self, files: &JsValue) {
            let names = |file: JsValue| -> FolderFont {
                let mut font = FolderFont::default();
                for face in js_sys::Array::from(&file).iter() {
                    for n in firecraft_text::Font::names_in(&Uint8Array::new(&face).to_vec()) {
                        let all = [&n.family, &n.legacy_family, &n.full_name, &n.ps_name];
                        font.names.extend(all.into_iter().filter(|s| !s.is_empty()).map(|s| s.to_lowercase()));
                        if !n.family.is_empty() && !font.families.contains(&n.family) {
                            font.families.push(n.family);
                        }
                    }
                }
                font
            };
            *self.folder_fonts.borrow_mut() = js_sys::Array::from(files).iter().map(names).collect();
            self.folder_requested.borrow_mut().clear();
            self.folder_revision.set(self.folder_revision.get() + 1);
            self.ctx.request_repaint();
        }

        /// The Fonts folder's files with the styles of the family `name` belongs to, not read yet.
        fn folder_files_of(&self, name: &str) -> Vec<u32> {
            let fonts = self.folder_fonts.borrow();
            let name = name.to_lowercase();
            let families: HashSet<&String> = fonts
                .iter()
                .filter(|f| f.names.contains(&name))
                .flat_map(|f| &f.families)
                .collect();
            let mut requested = self.folder_requested.borrow_mut();
            (0u32..)
                .zip(fonts.iter())
                .filter(|(_, f)| f.families.iter().any(|x| families.contains(x)))
                .map(|(i, _)| i)
                .filter(|&i| requested.insert(i))
                .collect()
        }

        /// Add fonts a script is reading to those text can use.
        /// How many files came.
        async fn add_fonts(&self, reading: Promise) -> usize {
            match JsFuture::from(reading).await {
                Ok(files) => {
                    let files = folder_entries(&files);
                    let count = files.len();
                    self.add_font_files(files);
                    count
                }
                Err(e) => {
                    log::warn!("Could not read a font: {}", error_text(&e));
                    0
                }
            }
        }

        fn add_font_files(&self, files: FolderFiles) {
            let mut all = self
                .folders
                .borrow()
                .get(&FolderKind::InstalledFonts)
                .cloned()
                .unwrap_or_default();
            for file in files {
                if !all.iter().any(|(n, _)| *n == file.0) {
                    all.push(file);
                }
            }
            self.set_folder(FolderKind::InstalledFonts, all);
        }

        fn site_font(&self, language: Cjk) -> FontDownload {
            self.site_fonts
                .borrow()
                .get(&language)
                .cloned()
                .unwrap_or(FontDownload::Checking)
        }

        fn set_site_font(&self, language: Cjk, state: FontDownload) {
            self.site_fonts.borrow_mut().insert(language, state);
            self.ctx.request_repaint();
        }

        /// Download one of the site's fonts and keep it.
        async fn download_site_font(&self, language: Cjk) {
            let file = site_file(language);
            let read = match JsFuture::from(download_site_font(file)).await {
                Ok(bytes) => {
                    let bytes = Uint8Array::new(&bytes);
                    unpack_font(bytes.to_vec()).map(|font| (bytes, font))
                }
                Err(e) => Err(error_text(&e)),
            };
            match read {
                Ok((bytes, font)) => {
                    self.set_site_font(language, FontDownload::Done);
                    self.add_font_files(vec![(file.to_owned(), font)]);
                    let _ = JsFuture::from(keep_site_font(file, &bytes)).await;
                }
                Err(e) => self.set_site_font(language, FontDownload::Failed(e)),
            }
        }

        /// One of them kept on an earlier visit, as any font on offer. Offered for download again
        /// should it be gone or damaged.
        async fn load_kept_site_font(&self, language: Cjk) {
            let file = site_file(language);
            let font = JsFuture::from(kept_site_font(file))
                .await
                .ok()
                .filter(|bytes| !bytes.is_null())
                .and_then(|bytes| unpack_font(Uint8Array::new(&bytes).to_vec()).ok());
            match font {
                Some(font) => self.add_font_files(vec![(file.to_owned(), font)]),
                None => {
                    self.set_site_font(language, FontDownload::Offered);
                    self.folder_revision.set(self.folder_revision.get() + 1);
                }
            }
        }

        /// Fonts started (+1) or stopped (-1) being read.
        fn fonts_reading(&self, change: i32) {
            self.fonts_loading.set((self.fonts_loading.get() + change).max(0));
            self.progress_done();
        }

        /// An import of a chosen, dropped or pasted Fonts folder started (+1) or ended (-1).
        fn fonts_importing(&self, change: i32) {
            self.fonts_importing.set((self.fonts_importing.get() + change).max(0));
            self.progress_done();
        }

        /// No reading or import under way: no progress to show.
        fn progress_done(&self) {
            if self.fonts_loading.get() == 0 && self.fonts_importing.get() == 0 {
                self.fonts_progress.set((0, 0));
                self.fonts_keeping.set(false);
            }
            self.ctx.request_repaint();
        }

        /// The Fonts folder kept on an earlier visit (or by an import cancelled just now), offered
        /// again. Fast: the faces read from its files are kept with them.
        async fn restore_fonts(&self) {
            self.fonts_reading(1);
            if let Ok(found) = JsFuture::from(stored_fonts(storage_name(FolderKind::Fonts))).await {
                let faces = field(&found, "faces");
                if js_sys::Array::from(&faces).length() > 0 {
                    self.set_folder_fonts(&faces);
                }
                let count = |name| field(&found, name).as_f64().unwrap_or(0.0) as u32;
                let (kept, total) = (count("kept"), count("total"));
                if let Some(error) = field(&found, "error").as_string() {
                    *self.kept_fonts.borrow_mut() = Some(KeptFonts::NotRead(error));
                } else if kept < total && !self.import_cancelled.get() {
                    *self.kept_fonts.borrow_mut() = Some(KeptFonts::CutShort { kept, total });
                }
            }
            self.import_cancelled.set(false);
            self.fonts_reading(-1);
        }

        /// An import of the Fonts folder failed, or (Cancel) stopped: say why, or offer what's kept.
        fn import_failed(self: &Rc<Self>, e: &JsValue) {
            if field(e, "cancelled").is_truthy() {
                let shared = self.clone();
                spawn_local(async move { shared.restore_fonts().await });
            } else {
                self.finish_folder(FolderKind::Fonts, Err(error_text(e)));
            }
        }

        /// Find out which fonts are on offer, keeping the outcome for the app.
        async fn query_local_fonts(&self) {
            self.fonts_reading(1);
            let strings = |v: &JsValue| -> Vec<String> {
                js_sys::Array::from(v)
                    .iter()
                    .filter_map(|x| x.as_string())
                    .collect()
            };
            let status = match JsFuture::from(query_local_font_names()).await {
                Ok(found) => {
                    let mut families = strings(&field(&found, "families"));
                    let names: HashSet<String> = strings(&field(&found, "names")).into_iter().collect();
                    for unclear in js_sys::Array::from(&field(&found, "unclear")).iter() {
                        // The families its fonts name, if the browser finds fonts by those.
                        let own: HashSet<String> = js_sys::Array::from(&field(&unclear, "faces"))
                            .iter()
                            .flat_map(|face| firecraft_text::Font::names_in(&Uint8Array::new(&face).to_vec()))
                            .map(|n| n.family)
                            .filter(|family| names.contains(family))
                            .collect();
                        if !own.is_empty() {
                            let shown = text_field(&unclear, "family");
                            families.retain(|f| *f != shown);
                            families.extend(own);
                        }
                    }
                    *self.local_names.borrow_mut() = names;
                    let count = families.len();
                    *self.local_families.borrow_mut() = families;
                    self.folder_revision.set(self.folder_revision.get() + 1);
                    Ok(count)
                }
                Err(e) => Err(error_text(&e)),
            };
            *self.fonts_status.borrow_mut() = Some(status);
            self.fonts_reading(-1);
        }

        fn finish_folder(&self, kind: FolderKind, folder: Result<String, String>) {
            *self.picked_folder.borrow_mut() = Some((kind, folder));
            self.ctx.request_repaint();
        }

        /// The Fonts folder was chosen, dropped or pasted (`chooseFonts`' answer).
        fn finish_fonts(&self, picked: &JsValue) {
            self.set_folder_fonts(&field(picked, "fonts"));
            if let Some(error) = field(picked, "notKept").as_string() {
                *self.kept_fonts.borrow_mut() = Some(KeptFonts::NotKept(error));
            }
            self.finish_folder(FolderKind::Fonts, Ok(text_field(picked, "folder")));
        }

        fn finish_paste(&self, pasted: HostPaste) {
            self.pasted.borrow_mut().push(pasted);
            self.ctx.request_repaint();
        }

        fn finish_save(&self, status: SaveStatus) {
            *self.saved.borrow_mut() = Some(status);
            self.ctx.request_repaint();
        }
    }

    /// What `readClipboardPicture` found.
    fn clipboard_picture(read: &JsValue) -> ClipboardPicture {
        ClipboardPicture {
            picture: Uint8Array::new(&field(read, "bytes")).to_vec(),
            html: field(read, "html").as_string(),
        }
    }

    struct Browser {
        shared: Rc<Shared>,
        export_worker: WorkerCalls,
        preview_worker: WorkerCalls,
    }

    impl Browser {
        fn new(ctx: egui::Context) -> Self {
            let shared = Rc::new(Shared {
                ctx,
                opened: RefCell::default(),
                image: RefCell::default(),
                palette: RefCell::default(),
                saved: RefCell::default(),
                handles: RefCell::default(),
                next_handle: Cell::new(js_sys::Date::now() as u64),
                folders: RefCell::default(),
                folder_revision: Cell::new(0),
                picked_folder: RefCell::default(),
                local_families: RefCell::default(),
                local_names: RefCell::default(),
                local_requested: RefCell::default(),
                folder_fonts: RefCell::default(),
                folder_requested: RefCell::default(),
                site_fonts: RefCell::default(),
                fonts_status: RefCell::default(),
                fonts_loading: Cell::new(0),
                fonts_importing: Cell::new(0),
                fonts_keeping: Cell::new(false),
                import_cancelled: Cell::new(false),
                fonts_progress: Cell::new((0, 0)),
                kept_fonts: RefCell::default(),
                accepts_pictures: Cell::new(false),
                pasted: RefCell::default(),
                work_news: RefCell::default(),
            });
            let worker = |what| WorkerCalls::new(&shared, what);
            let (export_worker, preview_worker) = (worker(WorkFor::Export), worker(WorkFor::Preview));
            let browser = Self { export_worker, preview_worker, shared };
            // Ctrl+V with a picture on the clipboard. The listener lasts as long as the page.
            {
                let shared = browser.shared.clone();
                let accepts = Closure::<dyn Fn() -> bool>::new(move || shared.accepts_pictures.get());
                let shared = browser.shared.clone();
                let on_picture = Closure::<dyn Fn(Uint8Array, JsValue)>::new(move |bytes: Uint8Array, html: JsValue| {
                    shared.finish_paste(HostPaste::Picture(ClipboardPicture {
                        picture: bytes.to_vec(),
                        html: html.as_string(),
                    }));
                });
                listen_for_pictures(&accepts, &on_picture);
                accepts.forget();
                on_picture.forget();
            }
            // The site's fonts, downloaded on an earlier visit.
            for language in Cjk::ALL {
                let shared = browser.shared.clone();
                spawn_local(async move {
                    let kept = JsFuture::from(site_font_kept(site_file(language))).await;
                    let kept = kept.is_ok_and(|k| k.is_truthy());
                    shared.set_site_font(language, if kept { FontDownload::Kept } else { FontDownload::Offered });
                    // (one more font on offer)
                    shared.folder_revision.set(shared.folder_revision.get() + 1);
                });
            }
            // A folder of fonts dropped on the page or pasted.
            {
                let shared = browser.shared.clone();
                let on_fonts = Closure::<dyn Fn(JsValue)>::new(move |picked: JsValue| shared.finish_fonts(&picked));
                let shared = browser.shared.clone();
                let on_error = Closure::<dyn Fn(JsValue)>::new(move |e: JsValue| shared.import_failed(&e));
                let shared = browser.shared.clone();
                let on_importing = Closure::<dyn Fn(i32)>::new(move |change: i32| shared.fonts_importing(change));
                let shared = browser.shared.clone();
                let on_progress = Closure::<dyn Fn(bool, u32, u32)>::new(move |keeping: bool, done: u32, total: u32| {
                    shared.fonts_keeping.set(keeping);
                    shared.fonts_progress.set((done, total));
                    shared.ctx.request_repaint();
                });
                listen_for_font_folders(
                    storage_name(FolderKind::Fonts),
                    &on_fonts,
                    &on_error,
                    &on_importing,
                    &on_progress,
                );
                on_fonts.forget();
                on_error.forget();
                on_importing.forget();
                on_progress.forget();
            }
            // Permission given on an earlier visit: no need to ask again.
            {
                let shared = browser.shared.clone();
                spawn_local(async move {
                    let granted = JsFuture::from(local_fonts_granted()).await;
                    if granted.is_ok_and(|g| g.is_truthy()) {
                        shared.query_local_fonts().await;
                    }
                });
            }
            // Folders chosen in earlier visits.
            {
                let shared = browser.shared.clone();
                spawn_local(async move { shared.restore_fonts().await });
            }
            for kind in [FolderKind::Textures, FolderKind::Patterns] {
                let shared = browser.shared.clone();
                spawn_local(async move {
                    if let Ok(files) = JsFuture::from(stored_files(storage_name(kind))).await {
                        let files = folder_entries(&files);
                        if !files.is_empty() {
                            shared.set_folder(kind, files);
                        }
                    }
                });
            }
            browser
        }

        /// Report `writing` when it finishes. It resolves to the file handle, or null when
        /// cancelled. `path` is the document path of a handle we already hold.
        fn track_save(&self, writing: Promise, path: Option<String>) -> SaveStatus {
            let shared = self.shared.clone();
            spawn_local(async move {
                let status = match JsFuture::from(writing).await {
                    Ok(handle) if handle.is_null() => SaveStatus::Cancelled,
                    Ok(handle) => SaveStatus::Saved(path.unwrap_or_else(|| {
                        let name = text_field(&handle, "name");
                        shared.remember(handle, &name)
                    })),
                    Err(e) => SaveStatus::Failed(error_text(&e)),
                };
                shared.finish_save(status);
            });
            SaveStatus::Pending
        }
    }

    impl Platform for Browser {
        fn read_dropped(&mut self, file: egui::DroppedFileHandle) {
            let shared = self.shared.clone();
            spawn_local(async move {
                let name = file.path().display().to_string();
                let read = file.bytes_async().await;
                shared.finish_open(
                    read.map(|bytes| (name.clone(), bytes))
                        .map_err(|e| format!("Could not read {name}: {e}")),
                );
            });
        }

        fn can_reopen(&self, path: &str) -> bool {
            path.starts_with(HANDLE_PATH)
        }

        fn reopen(&mut self, path: &str) -> Option<Result<Vec<u8>, String>> {
            let held = self.shared.handles.borrow().get(path).cloned();
            let reading = reopen_file(path, &held.unwrap_or(JsValue::NULL));
            let shared = self.shared.clone();
            let path = path.to_owned();
            spawn_local(async move {
                match JsFuture::from(reading).await {
                    Ok(file) => {
                        shared.handles.borrow_mut().insert(path.clone(), field(&file, "handle"));
                        let bytes = Uint8Array::new(&field(&file, "bytes")).to_vec();
                        shared.finish_open(Ok((path, bytes)));
                    }
                    Err(e) => {
                        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                        shared.finish_open(Err(format!("Could not open {name}: {}", error_text(&e))));
                    }
                }
            });
            None
        }

        fn language_changed(&mut self, code: &str) {
            set_page_language(code);
            // Characters the browser has drawn already are drawn again (there are no providers
            // here: setting them makes egui start its fonts afresh).
            self.shared.ctx.set_font_providers(Vec::new());
        }

        fn recent_changed(&mut self, paths: &[String]) {
            let list = js_sys::Array::new();
            let entries = js_sys::Array::new();
            let handles = self.shared.handles.borrow();
            for p in paths {
                list.push(&JsValue::from_str(p));
                if let Some(h) = handles.get(p) {
                    let entry = js_sys::Object::new();
                    let _ = Reflect::set(&entry, &"path".into(), &JsValue::from_str(p));
                    let _ = Reflect::set(&entry, &"handle".into(), h);
                    entries.push(&entry);
                }
            }
            let keeping = keep_recent(&list, &entries);
            spawn_local(async move {
                let _ = JsFuture::from(keeping).await;
            });
        }

        fn take_opened(&mut self) -> Vec<OpenedFile> {
            std::mem::take(&mut *self.shared.opened.borrow_mut())
        }

        fn set_accepts_pictures(&mut self, accepts: bool) {
            self.shared.accepts_pictures.set(accepts);
        }

        fn can_read_clipboard(&self) -> bool {
            clipboard_readable()
        }

        fn copy_picture(&mut self, png: &[u8]) -> bool {
            copy_picture(&Uint8Array::from(png))
        }

        fn read_clipboard(&mut self) {
            let reading = read_clipboard_picture();
            let shared = self.shared.clone();
            spawn_local(async move {
                let read = match JsFuture::from(reading).await {
                    Ok(read) if read.is_null() => Ok(None),
                    Ok(read) => Ok(Some(clipboard_picture(&read))),
                    Err(e) => Err(error_text(&e)),
                };
                shared.finish_paste(HostPaste::Read(read));
            });
        }

        fn peek_clipboard(&mut self) {
            let reading = peek_clipboard_picture();
            let shared = self.shared.clone();
            spawn_local(async move {
                if let Ok(read) = JsFuture::from(reading).await
                    && !read.is_null()
                {
                    shared.finish_paste(HostPaste::NewDocument(clipboard_picture(&read)));
                }
            });
        }

        fn take_pasted(&mut self) -> Vec<HostPaste> {
            std::mem::take(&mut *self.shared.pasted.borrow_mut())
        }

        fn take_saved(&mut self) -> Option<SaveStatus> {
            self.shared.saved.borrow_mut().take()
        }

        fn open_file(&mut self) -> Option<(String, Vec<u8>)> {
            let picking = pick_and_read(false);
            let shared = self.shared.clone();
            spawn_local(async move {
                match picked_file(picking).await {
                    Ok(None) => {}
                    Ok(Some(file)) => {
                        let path = if file.handle.is_undefined() {
                            file.name
                        } else {
                            shared.remember(file.handle, &file.name)
                        };
                        shared.finish_open(Ok((path, file.bytes)));
                    }
                    Err(e) => shared.finish_open(Err(e)),
                }
            });
            None
        }

        fn open_image(&mut self) -> Option<(String, Vec<u8>)> {
            let picking = pick_and_read(true);
            let shared = self.shared.clone();
            spawn_local(async move {
                match picked_file(picking).await {
                    Ok(None) => {}
                    Ok(Some(file)) => shared.finish_image(Ok((file.name, file.bytes))),
                    Err(e) => shared.finish_image(Err(e)),
                }
            });
            None
        }

        fn pick_folder(&mut self, kind: FolderKind) -> Option<String> {
            let picking = pick_folder(storage_name(kind));
            let shared = self.shared.clone();
            spawn_local(async move {
                match JsFuture::from(picking).await {
                    Ok(picked) if picked.is_null() => {}
                    Ok(picked) if kind == FolderKind::Fonts => shared.finish_fonts(&picked),
                    Ok(picked) => {
                        shared.set_folder(kind, folder_entries(&field(&picked, "files")));
                        shared.finish_folder(kind, Ok(text_field(&picked, "folder")));
                    }
                    Err(e) if kind == FolderKind::Fonts => shared.import_failed(&e),
                    Err(e) => shared.finish_folder(kind, Err(error_text(&e))),
                }
            });
            None
        }

        fn take_folder(&mut self) -> Option<PickedFolder> {
            self.shared.picked_folder.borrow_mut().take()
        }

        fn folder_files(&self, kind: FolderKind) -> FolderFiles {
            self.shared
                .folders
                .borrow()
                .get(&kind)
                .cloned()
                .unwrap_or_default()
        }

        fn folder_revision(&self) -> u64 {
            self.shared.folder_revision.get()
        }

        fn font_download(&self, language: Cjk) -> FontDownload {
            self.shared.site_font(language)
        }

        fn download_font(&mut self, language: Cjk) {
            self.shared.set_site_font(language, FontDownload::Loading);
            let shared = self.shared.clone();
            spawn_local(async move { shared.download_site_font(language).await });
        }

        fn font_access(&self) -> FontAccess {
            let import = self.shared.fonts_importing.get() > 0;
            if import || self.shared.fonts_loading.get() > 0 {
                let (done, total) = self.shared.fonts_progress.get();
                FontAccess::Loading(FontLoading { done, total, keeping: self.shared.fonts_keeping.get(), import })
            } else if !self.shared.local_families.borrow().is_empty() || !self.shared.folder_fonts.borrow().is_empty() {
                FontAccess::Ready
            } else if can_use_local_fonts() {
                FontAccess::Ask
            } else {
                FontAccess::Folder
            }
        }

        fn request_fonts(&mut self) {
            let shared = self.shared.clone();
            spawn_local(async move { shared.query_local_fonts().await });
        }

        fn take_fonts_status(&mut self) -> Option<Result<usize, String>> {
            self.shared.fonts_status.borrow_mut().take()
        }

        fn take_kept_fonts(&mut self) -> Option<KeptFonts> {
            self.shared.kept_fonts.borrow_mut().take()
        }

        fn cancel_font_import(&mut self) {
            if self.shared.fonts_importing.get() > 0 {
                self.shared.import_cancelled.set(true);
                cancel_font_import();
            }
        }

        fn installed_fonts(&self) -> Vec<String> {
            let mut families = self.shared.local_families.borrow().clone();
            families.extend(self.shared.folder_fonts.borrow().iter().flat_map(|f| f.families.clone()));
            let here = |l: &Cjk| matches!(self.shared.site_font(*l), FontDownload::Kept | FontDownload::Done);
            families.extend(Cjk::ALL.into_iter().filter(here).map(|l| l.family().to_owned()));
            families.sort_unstable();
            families.dedup();
            families
        }

        fn load_installed_font(&mut self, name: &str) {
            let site = Cjk::ALL.into_iter().find(|l| l.family() == name);
            if let Some(language) = site.filter(|&l| self.shared.site_font(l) == FontDownload::Kept) {
                // (Done: asked for once)
                self.shared.set_site_font(language, FontDownload::Done);
                let shared = self.shared.clone();
                spawn_local(async move { shared.load_kept_site_font(language).await });
                return;
            }
            if self.shared.local_names.borrow().contains(name) {
                if self.shared.local_requested.borrow_mut().insert(name.to_owned()) {
                    let (reading, shared) = (read_local_font(name), self.shared.clone());
                    spawn_local(async move {
                        shared.add_fonts(reading).await;
                    });
                }
                return;
            }
            let files = self.shared.folder_files_of(name);
            if !files.is_empty() {
                let (reading, shared) = (read_folder_fonts(&files), self.shared.clone());
                spawn_local(async move {
                    if shared.add_fonts(reading).await < files.len() {
                        // Asked for again when text next needs them.
                        let mut requested = shared.folder_requested.borrow_mut();
                        files.iter().for_each(|i| {
                            requested.remove(i);
                        });
                    }
                });
            }
        }

        fn take_image(&mut self) -> Option<OpenedFile> {
            self.shared.image.borrow_mut().take()
        }

        fn open_palette(&mut self) -> Option<(String, Vec<u8>)> {
            let picking = pick_palette_and_read("palette");
            let shared = self.shared.clone();
            spawn_local(async move {
                let read = match picked_file(picking).await {
                    Ok(None) => return,
                    Ok(Some(file)) => Ok((file.name, file.bytes)),
                    Err(e) => Err(e),
                };
                *shared.palette.borrow_mut() = Some(read);
                shared.ctx.request_repaint();
            });
            None
        }

        fn take_palette(&mut self) -> Option<OpenedFile> {
            self.shared.palette.borrow_mut().take()
        }

        fn save_file(&mut self, suggested: &str, bytes: &[u8]) -> SaveStatus {
            let name = suggested.rsplit(['/', '\\']).next().unwrap_or(suggested);
            if can_pick_save() {
                // `Uint8Array::from` copies: the write outlives this call and `bytes`.
                self.track_save(pick_and_write(name, &Uint8Array::from(bytes)), None)
            } else {
                save_by_download(name, bytes)
            }
        }

        fn can_ask_where_to_save(&self) -> bool {
            can_ask_to_save()
        }

        fn slow_exports(&self) -> SlowExports {
            if has_export_worker() { SlowExports::Background } else { SlowExports::WithoutOptimizer }
        }

        fn start_work(&mut self, what: WorkFor, task: Task<'_>) {
            let calls = match what {
                WorkFor::Export => &self.export_worker,
                WorkFor::Preview => &self.preview_worker,
            };
            let mut done = &calls.encoded;
            // (A picture goes on with the work begun before.)
            if !matches!(task, Task::Picture(_)) {
                self.shared.work_news.borrow_mut().retain(|(w, _)| *w != what);
            }
            let args = match &task {
                Task::Optimize { png, level } => {
                    done = &calls.optimized;
                    Ok(js_sys::Array::of2(&Uint8Array::from(*png), &(*level).into()))
                }
                Task::Encode(plan) => plan
                    .written_len()
                    .and_then(|len| JsBytes::filled(len, |w| plan.write(w)))
                    .map(|bytes| js_sys::Array::of1(&bytes)),
                Task::Picture(p) => JsBytes::filled(picture_len(p), |w| write_picture(p, w)).map(|b| js_sys::Array::of1(&b)),
            };
            let args = match args {
                Ok(args) => args,
                Err(e) => {
                    self.shared.work_news.borrow_mut().push((what, WorkNews::Failed(e.to_string())));
                    return;
                }
            };
            let work = match task {
                Task::Optimize { .. } => "optimizePng",
                Task::Encode(_) => "encode",
                Task::Picture(_) => "picture",
            };
            start_export_work(worker_name(what), work, &args, &calls.step, done, &calls.error);
        }

        fn work_news(&mut self, what: WorkFor) -> Vec<WorkNews> {
            let mut all = self.shared.work_news.borrow_mut();
            let (news, others) = all.drain(..).partition(|(w, _)| *w == what);
            *all = others;
            news.into_iter().map(|(_, n)| n).collect()
        }

        fn stop_work(&mut self, what: WorkFor) {
            stop_export_work(worker_name(what));
            self.shared.work_news.borrow_mut().retain(|(w, _)| *w != what);
        }

        fn write_file(&mut self, path: &str, bytes: &[u8]) -> SaveStatus {
            let handle = self.shared.handles.borrow().get(path).cloned();
            match handle {
                Some(handle) => {
                    self.track_save(write_to(&handle, &Uint8Array::from(bytes)), Some(path.to_owned()))
                }
                None => self.save_file(path, bytes),
            }
        }

        fn display_path(&self, path: &str) -> String {
            match path.strip_prefix(HANDLE_PATH) {
                Some(rest) => rest.rsplit('/').next().unwrap_or(rest).to_owned(),
                None => path.to_owned(),
            }
        }
    }

    /// A file the user chose.
    struct PickedFile {
        name: String,
        bytes: Vec<u8>,
        /// The file's handle, or undefined if the browser has no file pickers.
        handle: JsValue,
    }

    /// Wait for `picking` (from `pick_and_read`); `None` when the user cancelled.
    async fn picked_file(picking: Promise) -> Result<Option<PickedFile>, String> {
        let picked = JsFuture::from(picking)
            .await
            .map_err(|e| format!("Could not open the file: {}", error_text(&e)))?;
        if picked.is_null() {
            return Ok(None);
        }
        Ok(Some(PickedFile {
            name: text_field(&picked, "name"),
            bytes: Uint8Array::new(&field(&picked, "bytes")).to_vec(),
            handle: field(&picked, "handle"),
        }))
    }

    /// The browser-storage folder that holds the copy of a Fireworks folder.
    fn storage_name(kind: FolderKind) -> &'static str {
        match kind {
            FolderKind::Textures => "fireworks-textures",
            FolderKind::Patterns => "fireworks-patterns",
            FolderKind::Fonts => "firecraft-fonts",
            FolderKind::InstalledFonts => "firecraft-installed-fonts",
        }
    }

    /// (file name, contents) from a JS array of `{ name, bytes }`.
    fn folder_entries(files: &JsValue) -> FolderFiles {
        js_sys::Array::from(files)
            .iter()
            .map(|f| {
                (
                    text_field(&f, "name"),
                    Uint8Array::new(&field(&f, "bytes")).to_vec(),
                )
            })
            .collect()
    }

    fn field(object: &JsValue, name: &str) -> JsValue {
        Reflect::get(object, &name.into()).unwrap_or(JsValue::UNDEFINED)
    }

    fn text_field(object: &JsValue, name: &str) -> String {
        field(object, name).as_string().unwrap_or_default()
    }

    fn error_text(e: &JsValue) -> String {
        let message = text_field(e, "message");
        if message.is_empty() {
            format!("{e:?}")
        } else {
            message
        }
    }

    /// For browsers with no save picker: ask for a name, then download under that name.
    fn save_by_download(suggested: &str, bytes: &[u8]) -> SaveStatus {
        let Some(window) = web_sys::window() else {
            return SaveStatus::Failed("no window".into());
        };
        let Ok(Some(name)) = window.prompt_with_message_and_default("Save as:", suggested) else {
            return SaveStatus::Cancelled;
        };
        let name = name.trim();
        if name.is_empty() {
            return SaveStatus::Cancelled;
        }
        // Keep the suggested file's extension (.png, or an export's .gif, .jpg...).
        let ext = suggested.rsplit_once('.').map_or("png", |(_, e)| e).to_ascii_lowercase();
        let name = if name.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
            name.to_owned()
        } else {
            format!("{name}.{ext}")
        };
        match download(&name, bytes) {
            Ok(()) => SaveStatus::Saved(name),
            Err(e) => SaveStatus::Failed(error_text(&e)),
        }
    }

    /// Offer `bytes` as a download named `name`.
    fn download(name: &str, bytes: &[u8]) -> Result<(), JsValue> {
        let window = web_sys::window().ok_or("no window")?;
        let document = window.document().ok_or("no document")?;
        let array = Uint8Array::from(bytes);
        let parts = js_sys::Array::of1(&array);
        let opts = web_sys::BlobPropertyBag::new();
        opts.set_type("image/png");
        let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts)?;
        let url = web_sys::Url::create_object_url_with_blob(&blob)?;
        let a: web_sys::HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
        a.set_href(&url);
        a.set_download(name);
        a.click();
        web_sys::Url::revoke_object_url(&url)?;
        Ok(())
    }

    /// The browser's own "leave this page?" question, on while documents have unsaved changes.
    /// (Off otherwise: Firefox and Safari can then keep the page for the Back button.)
    struct LeaveWarning {
        ask: Closure<dyn FnMut(web_sys::BeforeUnloadEvent)>,
        on: bool,
    }

    impl LeaveWarning {
        fn new() -> Self {
            let ask = Closure::new(|e: web_sys::BeforeUnloadEvent| {
                e.prevent_default();
                // Older browsers (Chrome before 119, Safari) go by this. None shows the text.
                e.set_return_value("unsaved");
            });
            Self { ask, on: false }
        }

        fn set(&mut self, on: bool) {
            if on != self.on
                && let Some(window) = web_sys::window()
            {
                window.set_onbeforeunload(on.then(|| self.ask.as_ref().unchecked_ref()));
                self.on = on;
            }
        }
    }

    struct App {
        inner: FireCraftApp,
        leave: LeaveWarning,
    }

    impl eframe::App for App {
        fn save(&mut self, storage: &mut dyn eframe::Storage) {
            for (key, text) in self.inner.stored_settings() {
                storage.set_string(key, text);
            }
        }

        fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            self.inner.logic(ctx);
        }

        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            self.inner.ui(ui);
            self.leave.set(self.inner.has_unsaved_changes());
        }
    }

    #[wasm_bindgen]
    extern "C" {
        /// support.js: replace the page with "FireCraft couldn't start" (or "stopped") and the
        /// reason. Errs only if support.js didn't load.
        #[wasm_bindgen(js_namespace = window, js_name = firecraftFailed, catch)]
        fn firecraft_failed(reason: &JsValue) -> Result<(), JsValue>;
    }

    /// After eframe's panic hook (which logs the panic and stops the app), show the message.
    fn report_panics() {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            previous(info);
            let _ = firecraft_failed(&JsValue::from_str(&info.to_string()));
        }));
    }

    /// Keep the browser from acting on key presses in FireCraft (`firecraft_ui_egui::browser_keys`).
    ///
    /// eframe has no setting for which keys to keep, but it asks for each key press whether to
    /// stop it from reaching the rest of the page, while the browser waits. The presses to keep
    /// are let through, to a listener on the document that tells the browser to ignore them. So
    /// they are the keys as egui understands them, and only while FireCraft has the keyboard.
    fn keep_shortcuts(document: &web_sys::Document, options: &mut eframe::WebOptions) -> Result<(), JsValue> {
        let keep = Rc::new(Cell::new(false));
        let asked = keep.clone();
        options.should_stop_propagation = Box::new(move |event| {
            let ours = firecraft_ui_egui::browser_keys::keep_from_browser(event);
            if ours {
                asked.set(true);
            }
            !ours
        });
        let listener = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| {
            // Windows reports AltGr as Ctrl+Alt: AltGr+7 types { on a German keyboard.
            if keep.replace(false) && !e.get_modifier_state("AltGraph") {
                e.prevent_default();
            }
        });
        document.add_event_listener_with_callback("keydown", listener.as_ref().unchecked_ref())?;
        // It stays for as long as the page does.
        listener.forget();
        Ok(())
    }

    pub fn start() {
        spawn_local(async {
            let Some(document) = web_sys::window().and_then(|w| w.document()) else {
                return;
            };
            let Some(canvas) = document
                .get_element_by_id("firecraft_canvas")
                .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            else {
                return;
            };
            let runner = eframe::WebRunner::new();
            report_panics();
            let mut options = eframe::WebOptions::default();
            if let Err(e) = keep_shortcuts(&document, &mut options) {
                web_sys::console::warn_1(&e);
            }
            let result = runner
                .start(
                    canvas,
                    options,
                    Box::new(|cc| {
                        firecraft_ui_egui::theme::install_fonts(&cc.egui_ctx);
                        let mut app = FireCraftApp::new(Box::new(Browser::new(cc.egui_ctx.clone())));
                        if let Some(storage) = cc.storage {
                            app.restore_settings(|key| storage.get_string(key));
                        }
                        // `?ui_scale=100` in the address: the desktop's `--ui-scale`, a way back
                        // from a UI Scale too large or small to use.
                        if let Some(v) = web_sys::window()
                            .and_then(|w| w.location().search().ok())
                            .and_then(|q| web_sys::UrlSearchParams::new_with_str(&q).ok())
                            .and_then(|p| p.get("ui_scale"))
                            .and_then(|v| firecraft_ui_egui::parse_ui_scale(&v))
                        {
                            app.set_ui_scale_override(v);
                        }
                        Ok(Box::new(App { inner: app, leave: LeaveWarning::new() }))
                    }),
                )
                .await;
            if let Err(e) = &result {
                web_sys::console::error_1(e);
                // While "Loading FireCraft…" is still there, so it reads as a failed start.
                let _ = firecraft_failed(e);
            }
            if let Some(loading) = document.get_element_by_id("firecraft_loading") {
                loading.remove();
            }
        });
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    web::start();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("firecraft-web is the browser build: cd apps/firecraft-web && trunk serve");
}
