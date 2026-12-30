//! Deterministic host replay. Writes a 24-bit BMP without simulator dependencies.
use ai_passport::Diagnostics;
use passport_core::{
    Application, Event, FRAMES, Key, KeyEvent, Sample, Tile,
    screen::{HEIGHT, STRIPS, WIDTH},
};

fn frame(app: &mut impl Application) -> Vec<u8> {
    assert!(app.begin_frame());
    let mut tile = Tile::default();
    let mut image = Vec::new();
    for strip in 0..STRIPS {
        assert!(tile.start(strip));
        app.draw(&mut tile);
        for pair in tile.bytes().chunks_exact(2) {
            let rgb = u16::from_be_bytes([pair[0], pair[1]]);
            image.extend_from_slice(&[
                ((rgb & 31) * 255 / 31) as u8,
                (((rgb >> 5) & 63) * 255 / 63) as u8,
                ((rgb >> 11) * 255 / 31) as u8,
            ]);
        }
    }
    assert_eq!(image.len(), WIDTH * HEIGHT * 3);
    image
}
fn main() -> std::io::Result<()> {
    let mut app = Diagnostics::default();
    let boot = frame(&mut app);
    app.event(Event::Audio(true));
    app.event(Event::Motion(
        Sample {
            acceleration_g: [0., 0., 1.],
            gyro_dps: [-72., 34., 105.],
        },
        20_000,
    ));
    app.capture(&[4960; FRAMES]);
    app.event(Event::Tick(100));
    app.event(Event::Key(KeyEvent::Pressed(Key::Up)));
    let pixels = frame(&mut app);
    assert_ne!(boot, pixels);
    assert!(!app.begin_frame());
    app.event(Event::MotionLost);
    app.event(Event::Audio(false));
    assert_ne!(frame(&mut app), pixels);
    let mut bmp = vec![0; 54];
    bmp[..2].copy_from_slice(b"BM");
    for (offset, value) in [
        (2, 54 + pixels.len() as i32),
        (10, 54),
        (14, 40),
        (18, WIDTH as i32),
        (22, -(HEIGHT as i32)),
        (26, 1 | (24 << 16)),
    ] {
        bmp[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bmp.extend(pixels);
    std::fs::create_dir_all("target")?;
    std::fs::write("target/diagnostics.bmp", bmp)
}
