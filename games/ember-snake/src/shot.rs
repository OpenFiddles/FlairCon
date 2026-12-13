//! Headless screenshot support (copied/adapted from the Magic Console shell):
//! MinimalSoftwareWindow software renderer + std-only PNG encoder, no display needed.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{Platform, PlatformError, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize};
use crate::AppWindow;

// ---------- headless screenshot platform (software renderer, no display) ----------
struct HeadlessPlatform {
    slot: Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>,
    clock: Rc<Cell<std::time::Duration>>,
}

impl Platform for HeadlessPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        window.set_size(PhysicalSize::new(1280, 720));
        *self.slot.borrow_mut() = Some(window.clone());
        Ok(window)
    }
    fn duration_since_start(&self) -> std::time::Duration {
        self.clock.get()
    }
}

fn render_frame(
    window: &MinimalSoftwareWindow,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    slint::platform::update_timers_and_animations();
    window.request_redraw();
    let (w, h) = (1280usize, 720usize);
    let mut buffer = vec![PremultipliedRgbaColor::default(); w * h];
    let mut rendered = false;
    window.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, w);
        rendered = true;
    });
    if !rendered {
        return Err("software renderer produced no frame".into());
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in &buffer {
        rgb.extend_from_slice(&[px.red, px.green, px.blue]);
    }
    Ok(png_encode(&rgb, w as u32, h as u32))
}

// ---------- minimal PNG encoder (zlib + fixed-Huffman deflate, std only) ----------
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

struct BitWriter {
    out: Vec<u8>,
    acc: u32,
    nbits: u32,
}
impl BitWriter {
    fn bits(&mut self, val: u32, n: u32) {
        self.acc |= val << self.nbits;
        self.nbits += n;
        while self.nbits >= 8 {
            self.out.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.nbits -= 8;
        }
    }
    fn huff(&mut self, code: u32, n: u32) {
        // Huffman codes are written most-significant-bit first.
        self.bits(code.reverse_bits() >> (32 - n), n);
    }
    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            self.out.push((self.acc & 0xFF) as u8);
        }
        self.out
    }
}

fn deflate_fixed(data: &[u8]) -> Vec<u8> {
    fn lit_code(sym: u16) -> (u32, u32) {
        match sym {
            0..=143 => (0x30 + sym as u32, 8),
            144..=255 => (0x190 + (sym as u32 - 144), 9),
            256..=279 => (sym as u32 - 256, 7),
            _ => (0xC0 + (sym as u32 - 280), 8),
        }
    }
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
        115, 131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u32; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
        1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u32; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
        12, 13, 13,
    ];

    let mut bw = BitWriter {
        out: Vec::new(),
        acc: 0,
        nbits: 0,
    };
    bw.bits(1, 1); // BFINAL
    bw.bits(0b01, 2); // BTYPE = fixed Huffman

    const HASH_SIZE: usize = 1 << 15;
    let mut table: Vec<Vec<u32>> = vec![Vec::new(); HASH_SIZE];
    let hash = |d: &[u8], i: usize| -> usize {
        let v = (d[i] as usize) << 16 | (d[i + 1] as usize) << 8 | d[i + 2] as usize;
        (v.wrapping_mul(0x9E37_79B1) >> 17) & (HASH_SIZE - 1)
    };
    let insert = |table: &mut Vec<Vec<u32>>, data: &[u8], j: usize| {
        if j + 3 <= data.len() {
            let h = hash(data, j);
            table[h].push(j as u32);
            if table[h].len() > 64 {
                table[h].remove(0);
            }
        }
    };

    let mut i = 0usize;
    while i < data.len() {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if i + 3 <= data.len() {
            let h = hash(data, i);
            for &pos in table[h].iter().rev().take(32) {
                let pos = pos as usize;
                if pos >= i || i - pos > 32768 {
                    continue;
                }
                let max = (data.len() - i).min(258);
                let mut len = 0;
                while len < max && data[pos + len] == data[i + len] {
                    len += 1;
                }
                if len > best_len {
                    best_len = len;
                    best_dist = i - pos;
                    if len >= 258 {
                        break;
                    }
                }
            }
        }
        if best_len >= 3 {
            let len = best_len;
            let mut sym = 28usize;
            while sym > 0 && (LEN_BASE[sym] as usize) > len {
                sym -= 1;
            }
            let (code, n) = lit_code(257 + sym as u16);
            bw.huff(code, n);
            if LEN_EXTRA[sym] > 0 {
                bw.bits((len - LEN_BASE[sym] as usize) as u32, LEN_EXTRA[sym]);
            }
            let mut dsym = 29usize;
            while dsym > 0 && (DIST_BASE[dsym] as usize) > best_dist {
                dsym -= 1;
            }
            bw.huff(dsym as u32, 5);
            if DIST_EXTRA[dsym] > 0 {
                bw.bits(
                    (best_dist - DIST_BASE[dsym] as usize) as u32,
                    DIST_EXTRA[dsym],
                );
            }
            for j in i..i + len {
                insert(&mut table, data, j);
            }
            i += len;
        } else {
            let (code, n) = lit_code(data[i] as u16);
            bw.huff(code, n);
            insert(&mut table, data, i);
            i += 1;
        }
    }
    let (code, n) = lit_code(256);
    bw.huff(code, n);
    bw.finish()
}

fn png_encode(rgb: &[u8], w: u32, h: u32) -> Vec<u8> {
    let stride = (w * 3) as usize;
    let mut raw = Vec::with_capacity((stride + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(1u8); // Sub filter
        for x in 0..stride {
            let cur = rgb[y * stride + x];
            let left = if x >= 3 { rgb[y * stride + x - 3] } else { 0 };
            raw.push(cur.wrapping_sub(left));
        }
    }
    let mut idat = vec![0x78, 0x9C];
    idat.extend_from_slice(&deflate_fixed(&raw));
    idat.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let chunk = |png: &mut Vec<u8>, name: &[u8; 4], data: &[u8]| {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(name);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend_from_slice(&crc.to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &idat);
    chunk(&mut png, b"IEND", &[]);
    png
}


/// Render the app headlessly at 1280x720 after `configure` sets up demo state.
pub fn screenshot<F: FnOnce(&AppWindow)>(path: &str, configure: F) -> Result<(), Box<dyn std::error::Error>> {
    let slot: Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>> = Rc::new(RefCell::new(None));
    let clock = Rc::new(Cell::new(std::time::Duration::ZERO));
    slint::platform::set_platform(Box::new(HeadlessPlatform { slot: slot.clone(), clock: clock.clone() }))
        .map_err(|e| format!("set_platform: {e:?}"))?;
    let app = AppWindow::new()?;
    configure(&app);
    app.show()?;
    let window = slot.borrow().clone().ok_or("window adapter was not created")?;
    clock.set(std::time::Duration::from_millis(2000)); // settle animations
    let png = render_frame(&window)?;
    std::fs::write(path, png)?;
    println!("wrote {path} (1280x720)");
    Ok(())
}
