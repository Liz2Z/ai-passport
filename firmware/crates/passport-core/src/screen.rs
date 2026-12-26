//! A single, reusable RGB565 strip. Coordinates are absolute screen pixels.
use core::convert::Infallible;
use embedded_graphics::{pixelcolor::Rgb565, prelude::*, primitives::Rectangle};
pub const WIDTH: usize = 240;
pub const HEIGHT: usize = 320;
pub const ROWS: usize = 8;
pub const STRIPS: usize = HEIGHT / ROWS;
const _: () = assert!(HEIGHT.is_multiple_of(ROWS));
pub struct Tile {
    top: i32,
    bytes: [u8; WIDTH * ROWS * 2],
}
impl Default for Tile {
    fn default() -> Self {
        Self {
            top: 0,
            bytes: [0; WIDTH * ROWS * 2],
        }
    }
}
impl Tile {
    pub fn start(&mut self, index: usize) -> bool {
        if index >= STRIPS {
            return false;
        }
        self.top = (index * ROWS) as i32;
        self.bytes.fill(0);
        true
    }
    pub fn top(&self) -> u16 {
        self.top as u16
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}
impl Dimensions for Tile {
    fn bounding_box(&self) -> Rectangle {
        Rectangle::new(
            Point::new(0, self.top),
            Size::new(WIDTH as u32, ROWS as u32),
        )
    }
}
impl DrawTarget for Tile {
    type Color = Rgb565;
    type Error = Infallible;
    fn draw_iter<I: IntoIterator<Item = Pixel<Rgb565>>>(
        &mut self,
        pixels: I,
    ) -> Result<(), Infallible> {
        for Pixel(p, c) in pixels {
            if !self.bounding_box().contains(p) {
                continue;
            }
            let i = ((p.y - self.top) as usize * WIDTH + p.x as usize) * 2;
            self.bytes[i..i + 2].copy_from_slice(&c.into_storage().to_be_bytes());
        }
        Ok(())
    }
    fn fill_solid(&mut self, area: &Rectangle, color: Rgb565) -> Result<(), Infallible> {
        let clipped = area.intersection(&self.bounding_box());
        if clipped.size.width == 0 {
            return Ok(());
        }
        let bytes = color.into_storage().to_be_bytes();
        for y in clipped.rows() {
            let start = ((y - self.top) as usize * WIDTH + clipped.top_left.x as usize) * 2;
            for pair in
                self.bytes[start..start + 2 * clipped.size.width as usize].chunks_exact_mut(2)
            {
                pair.copy_from_slice(&bytes);
            }
        }
        Ok(())
    }
}
#[test]
fn clipping_and_wire_order() {
    let mut t = Tile::default();
    assert!(t.start(39));
    assert!(!t.start(40));
    t.fill_solid(
        &Rectangle::new(Point::new(-1, 311), Size::new(2, 2)),
        Rgb565::RED,
    )
    .unwrap();
    t.draw_iter([
        Pixel(Point::new(239, 319), Rgb565::BLUE),
        Pixel(Point::new(240, 319), Rgb565::GREEN),
    ])
    .unwrap();
    assert_eq!(&t.bytes()[..4], &[248, 0, 0, 0]);
    assert_eq!(&t.bytes()[3838..], &[0, 31]);
}
