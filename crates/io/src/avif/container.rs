//! The container of AVIF files (ISO/IEC 14496-12 and 23008-12): boxes, items with their data,
//! properties and references, and the tracks of image sequences. Only reads what AVIF needs;
//! every length is checked, and a broken file is an error.
//!
//! Adapted from FirePixel's `crates/fp-io/src/isobmff.rs` (Apache-2.0).

use std::collections::BTreeMap;

use crate::{Error, Result};

fn corrupt(what: &str) -> Error {
    Error::Decode(format!("AVIF: {what}"))
}

/// Reads big-endian values, checking the bounds.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).ok_or_else(|| corrupt("bad length"))?;
        let s = self.data.get(self.at..end).ok_or_else(|| corrupt("a box is too short"))?;
        self.at = end;
        Ok(s)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.bytes(N)?.try_into().map_err(|_| corrupt("a box is too short"))
    }

    fn u8(&mut self) -> Result<u8> {
        self.array().map(|[b]| b)
    }

    fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_be_bytes)
    }

    fn u32(&mut self) -> Result<u32> {
        self.array().map(u32::from_be_bytes)
    }

    /// An unsigned value of 0, 2, 4 or 8 bytes.
    fn sized(&mut self, n: u8) -> Result<u64> {
        match n {
            0 => Ok(0),
            2 => self.u16().map(u64::from),
            4 => self.u32().map(u64::from),
            8 => self.array().map(u64::from_be_bytes),
            _ => Err(corrupt("bad field size")),
        }
    }

    /// An item id: 32 bits if `wide`, otherwise 16.
    fn id(&mut self, wide: bool) -> Result<u32> {
        if wide { self.u32() } else { self.u16().map(u32::from) }
    }

    /// The version and flags of a full box.
    fn full(&mut self) -> Result<(u8, u32)> {
        let v = self.u32()?;
        Ok(((v >> 24) as u8, v & 0x00FF_FFFF))
    }

    fn rest(&mut self) -> &'a [u8] {
        let s = self.data.get(self.at..).unwrap_or(&[]);
        self.at = self.data.len();
        s
    }

    fn text(&mut self) -> String {
        let rest = self.rest();
        let text = rest.split(|&b| b == 0).next().unwrap_or(&[]);
        String::from_utf8_lossy(text).into_owned()
    }
}

/// A box: its type and content.
#[derive(Clone, Copy, Debug)]
struct BoxRef<'a> {
    kind: [u8; 4],
    body: &'a [u8],
}

/// The boxes one after the other in `data` (under 8 bytes left at the end are ignored).
fn boxes(data: &[u8]) -> Result<Vec<BoxRef<'_>>> {
    let mut out = Vec::new();
    let mut left = data;
    while left.len() >= 8 {
        let mut r = Reader::new(left);
        let short = r.u32()?;
        let kind = r.array()?;
        let size = match short {
            0 => left.len(),
            1 => usize::try_from(r.sized(8)?).map_err(|_| corrupt("bad box length"))?,
            n => n as usize,
        };
        let header = r.at + if &kind == b"uuid" { 16 } else { 0 };
        let body = left.get(header..size).ok_or_else(|| corrupt("bad box length"))?;
        out.push(BoxRef { kind, body });
        left = left.get(size..).unwrap_or(&[]);
    }
    Ok(out)
}

fn find<'a>(list: &[BoxRef<'a>], kind: &[u8; 4]) -> Option<Reader<'a>> {
    list.iter().find(|b| &b.kind == kind).map(|b| Reader::new(b.body))
}

fn find_boxes<'a>(list: &[BoxRef<'a>], kind: &[u8; 4]) -> Result<Vec<BoxRef<'a>>> {
    find(list, kind).map_or(Ok(Vec::new()), |r| boxes(r.data))
}

/// Whether a file says it is an AVIF: its brands have `avif` (still) or `avis` (sequence).
pub(crate) fn is_avif(file: &[u8]) -> bool {
    let mut r = Reader::new(file);
    let (Ok(size), Ok(kind)) = (r.u32(), r.array::<4>()) else { return false };
    let brands = file.get(8..(size as usize).min(file.len())).unwrap_or(&[]);
    &kind == b"ftyp" && brands.as_chunks::<4>().0.iter().any(|b| b == b"avif" || b == b"avis")
}

/// How the colors are coded (`colr` with `nclx`), as numbered in ITU-T H.273.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Coding {
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: u8,
}

/// The visible part (`clap`): size and offset of its center, as fractions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CleanAperture {
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Property {
    Coding(Coding),
    Icc(Vec<u8>),
    /// Quarter turns counterclockwise.
    Rotate(u8),
    /// Mirrored: 0 top to bottom, 1 left to right.
    Mirror(u8),
    Crop(CleanAperture),
    /// What an auxiliary picture is.
    Auxiliary(String),
    Other,
}

/// Where an item's data is.
#[derive(Clone, Debug, Default)]
struct Location {
    /// In the `idat` box rather than the file.
    in_idat: bool,
    unsupported: bool,
    extents: Vec<(u64, u64)>,
}

#[derive(Clone, Debug)]
pub(super) struct Item {
    pub kind: [u8; 4],
    /// In the order they apply.
    pub props: Vec<Property>,
}

/// The still pictures of a file (its `meta` box).
#[derive(Debug, Default)]
pub(super) struct Stills<'a> {
    file: &'a [u8],
    idat: &'a [u8],
    pub primary: u32,
    pub items: BTreeMap<u32, Item>,
    locations: BTreeMap<u32, Location>,
    /// (kind, from, to)
    refs: Vec<([u8; 4], u32, Vec<u32>)>,
}

/// A picture made of tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Grid {
    pub rows: u32,
    pub columns: u32,
    pub width: u32,
    pub height: u32,
}

impl<'a> Stills<'a> {
    /// `None`: the file has no still pictures (only a sequence).
    pub fn parse(file: &'a [u8]) -> Result<Option<Self>> {
        let Some(mut meta) = find(&boxes(file)?, b"meta") else { return Ok(None) };
        meta.full()?;
        let kids = boxes(meta.rest())?;
        let mut s = Stills { file, idat: find(&kids, b"idat").map_or(&[], |r| r.data), ..Self::default() };
        if let Some(mut r) = find(&kids, b"pitm") {
            let (version, _) = r.full()?;
            s.primary = r.id(version > 0)?;
        }
        if let Some(mut r) = find(&kids, b"iinf") {
            let (version, _) = r.full()?;
            r.id(version > 0)?;
            for entry in boxes(r.rest())?.iter().filter(|b| &b.kind == b"infe") {
                let mut r = Reader::new(entry.body);
                let (version, _) = r.full()?;
                if version >= 2 {
                    let id = r.id(version > 2)?;
                    r.u16()?;
                    s.items.insert(id, Item { kind: r.array()?, props: Vec::new() });
                }
            }
        }
        if let Some(r) = find(&kids, b"iloc") {
            s.locations = locations(r)?;
        }
        if let Some(mut r) = find(&kids, b"iref") {
            let wide = r.full()?.0 > 0;
            for entry in boxes(r.rest())? {
                let mut r = Reader::new(entry.body);
                let from = r.id(wide)?;
                let n = r.u16()?;
                let to = (0..n).map(|_| r.id(wide)).collect::<Result<_>>()?;
                s.refs.push((entry.kind, from, to));
            }
        }
        s.read_properties(&find_boxes(&kids, b"iprp")?)?;
        Ok(Some(s))
    }

    fn read_properties(&mut self, kids: &[BoxRef<'_>]) -> Result<()> {
        let props: Vec<Property> = find_boxes(kids, b"ipco")?.iter().map(property).collect::<Result<_>>()?;
        for assoc in kids.iter().filter(|b| &b.kind == b"ipma") {
            let mut r = Reader::new(assoc.body);
            let (version, flags) = r.full()?;
            for _ in 0..r.u32()? {
                let id = r.id(version > 0)?;
                for _ in 0..r.u8()? {
                    let index = if flags & 1 != 0 { r.u16()? & 0x7FFF } else { u16::from(r.u8()? & 0x7F) };
                    // (Counted from 1; 0 is none.)
                    let prop = usize::from(index).checked_sub(1).and_then(|i| props.get(i));
                    if let (Some(p), Some(item)) = (prop, self.items.get_mut(&id)) {
                        item.props.push(p.clone());
                    }
                }
            }
        }
        Ok(())
    }

    /// An item's data, its parts joined.
    pub fn data(&self, id: u32) -> Result<Vec<u8>> {
        let loc = self.locations.get(&id).ok_or_else(|| corrupt("an item has no data"))?;
        if loc.unsupported {
            return Err(Error::Unsupported("AVIF made of parts of other items".into()));
        }
        let src = if loc.in_idat { self.idat } else { self.file };
        let mut out = Vec::new();
        for &(offset, len) in &loc.extents {
            let start = usize::try_from(offset).map_err(|_| corrupt("bad offset"))?;
            let len = usize::try_from(len).map_err(|_| corrupt("bad length"))?;
            // (Length 0: all of it.)
            let end = if len == 0 && loc.extents.len() == 1 { src.len() } else { start.saturating_add(len) };
            out.extend_from_slice(src.get(start..end).ok_or_else(|| corrupt("the file is cut off"))?);
        }
        Ok(out)
    }

    /// The items `from` refers to, in order.
    pub fn refs_from(&self, from: u32, kind: &[u8; 4]) -> Vec<u32> {
        self.refs.iter().filter(|r| &r.0 == kind && r.1 == from).flat_map(|r| r.2.iter().copied()).collect()
    }

    /// The item with the transparency of `id`.
    pub fn alpha_of(&self, id: u32) -> Option<u32> {
        let is_alpha = |p: &Property| {
            matches!(p, Property::Auxiliary(u) if u == "urn:mpeg:mpegB:cicp:systems:auxiliary:alpha"
                || u == "urn:mpeg:hevc:2015:auxid:1")
        };
        self.refs
            .iter()
            .filter(|r| &r.0 == b"auxl" && r.2.contains(&id))
            .map(|r| r.1)
            .find(|a| self.items.get(a).is_some_and(|item| item.props.iter().any(is_alpha)))
    }

    /// The layout of a `grid` item.
    pub fn grid(&self, id: u32) -> Result<Grid> {
        let data = self.data(id)?;
        let mut r = Reader::new(&data);
        r.u8()?;
        let wide = r.u8()? & 1 != 0;
        Ok(Grid {
            rows: u32::from(r.u8()?) + 1,
            columns: u32::from(r.u8()?) + 1,
            width: r.id(wide)?,
            height: r.id(wide)?,
        })
    }
}

fn locations(mut r: Reader<'_>) -> Result<BTreeMap<u32, Location>> {
    let (version, _) = r.full()?;
    let (a, b) = (r.u8()?, r.u8()?);
    let methods = version == 1 || version == 2;
    let (offset_size, len_size, base_size) = (a >> 4, a & 15, b >> 4);
    let index_size = if methods { b & 15 } else { 0 };
    let mut out = BTreeMap::new();
    for _ in 0..r.id(version >= 2)? {
        let id = r.id(version >= 2)?;
        let method = if methods { r.u16()? & 15 } else { 0 };
        r.u16()?;
        let base = r.sized(base_size)?;
        let mut extents = Vec::new();
        for _ in 0..r.u16()? {
            r.sized(index_size)?;
            let offset = base.checked_add(r.sized(offset_size)?).ok_or_else(|| corrupt("bad offset"))?;
            extents.push((offset, r.sized(len_size)?));
        }
        out.insert(id, Location { in_idat: method == 1, unsupported: method > 1, extents });
    }
    Ok(out)
}

fn property(b: &BoxRef<'_>) -> Result<Property> {
    let mut r = Reader::new(b.body);
    Ok(match &b.kind {
        b"colr" => color(&mut r)?,
        b"irot" => Property::Rotate(r.u8()? & 3),
        b"imir" => Property::Mirror(r.u8()? & 1),
        b"clap" => {
            // (The offsets can be negative; a size can't.)
            let mut fraction = || -> Result<f64> {
                let (n, d) = (r.u32()?.cast_signed(), r.u32()?);
                Ok(if d == 0 { 0.0 } else { f64::from(n) / f64::from(d) })
            };
            Property::Crop(CleanAperture { width: fraction()?, height: fraction()?, x: fraction()?, y: fraction()? })
        }
        b"auxC" => {
            r.full()?;
            Property::Auxiliary(r.text())
        }
        _ => Property::Other,
    })
}

fn color(r: &mut Reader<'_>) -> Result<Property> {
    Ok(match &r.array()? {
        b"nclx" => {
            let mut code = || r.u16().map(|v| u8::try_from(v).unwrap_or(2));
            Property::Coding(Coding { primaries: code()?, transfer: code()?, matrix: code()? })
        }
        b"prof" | b"rICC" => Property::Icc(r.rest().to_vec()),
        _ => Property::Other,
    })
}

/// A track of an image sequence.
#[derive(Clone, Debug, Default)]
pub(super) struct Track {
    pub id: u32,
    /// `pict` or `vide`: pictures; `auxv`: something about another track's.
    pub handler: [u8; 4],
    /// How the pictures are coded (`av01`).
    pub codec: [u8; 4],
    /// Units per second of the durations.
    pub timescale: u32,
    /// Position and length in the file of each picture.
    pub samples: Vec<(u64, u32)>,
    pub durations: Vec<u32>,
    pub color: Vec<Property>,
    /// The tracks this one is about.
    pub about: Vec<u32>,
}

/// Most pictures read from a track.
const MAX_SAMPLES: usize = 10_000;

pub(super) fn tracks(file: &[u8]) -> Result<Vec<Track>> {
    let top = boxes(file)?;
    let moov = find_boxes(&top, b"moov")?;
    moov.iter().filter(|b| &b.kind == b"trak").map(|b| track(b.body)).collect()
}

/// The entries of a table box: `each` reads one.
fn table<T>(kids: &[BoxRef<'_>], kind: &[u8; 4], mut each: impl FnMut(&mut Reader<'_>) -> Result<T>) -> Result<Vec<T>> {
    let Some(mut r) = find(kids, kind) else { return Ok(Vec::new()) };
    r.full()?;
    let n = (r.u32()? as usize).min(MAX_SAMPLES);
    (0..n).map(|_| each(&mut r)).collect()
}

fn track(body: &[u8]) -> Result<Track> {
    let kids = boxes(body)?;
    let mut t = Track::default();
    if let Some(mut r) = find(&kids, b"tkhd") {
        let wide = r.full()?.0 == 1;
        r.bytes(if wide { 16 } else { 8 })?;
        t.id = r.u32()?;
    }
    for entry in find_boxes(&kids, b"tref")?.iter().filter(|b| &b.kind == b"auxl") {
        t.about.extend(entry.body.as_chunks::<4>().0.iter().map(|c| u32::from_be_bytes(*c)));
    }
    let media = find_boxes(&kids, b"mdia")?;
    if let Some(mut r) = find(&media, b"mdhd") {
        let wide = r.full()?.0 == 1;
        r.bytes(if wide { 16 } else { 8 })?;
        t.timescale = r.u32()?;
    }
    if let Some(mut r) = find(&media, b"hdlr") {
        r.bytes(8)?;
        t.handler = r.array()?;
    }
    let tables = find_boxes(&find_boxes(&media, b"minf")?, b"stbl")?;
    if let Some(mut r) = find(&tables, b"stsd") {
        r.bytes(8)?;
        if let Some(entry) = boxes(r.rest())?.first() {
            t.codec = entry.kind;
            // The boxes after a visual sample entry's 78 bytes.
            for b in entry.body.get(78..).map_or(Ok(Vec::new()), boxes)?.iter().filter(|b| &b.kind == b"colr") {
                t.color.push(property(b)?);
            }
        }
    }
    let sizes = match find(&tables, b"stsz") {
        Some(mut r) => {
            r.full()?;
            let same = r.u32()?;
            let n = (r.u32()? as usize).min(MAX_SAMPLES);
            (0..n).map(|_| if same != 0 { Ok(same) } else { r.u32() }).collect::<Result<Vec<_>>>()?
        }
        None => Vec::new(),
    };
    let mut chunks = table(&tables, b"stco", |r| r.sized(4))?;
    if chunks.is_empty() {
        chunks = table(&tables, b"co64", |r| r.sized(8))?;
    }
    let per_chunk = table(&tables, b"stsc", |r| Ok((r.u32()?, r.u32()?, r.u32()?)))?;
    let mut sizes = sizes.into_iter();
    'chunks: for (number, mut at) in (1u32..).zip(chunks) {
        let count = per_chunk.iter().rev().find(|e| e.0 <= number).map_or(1, |e| e.1);
        for _ in 0..count {
            let Some(size) = sizes.next() else { break 'chunks };
            t.samples.push((at, size));
            at = at.saturating_add(size.into());
        }
    }
    for (count, duration) in table(&tables, b"stts", |r| Ok((r.u32()?, r.u32()?)))? {
        let left = t.samples.len() - t.durations.len();
        t.durations.extend(std::iter::repeat_n(duration, left.min(count as usize)));
    }
    Ok(t)
}

/// A picture of a track.
pub(super) fn sample(file: &[u8], (at, len): (u64, u32)) -> Result<&[u8]> {
    let start = usize::try_from(at).map_err(|_| corrupt("bad offset"))?;
    file.get(start..start.saturating_add(len as usize)).ok_or_else(|| corrupt("the file is cut off"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_boxes_are_errors() {
        assert!(boxes(b"\0\0\0\x20ftyp").is_err());
        assert!(boxes(b"\0\0\0\x04ftyp").is_err());
        assert!(Stills::parse(b"\0\0\0\x08free").is_ok_and(|s| s.is_none()));
        assert!(!is_avif(b"\0\0\0\x14ftypheic\0\0\0\0mif1"));
        assert!(is_avif(b"\0\0\0\x18ftypmif1\0\0\0\0miafavif"));
    }
}
