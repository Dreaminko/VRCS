use crate::desktop_capture::image::{Image, encode_rgb_png};

pub(crate) trait ImageSource {
    fn dimensions(&self) -> (u32, u32);
    fn pixels(&self) -> &[u8];
    fn into_image(self) -> Image;
}
impl ImageSource for Image {
    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    fn into_image(self) -> Image {
        self
    }
}
#[cfg(windows)]
impl ImageSource for crate::vr_overlay::renderer::Texture {
    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    fn into_image(self) -> Image {
        Image {
            width: self.width,
            height: self.height,
            pixels: self.pixels,
        }
    }
}
use vrcs_core::VisionConfig;

pub(crate) fn resize(source: &impl ImageSource, max_edge: u32) -> Image {
    let (source_width, source_height) = source.dimensions();
    let scale = (max_edge.max(1) as f64 / source_width.max(source_height) as f64).min(1.0);
    let width = (source_width as f64 * scale).floor().max(1.0) as u32;
    let height = (source_height as f64 * scale).floor().max(1.0) as u32;
    if width == source_width && height == source_height {
        return Image {
            width,
            height,
            pixels: source.pixels().to_vec(),
        };
    }
    let src = source.pixels();
    let sw = source_width as usize;
    let sh = source_height as usize;
    let dw = width as usize;
    let dh = height as usize;
    let mut horiz = vec![0u8; dw * sh * 4];
    let x_ranges: Vec<(usize, usize)> = (0..dw)
        .map(|x| {
            let x0 = (x * sw) / dw;
            let x1 = (((x + 1) * sw).div_ceil(dw)).min(sw).max(x0 + 1);
            (x0, x1)
        })
        .collect();
    for y in 0..sh {
        let src_row = &src[y * sw * 4..(y + 1) * sw * 4];
        let dst_row = &mut horiz[y * dw * 4..(y + 1) * dw * 4];
        for (x, &(x0, x1)) in x_ranges.iter().enumerate() {
            let count = (x1 - x0) as u32;
            let half = count / 2;
            let mut sum = [0u32; 4];
            for sx in x0..x1 {
                let idx = sx * 4;
                sum[0] += src_row[idx] as u32;
                sum[1] += src_row[idx + 1] as u32;
                sum[2] += src_row[idx + 2] as u32;
                sum[3] += src_row[idx + 3] as u32;
            }
            let dst = x * 4;
            dst_row[dst] = ((sum[0] + half) / count) as u8;
            dst_row[dst + 1] = ((sum[1] + half) / count) as u8;
            dst_row[dst + 2] = ((sum[2] + half) / count) as u8;
            dst_row[dst + 3] = ((sum[3] + half) / count) as u8;
        }
    }
    let mut pixels = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        let y0 = (y * sh) / dh;
        let y1 = (((y + 1) * sh).div_ceil(dh)).min(sh).max(y0 + 1);
        let count = (y1 - y0) as u32;
        let half = count / 2;
        let dst_row = &mut pixels[y * dw * 4..(y + 1) * dw * 4];
        for x in 0..dw {
            let mut sum = [0u32; 4];
            for sy in y0..y1 {
                let idx = (sy * dw + x) * 4;
                sum[0] += horiz[idx] as u32;
                sum[1] += horiz[idx + 1] as u32;
                sum[2] += horiz[idx + 2] as u32;
                sum[3] += horiz[idx + 3] as u32;
            }
            let dst = x * 4;
            dst_row[dst] = ((sum[0] + half) / count) as u8;
            dst_row[dst + 1] = ((sum[1] + half) / count) as u8;
            dst_row[dst + 2] = ((sum[2] + half) / count) as u8;
            dst_row[dst + 3] = ((sum[3] + half) / count) as u8;
        }
    }
    Image {
        width,
        height,
        pixels,
    }
}

pub(crate) fn prepare_image(
    image: impl ImageSource,
    config: &VisionConfig,
) -> Result<Vec<u8>, String> {
    let (width, height) = image.dimensions();
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|size| size.checked_mul(4));
    if width == 0 || height == 0 || expected != Some(image.pixels().len()) {
        return Err("Invalid visual image".into());
    }
    let max_edge = config.image_max_edge.clamp(1, 4096);
    let mut image = if width <= max_edge && height <= max_edge {
        image.into_image()
    } else {
        resize(&image, max_edge)
    };
    loop {
        let bytes = encode_rgb_png(&image)?;
        if bytes.len() <= config.image_max_bytes {
            return Ok(bytes);
        }
        let edge = image.width.max(image.height);
        if edge <= 1 {
            return Err("Visual image exceeds the configured byte limit".into());
        }
        image = resize(&image, (edge * 3 / 4).max(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_capture::image::Image as Texture;

    #[test]
    fn image_preparation_respects_dimensions_and_rejects_invalid_buffers() {
        let image = Texture {
            width: 16,
            height: 8,
            pixels: vec![255; 16 * 8 * 4],
        };
        let config = VisionConfig {
            image_max_edge: 8,
            ..Default::default()
        };
        let png = prepare_image(image, &config).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 8);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 4);
        assert!(png.len() <= config.image_max_bytes);
        assert!(
            prepare_image(
                Texture {
                    width: 16,
                    height: 8,
                    pixels: vec![0; 4]
                },
                &config
            )
            .is_err()
        );
    }

    #[test]
    fn byte_limit_does_not_accept_an_oversize_png() {
        let config = VisionConfig {
            image_max_bytes: 1,
            ..Default::default()
        };
        assert!(
            prepare_image(
                Texture {
                    width: 4,
                    height: 4,
                    pixels: vec![255; 64]
                },
                &config
            )
            .is_err()
        );
    }

    #[test]
    fn downscale_preserves_thin_strokes_via_box_averaging() {
        // 4x2 image where col 1 is a thin dark stroke (0) on white (255).
        let image = Texture {
            width: 4,
            height: 2,
            pixels: vec![
                255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, //
                255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255,
            ],
        };
        let resized = resize(&image, 2);
        assert_eq!((resized.width, resized.height), (2, 1));
        assert_eq!(&resized.pixels[..4], &[128, 128, 128, 255]);
        assert_eq!(&resized.pixels[4..8], &[255, 255, 255, 255]);
    }
}
