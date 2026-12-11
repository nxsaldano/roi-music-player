use eframe::egui::ecolor::Hsva;
use eframe::egui::{Color32, ColorImage};
use image::{RgbaImage, imageops};

// Everything the app needs from one album cover
pub struct Look {
    pub cover: ColorImage,       // the cover itself (at most 512x512)
    pub backdrop: ColorImage,    // a tiny, blurred copy: the window's background
    pub accent: Option<Color32>, // the cover's main color (None for gray covers)
}

pub fn analyze(bytes: &[u8]) -> Option<Look> {
    let cover = image::load_from_memory(bytes)
        .ok()?
        .thumbnail(512, 512)
        .to_rgba8();

    // A tiny copy is enough to find the colors and to blur
    let small = imageops::resize(&cover, 64, 64, imageops::FilterType::Triangle);
    let blurred = imageops::blur(&small, 5.0);

    Some(Look {
        cover: to_color_image(&cover),
        backdrop: to_color_image(&blurred),
        accent: accent(&small),
    })
}

fn to_color_image(image: &RgbaImage) -> ColorImage {
    let size = [image.width() as usize, image.height() as usize];
    ColorImage::from_rgba_unmultiplied(size, image.as_raw())
}

// Picks the cover's "vibrant" color: the hue that covers the most
// vivid pixels (grays, whites and blacks don't count), then made bright
// enough to read on a dark background.
pub fn accent(image: &RgbaImage) -> Option<Color32> {
    const BINS: usize = 24; // the color wheel in slices of 15 degrees
    let mut weight = [0.0f32; BINS];
    let mut hue_sum = [0.0f32; BINS];
    let mut saturation_sum = [0.0f32; BINS];
    let mut samples = 0.0f32;

    for pixel in image.pixels() {
        samples += 1.0;
        let hsv = Hsva::from_srgba_unmultiplied([pixel[0], pixel[1], pixel[2], 255]);
        if hsv.s < 0.25 || hsv.v < 0.25 {
            continue; // too gray or too dark to be "the color" of a cover
        }
        let bin = ((hsv.h * BINS as f32) as usize).min(BINS - 1);
        let w = hsv.s * hsv.s * hsv.v; // vivid pixels count more
        weight[bin] += w;
        hue_sum[bin] += hsv.h * w;
        saturation_sum[bin] += hsv.s * w;
    }

    let (best, best_weight) = weight
        .iter()
        .copied()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    // Almost no colorful pixels: a black and white cover
    if samples == 0.0 || best_weight < samples * 0.02 {
        return None;
    }

    let hue = hue_sum[best] / best_weight;
    let saturation = (saturation_sum[best] / best_weight).clamp(0.55, 0.9);
    let [r, g, b] = Hsva::new(hue, saturation, 1.0, 1.0).to_srgb();
    let color = Color32::from_rgb(r, g, b);

    // Dark blues and purples look dim even at full brightness: lighten them
    let luma = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0;
    let wanted = 0.55;
    Some(if luma < wanted {
        color.lerp_to_gamma(Color32::WHITE, (wanted - luma) / (1.0 - luma))
    } else {
        color
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn solid(r: u8, g: u8, b: u8) -> RgbaImage {
        RgbaImage::from_pixel(16, 16, Rgba([r, g, b, 255]))
    }

    #[test]
    fn a_red_cover_gives_a_red_accent() {
        let color = accent(&solid(200, 20, 30)).unwrap();
        assert!(
            color.r() > 200 && color.g() < 150 && color.b() < 150,
            "{color:?}"
        );
    }

    #[test]
    fn a_dark_blue_cover_gives_a_readable_accent() {
        let color = accent(&solid(10, 20, 200)).unwrap();
        let luma = (0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32)
            / 255.0;
        assert!(luma >= 0.5, "too dark: {color:?}");
        assert!(color.b() > color.r()); // still blue
    }

    #[test]
    fn gray_and_black_covers_have_no_accent() {
        assert!(accent(&solid(128, 128, 128)).is_none());
        assert!(accent(&solid(0, 0, 0)).is_none());
        assert!(accent(&solid(255, 255, 255)).is_none());
    }

    #[test]
    fn the_biggest_vivid_area_wins() {
        let mut image = solid(20, 200, 40); // mostly green
        for x in 0..3 {
            for y in 0..16 {
                image.put_pixel(x, y, Rgba([220, 20, 20, 255])); // a little red
            }
        }
        let color = accent(&image).unwrap();
        assert!(color.g() > color.r());
    }
}
