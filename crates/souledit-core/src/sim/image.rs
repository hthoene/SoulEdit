//! PNG files.

use png::{ColorType, Encoder};

/// A PNG file with these pixels: red, green, blue, and how much it covers.
pub fn png(size: [u32; 2], pixels: &[[u8; 4]]) -> Vec<u8> {
    png_of(size, ColorType::Rgba, pixels.as_flattened())
}

/// A PNG file of another kind.
#[allow(
    clippy::expect_used,
    reason = "nothing in memory fails; a wrong number of pixels is a mistake of the test"
)]
pub fn png_of(size: [u32; 2], color: ColorType, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, size[0], size[1]);
    encoder.set_color(color);
    let mut writer = encoder.write_header().expect("a size above 0");
    writer.write_image_data(pixels).expect("all pixels");
    drop(writer);
    bytes
}
