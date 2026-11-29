//! Squarified treemap layout of a scanned tree.
//!
//! Only what can be seen is laid out: entries too small to draw are merged
//! into one tile per directory, and directories too small to show their
//! contents are not descended into. The cost therefore depends on the size
//! of the drawing area, not on the number of files.

use crate::scan::Tree;

/// Id of the tile that stands for all entries too small to draw on their own.
pub const OTHER: u32 = u32::MAX;

/// One rectangle of the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    /// Node id, or [`OTHER`].
    pub id: u32,
    /// Id of the tile this tile lies in: the layout root for top-level tiles.
    pub parent: u32,
    /// The directory whose contents are shown inside this tile. It differs
    /// from `id` when a chain of directories that each hold a single
    /// directory has been collapsed into this one tile. Equal to `id` for
    /// files and for [`OTHER`].
    pub enter: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// 0 for the entries directly below the layout root.
    pub depth: u16,
    /// Bytes represented by the tile.
    pub size: u64,
}

/// Layout parameters, in the same unit as the drawing area (pixels).
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Entries whose tile would be smaller than `min_side` squared are merged.
    pub min_side: f32,
    /// Height reserved at the top of a directory tile for its label.
    pub header: f32,
    /// Gap between a directory tile and its contents on the other three sides.
    pub padding: f32,
    /// Number of levels that are always laid out; 1 lays out the direct
    /// children only.
    pub max_depth: u16,
    /// Beyond `max_depth`, a directory is still descended into while the
    /// area inside its tile is at least this wide and high, so that a tile
    /// filling much of the view does not stay a blank block. 0 disables it.
    pub deep_side: f32,
    /// Upper bound of the number of tiles; the layout stops when it is reached.
    pub max_tiles: usize,
    /// Show a chain of directories that each contain nothing but one
    /// directory as a single tile instead of nesting one label per level.
    pub collapse_chains: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            min_side: 4.0,
            header: 20.0,
            padding: 2.0,
            max_depth: 32,
            deep_side: 0.0,
            max_tiles: 50_000,
            collapse_chains: true,
        }
    }
}

#[derive(Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Lays out the contents of directory `root` in a `width` by `height` area.
///
/// Tiles are returned parent before children, so they can be painted in
/// order. The area of a tile is proportional to its size among its siblings.
pub fn layout(tree: &Tree, root: u32, width: f32, height: f32, options: &Options) -> Vec<Tile> {
    let mut tiles = Vec::new();
    let finite = width.is_finite() && height.is_finite();
    if finite && width > 0.0 && height > 0.0 && options.max_depth > 0 && (root as usize) < tree.len() {
        let area = Area {
            x: 0.0,
            y: 0.0,
            w: width as f64,
            h: height as f64,
        };
        place(tree, root, root, area, 0, options, &mut tiles);
    }
    tiles
}

/// The last directory of a chain of directories that each contain exactly
/// one entry with a size, that entry being a directory.
fn chain_end(tree: &Tree, mut dir: u32) -> u32 {
    loop {
        let mut sized = tree.children(dir).iter().copied().filter(|&id| tree.node(id).size > 0);
        match (sized.next(), sized.next()) {
            (Some(only), None) if tree.node(only).is_dir() => dir = only,
            _ => return dir,
        }
    }
}

/// Lays out the contents of `dir` inside the tile `owner`.
fn place(tree: &Tree, dir: u32, owner: u32, area: Area, depth: u16, options: &Options, tiles: &mut Vec<Tile>) {
    let mut items: Vec<(u32, u64)> = tree
        .children(dir)
        .iter()
        .map(|&id| (id, tree.node(id).size))
        .filter(|&(_, size)| size > 0)
        .collect();
    let total: u64 = items.iter().map(|&(_, size)| size).sum();
    if total == 0 {
        return;
    }
    // Largest first; ties in id order keep the layout deterministic.
    items.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let scale = area.w * area.h / total as f64;
    let min_area = (options.min_side as f64).powi(2);
    let visible = items.partition_point(|&(_, size)| size as f64 * scale >= min_area);
    let merged: u64 = items[visible..].iter().map(|&(_, size)| size).sum();
    items.truncate(visible);
    if merged > 0 {
        let at = items.partition_point(|&(_, size)| size >= merged);
        items.insert(at, (OTHER, merged));
    }

    let first = tiles.len();
    squarify(&items, total, area, |id, size, rect| {
        let is_dir = id != OTHER && tree.node(id).is_dir();
        tiles.push(Tile {
            id,
            parent: owner,
            enter: if is_dir && options.collapse_chains { chain_end(tree, id) } else { id },
            x: rect.x as f32,
            y: rect.y as f32,
            w: rect.w as f32,
            h: rect.h as f32,
            depth,
            size,
        });
    });
    let last = tiles.len();

    // Levels beyond this many are laid out for roomy tiles only.
    const DEEPEST: u16 = 16;
    let always = depth + 1 < options.max_depth;
    let (header, padding) = (options.header as f64, options.padding as f64);
    for index in first..last {
        if tiles.len() >= options.max_tiles {
            return;
        }
        let tile = tiles[index];
        if tile.id == OTHER || !tree.node(tile.id).is_dir() {
            continue;
        }
        let inner = Area {
            x: tile.x as f64 + padding,
            y: tile.y as f64 + header,
            w: tile.w as f64 - 2.0 * padding,
            h: tile.h as f64 - header - padding,
        };
        let roomy = options.deep_side > 0.0 && inner.w.min(inner.h) >= options.deep_side as f64 && depth + 1 < DEEPEST;
        if (always || roomy) && inner.w >= options.min_side as f64 && inner.h >= options.min_side as f64 {
            place(tree, tile.enter, tile.id, inner, depth + 1, options, tiles);
        }
    }
}

/// Splits `area` among `items` (largest first) so that tiles stay close to
/// square. Rows are filled along the shorter side of the remaining area and
/// closed as soon as adding another item would make the row worse.
fn squarify(items: &[(u32, u64)], total: u64, mut area: Area, mut emit: impl FnMut(u32, u64, Area)) {
    let mut left = total as f64;
    let mut rest = items;
    while !rest.is_empty() && area.w > 0.0 && area.h > 0.0 && left > 0.0 {
        let scale = area.w * area.h / left;
        let short = area.w.min(area.h);
        // Aspect ratio of the worst tile of a row holding `sum` in total.
        let worst = |sum: f64, largest: f64, smallest: f64| {
            let row = sum * scale;
            (short * short * largest * scale / (row * row)).max(row * row / (short * short * smallest * scale))
        };
        let largest = rest[0].1 as f64;
        let mut sum = largest;
        let mut count = 1;
        while count < rest.len() {
            let next = rest[count].1 as f64;
            if worst(sum + next, largest, next) > worst(sum, largest, rest[count - 1].1 as f64) {
                break;
            }
            sum += next;
            count += 1;
        }

        let thickness = sum * scale / short;
        let mut offset = 0.0;
        for &(id, size) in &rest[..count] {
            let length = size as f64 * scale / thickness;
            let rect = if area.w >= area.h {
                Area { x: area.x, y: area.y + offset, w: thickness, h: length }
            } else {
                Area { x: area.x + offset, y: area.y, w: length, h: thickness }
            };
            emit(id, size, rect);
            offset += length;
        }
        if area.w >= area.h {
            area.x += thickness;
            area.w -= thickness;
        } else {
            area.y += thickness;
            area.h -= thickness;
        }
        left -= sum;
        rest = &rest[count..];
    }
}
