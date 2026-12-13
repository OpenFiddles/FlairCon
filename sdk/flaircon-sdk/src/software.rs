//! CPU software fallback renderer. Draws the same [`Scene`] the
//! GPU path draws (clear, spinning ember triangle, textured quad)
//! into an RGBA buffer. Used when no Vulkan/OpenGL adapter exists,
//! and for headless screenshots on GPU-less machines.

use crate::gfx::Scene;

pub struct SoftwareRenderer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>, // RGBA8
}

fn put(px: &mut [u8], w: u32, h: u32, x: i32, y: i32, c: [u8; 4]) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let i = ((y as u32 * w + x as u32) * 4) as usize;
    px[i..i + 4].copy_from_slice(&c);
}

fn tri(px: &mut [u8], w: u32, h: u32, v: [(f32, f32); 3], cols: [[u8; 4]; 3]) {
    let min_x = v.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor() as i32;
    let max_x = v.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil() as i32;
    let min_y = v.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor() as i32;
    let max_y = v.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() as i32;
    let area = (v[1].0 - v[0].0) * (v[2].1 - v[0].1) - (v[1].1 - v[0].1) * (v[2].0 - v[0].0);
    if area.abs() < 0.001 {
        return;
    }
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let (px_, py_) = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = ((v[1].0 - px_) * (v[2].1 - py_) - (v[1].1 - py_) * (v[2].0 - px_)) / area;
            let w1 = ((v[2].0 - px_) * (v[0].1 - py_) - (v[2].1 - py_) * (v[0].0 - px_)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let mut c = [0u8; 4];
                for i in 0..4 {
                    c[i] = (cols[0][i] as f32 * w0 + cols[1][i] as f32 * w1 + cols[2][i] as f32 * w2)
                        as u8;
                }
                put(px, w, h, x, y, c);
            }
        }
    }
}

impl SoftwareRenderer {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
        }
    }

    pub fn draw(&mut self, scene: &Scene) {
        let (w, h) = (self.width, self.height);
        let clear = [
            (scene.clear[0] * 255.0) as u8,
            (scene.clear[1] * 255.0) as u8,
            (scene.clear[2] * 255.0) as u8,
            255,
        ];
        for chunk in self.pixels.chunks_exact_mut(4) {
            chunk.copy_from_slice(&clear);
        }
        let cx = w as f32 / 2.0 + scene.offset[0] * w as f32 / 2.0;
        let cy = h as f32 / 2.0 - scene.offset[1] * h as f32 / 2.0;
        let r = h as f32 * 0.32;
        let mut v = [(0.0, 0.0); 3];
        for i in 0..3 {
            let a = scene.angle + i as f32 * std::f32::consts::TAU / 3.0 - std::f32::consts::FRAC_PI_2;
            v[i] = (cx + r * a.cos(), cy + r * a.sin());
        }
        // Ember palette: softened fiery orange, baby sky blue, warm gold.
        tri(
            &mut self.pixels,
            w,
            h,
            v,
            [[255, 138, 76, 255], [135, 206, 250, 255], [255, 205, 110, 255]],
        );
        // Textured/checker quad bottom-right, same spot as GPU path.
        let (qx, qy, qs) = (w as f32 * 0.78, h as f32 * 0.72, h as f32 * 0.16);
        for y in 0..qs as i32 {
            for x in 0..qs as i32 {
                let c = match &scene.texture {
                    Some(tex) => {
                        let tx = (x as u32 * tex.width() / qs as u32).min(tex.width() - 1);
                        let ty = (y as u32 * tex.height() / qs as u32).min(tex.height() - 1);
                        tex.get_pixel(tx, ty).0
                    }
                    None => {
                        if ((x / 16) + (y / 16)) % 2 == 0 {
                            [135, 206, 250, 255]
                        } else {
                            [255, 138, 76, 255]
                        }
                    }
                };
                put(&mut self.pixels, w, h, qx as i32 + x, qy as i32 + y, c);
            }
        }
    }

    pub fn save_png(&self, path: &std::path::Path) -> Result<(), String> {
        let img = image::RgbaImage::from_raw(self.width, self.height, self.pixels.clone())
            .ok_or("bad framebuffer")?;
        img.save(path).map_err(|e| e.to_string())
    }
}
