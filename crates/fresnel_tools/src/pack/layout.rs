//! Frames of every size laid out in atlas pages, without overlapping, in as little room as possible (ADR 0038).
//!
//! Each frame takes a **slot**: the frame, at least a gutter of empty pixels on its right and bottom, rounded up
//! to whole [`BLOCK_PX`] blocks. Slots are placed by a skyline packer, tallest first: each goes where its bottom
//! is highest on the page, then leftmost. The page's width is searched for the smallest area; frames that do not
//! fit in one page of at most `max_page_px` fill whole pages, and the rest goes on the next one.
//!
//! The gutter grows with the pages' mipmap levels (ADR 0048): two pixels of the smallest level, so that filtering
//! at a frame's edge, at every level, reads only pixels filled from that frame. Pages are whole blocks at their
//! smallest level.
//!
//! The layout depends only on the frames' sizes and order: the same frames give the same layout.

use fresnel_assets::GpuImage;

/// Pixels of a side of a compressed texture's block (ADR 0032): slots start on a block's corner and cover whole
/// blocks, so that no block of the full size mixes two frames.
pub(crate) const BLOCK_PX: u32 = 4;
/// Pixels of the smallest level between two frames: filtering at a frame's edge reads the pixel beyond it, which
/// must be filled from that frame, so nearer to it than to the next frame.
const GUTTER_PIXELS_OF_SMALLEST_LEVEL: u32 = 2;

/// Where a frame lies: its page, and its top left corner in it, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placement {
    /// The page, from 0.
    pub(crate) page: u32,
    /// Left column of the frame.
    pub(crate) x: u32,
    /// Top row of the frame.
    pub(crate) y: u32,
}

/// The pages and where each frame lies in them.
#[derive(Debug, PartialEq)]
pub(crate) struct Layout {
    /// Width and height of each page, in pixels: multiples of [`BLOCK_PX`].
    pub(crate) page_sizes_px: Vec<(u32, u32)>,
    /// Where each frame lies, in the order of the sizes given: `None` for a frame of no pixels.
    pub(crate) placements: Vec<Option<Placement>>,
}

/// A frame too large for a page, with its margin: the index of its size, and the size.
#[derive(Debug, PartialEq)]
pub(crate) struct TooLarge {
    /// Index of the frame, in the sizes given.
    pub(crate) index: usize,
    /// Its width and height, in pixels.
    pub(crate) size_px: (u32, u32),
}

/// How far apart frames lie, and what pages' sides are multiples of, for pages of some mipmap levels.
#[derive(Clone, Copy, Debug)]
struct Spacing {
    /// Empty pixels at least on a frame's right and bottom.
    gutter_px: u32,
    /// What a page's sides are multiples of.
    page_multiple_px: u32,
}

impl Spacing {
    /// The spacing of pages of `levels` levels: a gutter of 2 pixels for one level, 8 for three.
    fn of(levels: u32) -> Self {
        let smallest_level_scale = 1 << (levels - 1);
        assert!(
            smallest_level_scale <= BLOCK_PX,
            "frames start on a pixel of the smallest level"
        );
        Self {
            gutter_px: GUTTER_PIXELS_OF_SMALLEST_LEVEL * smallest_level_scale,
            page_multiple_px: GpuImage::side_multiple_px(levels),
        }
    }

    /// The slot of a frame's side: the side and its gutter, rounded up to whole blocks; nothing for an empty side.
    fn slot(self, side_px: u32) -> u32 {
        if side_px == 0 {
            0
        } else {
            (side_px + self.gutter_px).next_multiple_of(BLOCK_PX)
        }
    }

    /// A page's side holding `side_px` pixels of slots.
    fn page_side(self, side_px: u32) -> u32 {
        side_px.next_multiple_of(self.page_multiple_px)
    }
}

/// Lays out frames of `sizes_px` (width and height, in pixels) in pages of `levels` mipmap levels, at most
/// `max_page_px` on a side.
///
/// # Errors
///
/// [`TooLarge`] for the first frame whose slot is wider or higher than a page.
///
/// # Panics
///
/// If `levels` is 0 or above 3 (a frame's corner would fall inside a pixel of the smallest level), or if
/// `max_page_px` is not whole blocks at the smallest level.
pub(crate) fn lay_out(
    sizes_px: &[(u32, u32)],
    max_page_px: u32,
    levels: u32,
) -> Result<Layout, TooLarge> {
    let spacing = Spacing::of(levels);
    assert_eq!(
        max_page_px % spacing.page_multiple_px,
        0,
        "pages are whole blocks"
    );
    let slots: Vec<(u32, u32)> = sizes_px
        .iter()
        .map(|&(width, height)| (spacing.slot(width), spacing.slot(height)))
        .collect();
    if let Some(index) = slots
        .iter()
        .position(|&(width, height)| width.max(height) > max_page_px)
    {
        return Err(TooLarge {
            index,
            size_px: sizes_px[index],
        });
    }
    let mut remaining: Vec<usize> = (0..sizes_px.len())
        .filter(|&index| sizes_px[index].0 > 0 && sizes_px[index].1 > 0)
        .collect();
    // Tallest first, then widest; equal slots keep their order.
    remaining.sort_by_key(|&index| {
        (
            std::cmp::Reverse(slots[index].1),
            std::cmp::Reverse(slots[index].0),
            index,
        )
    });

    let mut layout = Layout {
        page_sizes_px: Vec::new(),
        placements: vec![None; sizes_px.len()],
    };
    while !remaining.is_empty() {
        let page = u32::try_from(layout.page_sizes_px.len()).expect("fewer pages than frames");
        let fill = fill_page(&slots, &remaining, max_page_px, spacing);
        for &(index, x, y) in &fill.placed {
            layout.placements[index] = Some(Placement { page, x, y });
        }
        layout.page_sizes_px.push(fill.size_px);
        remaining = fill.left_over;
    }
    Ok(layout)
}

/// One page filled with slots.
struct Fill {
    /// Each slot placed: its index and its top left corner.
    placed: Vec<(usize, u32, u32)>,
    /// The slots that did not fit, in order.
    left_over: Vec<usize>,
    /// The page's width and height: what its slots cover.
    size_px: (u32, u32),
}

impl Fill {
    fn area(&self) -> u64 {
        u64::from(self.size_px.0) * u64::from(self.size_px.1)
    }

    /// Whether this page is smaller than `other`: less area, else squarer, else narrower.
    fn is_smaller_than(&self, other: &Self) -> bool {
        let key = |fill: &Self| {
            (
                fill.area(),
                fill.size_px.0.max(fill.size_px.1),
                fill.size_px.0,
            )
        };
        key(self) < key(other)
    }
}

/// The next page for the slots `remaining` (indices into `slots`, in placing order): the smallest page holding
/// them all if one of at most `max_page_px` does, else a page of that size holding as many as fit. Its sides
/// follow `spacing`.
fn fill_page(
    slots: &[(u32, u32)],
    remaining: &[usize],
    max_page_px: u32,
    spacing: Spacing,
) -> Fill {
    let total_area: u64 = remaining
        .iter()
        .map(|&index| u64::from(slots[index].0) * u64::from(slots[index].1))
        .sum();
    let page_area = u64::from(max_page_px) * u64::from(max_page_px);
    let widest = remaining
        .iter()
        .map(|&index| slots[index].0)
        .max()
        .unwrap_or(BLOCK_PX);
    let tallest = remaining
        .iter()
        .map(|&index| slots[index].1)
        .max()
        .unwrap_or(0);
    let mut best: Option<Fill> = None;
    if total_area <= page_area {
        for width in
            (spacing.page_side(widest)..=max_page_px).step_by(spacing.page_multiple_px as usize)
        {
            let fill = skyline(slots, remaining, width, max_page_px, spacing);
            if !fill.left_over.is_empty() {
                continue;
            }
            // Every slot fits in one row: wider pages hold the same row.
            let is_one_row = fill.size_px.1 == spacing.page_side(tallest);
            if best.as_ref().is_none_or(|best| fill.is_smaller_than(best)) {
                best = Some(fill);
            }
            if is_one_row {
                break;
            }
        }
    }
    best.unwrap_or_else(|| skyline(slots, remaining, max_page_px, max_page_px, spacing))
}

/// A run of the skyline: the top of what is placed, from `x` over `width` pixels, is at row `y`.
#[derive(Clone, Copy, Debug)]
struct Segment {
    x: u32,
    y: u32,
    width: u32,
}

/// Places the slots `order` on a page `width` wide and at most `max_height` high, each where its bottom is
/// highest, then leftmost; the page's sides follow `spacing`.
fn skyline(
    slots: &[(u32, u32)],
    order: &[usize],
    width: u32,
    max_height: u32,
    spacing: Spacing,
) -> Fill {
    let mut skyline = vec![Segment { x: 0, y: 0, width }];
    let mut fill = Fill {
        placed: Vec::new(),
        left_over: Vec::new(),
        size_px: (0, 0),
    };
    for &index in order {
        let (slot_width, slot_height) = slots[index];
        let Some((first, y)) = lowest_place(&skyline, slot_width, slot_height, max_height) else {
            fill.left_over.push(index);
            continue;
        };
        let x = skyline[first].x;
        raise(
            &mut skyline,
            first,
            Segment {
                x,
                y: y + slot_height,
                width: slot_width,
            },
        );
        fill.placed.push((index, x, y));
        fill.size_px.0 = fill.size_px.0.max(spacing.page_side(x + slot_width));
        fill.size_px.1 = fill.size_px.1.max(spacing.page_side(y + slot_height));
    }
    fill
}

/// Where a slot of `width` × `height` goes on `skyline`: the segment its left side starts on, and its top row,
/// where its bottom is highest, then leftmost; `None` if it fits nowhere below `max_height`.
fn lowest_place(
    skyline: &[Segment],
    width: u32,
    height: u32,
    max_height: u32,
) -> Option<(usize, u32)> {
    let page_width = skyline.last().map_or(0, |last| last.x + last.width);
    let mut best: Option<(usize, u32)> = None;
    for (first, segment) in skyline.iter().enumerate() {
        let right = segment.x + width;
        if right > page_width {
            break;
        }
        let y = skyline[first..]
            .iter()
            .take_while(|covered| covered.x < right)
            .map(|covered| covered.y)
            .max()
            .unwrap_or(segment.y);
        let is_higher = best.is_none_or(|(_, best_y)| y < best_y);
        if y + height <= max_height && is_higher {
            best = Some((first, y));
        }
    }
    best
}

/// Raises `skyline` to `top`, a slot placed from the start of segment `first`: the segments it covers are
/// removed or shortened, and neighbors at the same height merged.
fn raise(skyline: &mut Vec<Segment>, first: usize, top: Segment) {
    let right = top.x + top.width;
    let covered = skyline[first..]
        .iter()
        .take_while(|segment| segment.x + segment.width <= right)
        .count();
    skyline.drain(first..first + covered);
    if let Some(partly) = skyline.get_mut(first).filter(|segment| segment.x < right) {
        partly.width -= right - partly.x;
        partly.x = right;
    }
    skyline.insert(first, top);
    skyline.dedup_by(|next, previous| {
        let is_level = next.y == previous.y;
        if is_level {
            previous.width += next.width;
        }
        is_level
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Page size of the tests: small, so that a few frames fill several pages.
    const MAX_PAGE_PX: u32 = 128;
    /// Levels of the tests' pages, as sprites are packed: a gutter of 8 pixels, pages multiples of 16.
    const LEVELS: u32 = 3;

    /// Frame sizes as a game's frames vary: from 1 to 40 pixels wide and high, the same on every run.
    fn varied_sizes(count: u32) -> Vec<(u32, u32)> {
        (0..count)
            .map(|index| (1 + index * 7 % 40, 1 + index * 13 % 40))
            .collect()
    }

    /// A placed frame with its gutter, as a rectangle: page, left, top, right, bottom.
    fn with_gutter(placement: Placement, (width, height): (u32, u32)) -> (u32, u32, u32, u32, u32) {
        (
            placement.page,
            placement.x,
            placement.y,
            placement.x + width + Spacing::of(LEVELS).gutter_px,
            placement.y + height + Spacing::of(LEVELS).gutter_px,
        )
    }

    /// Checks that every frame is placed on a block's corner, inside its page of whole blocks at its smallest
    /// level, with its gutter overlapping no other frame's.
    fn check(layout: &Layout, sizes: &[(u32, u32)]) {
        let rectangles: Vec<_> = layout
            .placements
            .iter()
            .zip(sizes)
            .map(|(placement, &size)| with_gutter(placement.expect("every frame has pixels"), size))
            .collect();
        for &(width, height) in &layout.page_sizes_px {
            assert!(width <= MAX_PAGE_PX && height <= MAX_PAGE_PX);
            let multiple = Spacing::of(LEVELS).page_multiple_px;
            assert_eq!((width % multiple, height % multiple), (0, 0));
        }
        for (index, &(page, left, top, right, bottom)) in rectangles.iter().enumerate() {
            assert_eq!((left % BLOCK_PX, top % BLOCK_PX), (0, 0), "frame {index}");
            let (width, height) = layout.page_sizes_px[page as usize];
            assert!(
                right <= width && bottom <= height,
                "frame {index} leaves its page"
            );
            for (other, &(other_page, other_left, other_top, other_right, other_bottom)) in
                rectangles.iter().enumerate().skip(index + 1)
            {
                let is_apart = page != other_page
                    || right <= other_left
                    || other_right <= left
                    || bottom <= other_top
                    || other_bottom <= top;
                assert!(is_apart, "frames {index} and {other} overlap");
            }
        }
    }

    #[test]
    fn frames_fill_one_page_without_overlapping() {
        let sizes = varied_sizes(12);
        let layout = lay_out(&sizes, MAX_PAGE_PX, LEVELS).expect("every frame fits");
        assert_eq!(layout.page_sizes_px.len(), 1);
        check(&layout, &sizes);
    }

    #[test]
    fn frames_too_many_for_a_page_fill_several() {
        let sizes = varied_sizes(60);
        let layout = lay_out(&sizes, MAX_PAGE_PX, LEVELS).expect("every frame fits");
        assert!(layout.page_sizes_px.len() > 1);
        check(&layout, &sizes);
    }

    #[test]
    fn full_pages_come_first_and_the_last_one_is_as_small_as_it_can_be() {
        // Slots of 64 × 64: four fill a page, the fifth goes alone on a second page of its size.
        let layout = lay_out(&[(56, 56); 5], MAX_PAGE_PX, LEVELS).expect("every frame fits");
        assert_eq!(layout.page_sizes_px, [(128, 128), (64, 64)]);
    }

    #[test]
    fn the_page_is_the_smallest_and_squarest() {
        // Slots of 32 × 32: a row of four is as small as a square of two by two, which is squarer.
        let layout = lay_out(&[(24, 24); 4], MAX_PAGE_PX, LEVELS).expect("every frame fits");
        assert_eq!(layout.page_sizes_px, [(64, 64)]);
    }

    #[test]
    fn slots_hold_the_frame_and_its_gutter_in_whole_blocks() {
        let one_level = Spacing::of(1);
        assert_eq!(
            [0, 1, 2, 3, 6, 7].map(|side| one_level.slot(side)),
            [0, 4, 4, 8, 8, 12]
        );
        let three_levels = Spacing::of(LEVELS);
        assert_eq!(
            [0, 1, 4, 5, 12, 13].map(|side| three_levels.slot(side)),
            [0, 12, 12, 16, 20, 24]
        );
    }

    #[test]
    fn pages_are_whole_blocks_at_their_smallest_level() {
        assert_eq!(Spacing::of(1).page_side(20), 20);
        assert_eq!(Spacing::of(LEVELS).page_side(20), 32);
    }

    #[test]
    fn frames_of_no_pixels_take_no_room() {
        let layout =
            lay_out(&[(0, 0), (10, 10), (0, 5)], MAX_PAGE_PX, LEVELS).expect("every frame fits");
        assert_eq!(layout.placements[0], None);
        assert_eq!(
            layout.placements[1],
            Some(Placement {
                page: 0,
                x: 0,
                y: 0
            })
        );
        assert_eq!(layout.placements[2], None);
        // A slot of 20 × 20 pixels, on a page whose sides are multiples of 16.
        assert_eq!(layout.page_sizes_px, [(32, 32)]);
    }

    #[test]
    fn no_frame_gives_no_page() {
        let layout = lay_out(&[(0, 0)], MAX_PAGE_PX, LEVELS).expect("an empty frame fits");
        assert!(layout.page_sizes_px.is_empty());
    }

    #[test]
    fn a_frame_too_large_for_a_page_with_its_gutter_is_refused() {
        let sizes = [(10, 10), (40, MAX_PAGE_PX)];
        assert_eq!(
            lay_out(&sizes, MAX_PAGE_PX, LEVELS),
            Err(TooLarge {
                index: 1,
                size_px: (40, MAX_PAGE_PX),
            })
        );
    }

    #[test]
    fn the_same_frames_give_the_same_layout() {
        let sizes = varied_sizes(60);
        assert_eq!(
            lay_out(&sizes, MAX_PAGE_PX, LEVELS),
            lay_out(&sizes, MAX_PAGE_PX, LEVELS)
        );
    }
}
