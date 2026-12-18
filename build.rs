use std::io::Write;
use std::path::PathBuf;

/// Generate a crisp 32x32 32-bpp BGRA Windows `.ico` file so `DJMAX-Stash.exe` carries
/// a bespoke minimalist geometric icon in Explorer, Shortcuts, and the Taskbar.
fn generate_ico_bytes() -> Vec<u8> {
    let w: u32 = 32;
    let h: u32 = 32;

    // 32x32 BGRA pixel data (bottom-up DIB order for ICO)
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let dib_y = (h - 1 - y) as usize;
        for x in 0..w {
            let idx = (dib_y * (w as usize) + (x as usize)) * 4;
            let in_box = (2..30).contains(&x) && (2..30).contains(&y);
            if !in_box {
                bgra[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let border = x == 2 || x == 29 || y == 2 || y == 29;
            let diag =
                (x as i32 - (31 - y as i32)).abs() <= 2 && (8..24).contains(&x) && (8..24).contains(&y);
            let arrow_top = (8..=10).contains(&y) && (15..=23).contains(&x);
            let arrow_right = (21..=23).contains(&x) && (8..=16).contains(&y);

            let rgba = if diag || arrow_top || arrow_right {
                [236u8, 238, 243, 255]
            } else if border {
                [54, 62, 80, 255]
            } else {
                [17, 19, 24, 255]
            };
            // BGRA
            bgra[idx] = rgba[2];
            bgra[idx + 1] = rgba[1];
            bgra[idx + 2] = rgba[0];
            bgra[idx + 3] = rgba[3];
        }
    }

    // 1-bpp AND mask (32 bits = 4 bytes per row * 32 rows = 128 bytes, all 0 since 32-bpp alpha is used)
    let and_mask = vec![0u8; 128];

    // BITMAPINFOHEADER (40 bytes)
    let mut bih = Vec::with_capacity(40);
    bih.extend_from_slice(&40u32.to_le_bytes()); // biSize
    bih.extend_from_slice(&(w as i32).to_le_bytes()); // biWidth
    bih.extend_from_slice(&((h * 2) as i32).to_le_bytes()); // biHeight (doubled for XOR + AND)
    bih.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    bih.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    bih.extend_from_slice(&0u32.to_le_bytes()); // biCompression (BI_RGB)
    bih.extend_from_slice(&(bgra.len() as u32).to_le_bytes()); // biSizeImage
    bih.extend_from_slice(&0i32.to_le_bytes());
    bih.extend_from_slice(&0i32.to_le_bytes());
    bih.extend_from_slice(&0u32.to_le_bytes());
    bih.extend_from_slice(&0u32.to_le_bytes());

    let image_size = (bih.len() + bgra.len() + and_mask.len()) as u32;
    let image_offset = 6u32 + 16u32;

    let mut ico = Vec::with_capacity((image_offset + image_size) as usize);
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = 1 (ICO)
    ico.extend_from_slice(&1u16.to_le_bytes()); // count = 1
    // ICONDIRENTRY
    ico.push(w as u8);
    ico.push(h as u8);
    ico.push(0); // palette
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // color planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
    ico.extend_from_slice(&image_size.to_le_bytes());
    ico.extend_from_slice(&image_offset.to_le_bytes());

    ico.extend_from_slice(&bih);
    ico.extend_from_slice(&bgra);
    ico.extend_from_slice(&and_mask);
    ico
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        if let Ok(out_dir) = std::env::var("OUT_DIR") {
            let ico_path = PathBuf::from(out_dir).join("djmax_stash.ico");
            if let Ok(mut f) = std::fs::File::create(&ico_path) {
                let _ = f.write_all(&generate_ico_bytes());
                let _ = f.flush();
                let mut res = winresource::WindowsResource::new();
                res.set_icon(ico_path.to_str().unwrap_or(""));
                res.set("ProductName", "DJMAX Stash");
                res.set("FileDescription", "DJMAX Stash Desktop & CLI Client");
                let _ = res.compile();
            }
        }
    }
}
