//! Favicons are drawn at 16 px, but sites serve up to 512 px icons (1 MB decoded each).
//! The sidebar keeps a texture per tab, so they are scaled down once when they arrive.

use gtk::gdk;
use gtk::gdk_pixbuf;
use gtk::prelude::*;

/// Largest side kept: 16 px drawn at up to 4× scale (HiDPI).
pub const MAX_ICON_PX: i32 = 64;

/// Size that fits `max` on the longer side, keeping the aspect ratio; unchanged if it fits.
pub fn fit(width: i32, height: i32, max: i32) -> (i32, i32) {
    let longer = width.max(height);
    if longer <= max {
        return (width, height);
    }
    let scale = |side: i32| ((f64::from(side) * f64::from(max) / f64::from(longer)).round() as i32).max(1);
    (scale(width), scale(height))
}

/// `texture` scaled down to `MAX_ICON_PX` (the same texture when already small).
pub fn shrink(texture: gdk::Texture) -> gdk::Texture {
    let (w, h) = (texture.width(), texture.height());
    let (nw, nh) = fit(w, h, MAX_ICON_PX);
    if (nw, nh) == (w, h) {
        return texture;
    }
    let mut downloader = gdk::TextureDownloader::new(&texture);
    downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = downloader.download_bytes();
    let pixbuf = gdk_pixbuf::Pixbuf::from_bytes(&bytes, gdk_pixbuf::Colorspace::Rgb, true, 8, w, h, stride as i32);
    let Some(small) = pixbuf.scale_simple(nw, nh, gdk_pixbuf::InterpType::Bilinear) else {
        return texture;
    };
    let small_bytes = small.read_pixel_bytes();
    gdk::MemoryTexture::new(
        nw,
        nh,
        gdk::MemoryFormat::R8g8b8a8,
        &small_bytes,
        small.rowstride() as usize,
    )
    .upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(size: i32) -> gdk::Texture {
        let px = [200u8, 30, 60, 255].repeat((size * size) as usize);
        gdk::MemoryTexture::new(
            size,
            size,
            gdk::MemoryFormat::R8g8b8a8,
            &gtk::glib::Bytes::from(&px),
            (size * 4) as usize,
        )
        .upcast()
    }

    #[test]
    fn shrink_scales_big_textures_and_keeps_colour() {
        let small = shrink(solid(512));
        assert_eq!((small.width(), small.height()), (64, 64));
        let mut downloader = gdk::TextureDownloader::new(&small);
        downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
        let (bytes, _) = downloader.download_bytes();
        assert_eq!(&bytes[..4], &[200, 30, 60, 255]);
        let tiny = solid(16);
        assert_eq!(shrink(tiny.clone()), tiny);
    }

    #[test]
    fn fit_keeps_small_icons() {
        assert_eq!(fit(32, 32, 64), (32, 32));
        assert_eq!(fit(64, 64, 64), (64, 64));
    }

    #[test]
    fn fit_scales_the_longer_side() {
        assert_eq!(fit(512, 512, 64), (64, 64));
        assert_eq!(fit(192, 96, 64), (64, 32));
        assert_eq!(fit(100, 300, 64), (21, 64));
        // Never collapses to zero.
        assert_eq!(fit(1000, 1, 64), (64, 1));
    }
}
