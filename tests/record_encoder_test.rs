//! WebM encoder: synthetic frames in, valid file out.

use std::path::Path;
use std::time::Duration;

use cesar::record::encoder::{Encoder, Frame};

fn solid(width: u32, height: u32, shade: u8) -> Vec<u8> {
    let mut buf = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        buf.extend_from_slice(&[shade, 255 - shade, shade / 2, 255]);
    }
    buf
}

fn push_frames(enc: &mut Encoder, count: u32, width: u32, height: u32, first: u32) {
    for i in 0..count {
        let n = first + i;
        let rgba = solid(width, height, (n * 8 % 256) as u8);
        let frame = Frame {
            width,
            height,
            rgba: &rgba,
            at: Duration::from_millis(u64::from(n) * 66),
        };
        enc.push(&frame).expect("push");
    }
}

fn assert_webm(path: &Path) {
    let bytes = std::fs::read(path).expect("file exists");
    assert!(bytes.len() > 1024, "file too small: {}", bytes.len());
    assert_eq!(&bytes[..4], &[0x1A, 0x45, 0xDF, 0xA3]);
}

#[test]
fn encodes_synthetic_frames_to_a_valid_webm() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("out.webm");
    let mut enc = Encoder::start(&path, 320, 180, 15).expect("start");
    push_frames(&mut enc, 30, 320, 180, 0);
    assert_eq!(enc.finish(), Ok(30));
    assert_webm(&path);
}

#[test]
fn owned_frames_are_encoded_without_a_copy() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("out.webm");
    let mut enc = Encoder::start(&path, 320, 180, 15).expect("start");
    for i in 0..20u8 {
        let at = Duration::from_millis(u64::from(i) * 66);
        enc.push_owned(320, 180, at, solid(320, 180, i * 8)).expect("push");
    }
    assert!(enc.push_owned(320, 180, Duration::ZERO, vec![0u8; 10]).is_err());
    assert_eq!(enc.finish(), Ok(20));
    assert_webm(&path);
}

#[test]
fn finishing_without_frames_never_deletes_a_file_it_did_not_create() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("out.webm");
    std::fs::write(&path, b"existing").expect("write");
    let enc = Encoder::start(&path, 320, 180, 15).expect("start");
    assert_eq!(enc.finish(), Ok(0));
    assert!(path.exists(), "a file that was already there must not be deleted");
}

#[test]
fn finishing_without_frames_reports_zero_and_leaves_no_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("out.webm");
    let enc = Encoder::start(&path, 320, 180, 15).expect("start");
    assert_eq!(enc.finish(), Ok(0));
    assert!(!path.exists(), "an empty recording must not leave a broken file");
}

#[test]
fn frame_size_change_keeps_the_video_size() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("out.webm");
    let mut enc = Encoder::start(&path, 320, 180, 15).expect("start");
    push_frames(&mut enc, 10, 320, 180, 0);
    push_frames(&mut enc, 10, 400, 200, 10);
    enc.finish().expect("finish");
    assert_webm(&path);
}

#[test]
fn unwritable_destination_is_an_error() {
    let err = Encoder::start(Path::new("/proc/nope/x.webm"), 320, 180, 15)
        .err()
        .expect("must fail");
    assert!(err.contains("arquivo"), "{err}");
    assert!(err.contains("x.webm"), "{err}");
}

#[test]
fn missing_encoder_element_is_an_error_not_a_panic() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("out.webm");
    let err = Encoder::start_with_encoder(&path, 320, 180, 15, "vp9enc-que-nao-existe")
        .err()
        .expect("must fail");
    assert!(err.contains("vp9enc-que-nao-existe"), "{err}");
}
