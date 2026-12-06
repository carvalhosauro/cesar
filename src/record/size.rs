//! Tamanho do vídeo e nome do arquivo.

use std::path::{Path, PathBuf};

const MAX_W: u32 = 1920;
const MAX_H: u32 = 1080;

/// Reduz para caber em 1920x1080 mantendo a proporção; pares e >= 2.
pub fn fit(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let (mw, mh) = (u64::from(MAX_W), u64::from(MAX_H));
    let (w, h) = if w > mw || h > mh {
        // escala = min(mw/w, mh/h), em inteiros
        if mw * h <= mh * w {
            (mw, (h * mw / w).max(1))
        } else {
            ((w * mh / h).max(1), mh)
        }
    } else {
        (w, h)
    };
    (even(w), even(h))
}

fn even(v: u64) -> u32 {
    let v = (v & !1).max(2);
    u32::try_from(v).unwrap_or(2)
}

pub fn output_path(dir: &Path, stamp: &str) -> PathBuf {
    dir.join(format!("cesar-{stamp}.webm"))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_small_pages() {
        assert_eq!(fit(1280, 720), (1280, 720));
    }

    #[test]
    fn fit_makes_odd_sizes_even() {
        assert_eq!(fit(1281, 721), (1280, 720));
    }

    #[test]
    fn fit_caps_4k_keeping_ratio() {
        assert_eq!(fit(3840, 2160), (1920, 1080));
    }

    #[test]
    fn fit_caps_ultrawide() {
        let (w, h) = fit(3440, 1440);
        assert!(w <= 1920 && h <= 1080);
        assert!(w % 2 == 0 && h % 2 == 0);
        let a = 3440.0 / 1440.0;
        let b = f64::from(w) / f64::from(h);
        assert!((a - b).abs() / a < 0.01);
    }

    #[test]
    fn fit_never_returns_zero() {
        assert_eq!(fit(1, 1), (2, 2));
    }

    #[test]
    fn output_path_names_the_file() {
        assert_eq!(
            output_path(Path::new("/v/Cesar"), "2026-12-06-101530"),
            Path::new("/v/Cesar/cesar-2026-12-06-101530.webm")
        );
    }
}
