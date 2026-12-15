#[path = "src/icon.rs"]
mod icon;

/// An .ico file with uncompressed pictures, which every part of Windows reads.
fn ico() -> Vec<u8> {
    let sizes = [16_usize, 20, 24, 32, 48, 64, 256];
    let mut head = [0_u16, 1, sizes.len() as u16].map(u16::to_le_bytes).concat();
    let mut pictures = Vec::new();
    for size in sizes {
        let pixels = icon::rgba(size);
        let mut picture = Vec::new();
        for value in [40, size as u32, 2 * size as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            picture.extend(value.to_le_bytes());
        }
        for row in pixels.chunks_exact(size * 4).rev() {
            for p in row.chunks_exact(4) {
                picture.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        picture.resize(picture.len() + size.div_ceil(32) * 4 * size, 0); // the old 1-bit mask
        let side = if size == 256 { 0 } else { size as u8 };
        head.extend([side, side, 0, 0, 1, 0, 32, 0]);
        head.extend((picture.len() as u32).to_le_bytes());
        head.extend(((6 + 16 * sizes.len() + pictures.len()) as u32).to_le_bytes());
        pictures.extend(picture);
    }
    head.extend(pictures);
    head
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("optomouse.ico");
    std::fs::write(&path, ico()).unwrap();
    let mut resource = winresource::WindowsResource::new();
    // An SDK that is not in its standard folder is found through PATH.
    let paths = std::env::var_os("PATH").unwrap_or_default();
    if let Some(folder) = std::env::split_paths(&paths).find(|folder| folder.join("rc.exe").is_file()) {
        resource.set_toolkit_path(folder.to_str().unwrap());
    }
    resource
        .set_icon(path.to_str().unwrap())
        .set("ProductName", "OptoMouse")
        .set("FileDescription", "OptoMouse")
        .compile()
        .unwrap();
}
