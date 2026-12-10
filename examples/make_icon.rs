//! Writes the app icon as a Windows `.ico` (16, 24, 32, 48, 64 px as 32-bit DIBs,
//! 256 px as PNG) for the installer, shortcuts and Installed Apps.
//! usage: cargo run --example make_icon -- <out.ico>
fn dib(size: u32) -> Vec<u8> {
    let rgba = aqua_glass::winint::icon_rgba(size);
    let mut v = Vec::new();
    // BITMAPINFOHEADER: height covers XOR + AND masks
    for x in [40u32, size, size * 2] {
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&32u16.to_le_bytes());
    v.extend_from_slice(&[0u8; 24]);
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            v.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    let row = size.div_ceil(32) * 4; // AND mask: all zero (alpha decides)
    v.extend(std::iter::repeat_n(0u8, (row * size) as usize));
    v
}

fn png(size: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_raw(size, size, aqua_glass::winint::icon_rgba(size)).unwrap();
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn main() {
    let out = std::env::args().nth(1).expect("usage: make_icon <out.ico>");
    let sizes = [16u32, 24, 32, 48, 64, 256];
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| if s == 256 { png(s) } else { dib(s) }).collect();
    let mut f = Vec::new();
    f.extend_from_slice(&[0, 0, 1, 0]);
    f.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let d = if *s >= 256 { 0 } else { *s as u8 };
        f.extend_from_slice(&[d, d, 0, 0]);
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&32u16.to_le_bytes());
        f.extend_from_slice(&(img.len() as u32).to_le_bytes());
        f.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in &images {
        f.extend_from_slice(img);
    }
    std::fs::write(&out, f).unwrap();
    println!("wrote {out}");
}
