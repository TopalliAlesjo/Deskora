//! The remote screen in memory, and which parts of it the interface has not seen yet.
use super::{Patch, wire::*};
use eframe::egui::Color32;
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}
impl Area {
    pub fn new(x: usize, y: usize, w: usize, h: usize) -> Self {
        Self { x, y, w, h }
    }
    pub fn pixels(&self) -> usize {
        self.w * self.h
    }
    pub fn intersects(&self, other: &Self) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }
    fn union(&self, other: &Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Self {
            x,
            y,
            w: (self.x + self.w).max(other.x + other.w) - x,
            h: (self.y + self.h).max(other.y + other.h) - y,
        }
    }
}

pub(super) struct Screen {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<Color32>,
}
impl Screen {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            pixels: vec![Color32::BLACK; w * h],
        }
    }
    /// Every area sent by the server must pass here before its pixels are touched.
    pub fn check(&self, area: Area) -> io::Result<()> {
        if area.w == 0 || area.h == 0 || area.x + area.w > self.w || area.y + area.h > self.h {
            return Err(err("Rettangolo fuori dallo schermo"));
        }
        Ok(())
    }
    /// The lines of an area already checked.
    pub fn rows(&mut self, area: Area) -> impl Iterator<Item = &mut [Color32]> {
        self.pixels
            .chunks_exact_mut(self.w)
            .skip(area.y)
            .take(area.h)
            .map(move |row| &mut row[area.x..area.x + area.w])
    }
    pub fn fill(&mut self, area: Area, color: Color32) {
        for row in self.rows(area) {
            row.fill(color);
        }
    }
    /// Replaces an area with pixels stored line after line.
    pub fn write(&mut self, area: Area, pixels: &[Color32]) {
        for (row, line) in self.rows(area).zip(pixels.chunks_exact(area.w)) {
            row.copy_from_slice(line);
        }
    }
    /// Moves pixels inside the screen; source and destination may overlap.
    pub fn copy(&mut self, from_x: usize, from_y: usize, to: Area) {
        let mut line = |row: usize| {
            let from = (from_y + row) * self.w + from_x;
            self.pixels
                .copy_within(from..from + to.w, (to.y + row) * self.w + to.x);
        };
        if to.y > from_y {
            (0..to.h).rev().for_each(&mut line);
        } else {
            (0..to.h).for_each(&mut line);
        }
    }
    pub fn patch(&self, area: Area) -> Patch {
        let mut pixels = Vec::with_capacity(area.pixels());
        for row in self.pixels.chunks_exact(self.w).skip(area.y).take(area.h) {
            pixels.extend_from_slice(&row[area.x..area.x + area.w]);
        }
        Patch {
            x: area.x,
            y: area.y,
            w: area.w,
            h: area.h,
            pixels,
        }
    }
}

/// Changed areas. Near ones are joined, distant ones stay apart: two small changes in opposite
/// corners must not copy the whole screen.
#[derive(Default)]
pub(super) struct Dirty(Vec<Area>);
impl Dirty {
    /// Each area costs a copy and a transfer to the graphics card.
    const MAX: usize = 16;
    /// Unchanged pixels worth copying to spare one transfer.
    const WASTE: usize = 4096;

    pub fn add(&mut self, mut area: Area) {
        // A larger area may now touch others: look again from the start.
        while let Some(i) = self
            .0
            .iter()
            .position(|other| Self::waste(&area, other) <= Self::WASTE as isize)
        {
            area = area.union(&self.0.swap_remove(i));
        }
        self.0.push(area);
        if self.0.len() > Self::MAX {
            let (mut best, mut least) = ((0, 1), isize::MAX);
            for b in 1..self.0.len() {
                for a in 0..b {
                    let waste = Self::waste(&self.0[a], &self.0[b]);
                    if waste < least {
                        (best, least) = ((a, b), waste);
                    }
                }
            }
            let joined = self.0.swap_remove(best.1).union(&self.0[best.0]);
            self.0[best.0] = joined;
        }
    }
    /// Pixels copied for nothing when two areas become one; negative when they overlap.
    fn waste(a: &Area, b: &Area) -> isize {
        a.union(b).pixels() as isize - a.pixels() as isize - b.pixels() as isize
    }
    /// Whether an area overlaps the changed ones, or is near enough to be joined to them.
    pub fn reaches(&self, area: &Area) -> bool {
        self.0
            .iter()
            .any(|a| a.intersects(area) || Self::waste(a, area) <= Self::WASTE as isize)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn areas(&self) -> &[Area] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirty(areas: &[[usize; 4]]) -> Dirty {
        let mut dirty = Dirty::default();
        for [x, y, w, h] in areas {
            dirty.add(Area::new(*x, *y, *w, *h));
        }
        dirty
    }
    #[test]
    fn distant_changes_stay_apart_and_near_ones_are_joined() {
        let corners = dirty(&[[0, 0, 20, 20], [3000, 2000, 20, 20]]);
        assert_eq!(corners.areas().iter().map(Area::pixels).sum::<usize>(), 800);
        // A whole screen sent in tiles is one area.
        let tiles: Vec<_> = (0..40)
            .map(|i| [i % 8 * 256, i / 8 * 256, 256, 256])
            .collect();
        assert_eq!(dirty(&tiles).areas(), [Area::new(0, 0, 2048, 1280)]);
    }
    #[test]
    fn many_scattered_changes_are_limited_and_all_covered() {
        let areas: Vec<_> = (0..200)
            .map(|i| [i * 7919 % 3800, i * 104_729 % 2100, 10, 10])
            .collect();
        let dirty = dirty(&areas);
        assert!(dirty.areas().len() <= Dirty::MAX);
        for [x, y, w, h] in areas {
            assert!(
                dirty
                    .areas()
                    .iter()
                    .any(|a| a.x <= x && a.y <= y && a.x + a.w >= x + w && a.y + a.h >= y + h)
            );
        }
    }
}
