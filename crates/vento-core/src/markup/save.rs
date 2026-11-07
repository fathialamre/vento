//! Saving the flattened picture: a PNG without metadata, written as a new
//! file next to the original.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::archive::{Partial, claim_partial_file};
use crate::durable;
use crate::fileops::{Fingerprint, place_partial};

use super::Picture;

/// Encodes `p` as an 8-bit RGBA PNG. The only ancillary chunk is `sRGB`
/// (perceptual intent): no Exif, text, ICC profile, gamma or chromaticities.
///
/// # Panics
///
/// When `p.rgba` is not `width * height * 4` bytes, or a side is zero: the
/// picture then breaks the invariant every `Picture` is made with.
pub fn encode_png(p: &Picture) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, p.width, p.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder
        .write_header()
        .expect("writing to a Vec cannot fail");
    writer
        .write_image_data(&p.rgba)
        .expect("a picture holds width * height * 4 bytes");
    writer.finish().expect("writing to a Vec cannot fail");
    out
}

/// The saved file's name: the original's stem plus ` (edited).png`. A name
/// with no stem (a bare `.png`) becomes `image (edited).png`.
pub fn edited_name(original: &Path) -> OsString {
    // `Path` takes ".png" as a stem with no extension; it is a dotfile with
    // nothing to keep.
    let mut name = match original.file_stem() {
        Some(stem)
            if !stem.is_empty()
                && !(original.extension().is_none()
                    && stem.as_encoded_bytes().first() == Some(&b'.')) =>
        {
            stem.to_os_string()
        }
        _ => OsString::from("image"),
    };
    name.push(" (edited).png");
    name
}

/// A file Markup created.
#[derive(Debug)]
pub struct Written {
    /// Where the PNG now is.
    pub output: PathBuf,
    /// Its identity right after it was placed, for the files history.
    /// `None` when it could not be read: the file is saved all the same,
    /// but Undo has no way to tell it is still vento's and leaves it.
    pub fingerprint: Option<Fingerprint>,
}

/// Writes `png` beside `original` under a free name (`x (edited).png`, then
/// `x (edited) (2).png`, ...). The bytes go to a hidden partial that is
/// flushed and only then given its final name; nothing existing is replaced
/// and the partial is removed on any failure.
pub fn write_png_next_to(original: &Path, png: &[u8]) -> io::Result<Written> {
    write_via(
        original,
        |file| {
            file.write_all(png)?;
            durable::sync(file)
        },
        Fingerprint::of,
    )
}

/// [`write_png_next_to`] with the filling of the partial file given as
/// `write` and the reading of the placed file's identity as `fingerprint`,
/// so a failing write or fingerprint can be tested.
fn write_via(
    original: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
    fingerprint: impl FnOnce(&Path) -> io::Result<Fingerprint>,
) -> io::Result<Written> {
    let dir = match original.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let name = edited_name(original);
    let (partial, mut file) = claim_partial_file(dir, &name)?;
    let mut partial = Partial::new(partial);
    write(&mut file)?;
    drop(file);
    let output = place_partial(&partial.path, dir, &name, false)?;
    partial.published = true;
    // The file is in place: from here on the save has happened.
    let fingerprint = fingerprint(&output)
        .inspect_err(|e| {
            log::warn!(
                "saved {} but could not fingerprint it: {e}",
                output.display()
            );
        })
        .ok();
    Ok(Written {
        output,
        fingerprint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn picture() -> Picture {
        let (width, height) = (3u32, 2u32);
        let rgba = (0..width * height * 4).map(|i| (i * 7 + 3) as u8).collect();
        Picture {
            width,
            height,
            rgba,
        }
    }

    /// The type of every chunk in `png`, in order.
    fn chunk_types(png: &[u8]) -> Vec<String> {
        let mut types = Vec::new();
        let mut at = 8;
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            types.push(String::from_utf8(png[at + 4..at + 8].to_vec()).unwrap());
            at += 12 + len;
        }
        types
    }

    #[test]
    fn edited_name_keeps_stem() {
        assert_eq!(
            edited_name(Path::new("/x/Screenshot 2026-11-06 at 10.42.jpg")),
            OsString::from("Screenshot 2026-11-06 at 10.42 (edited).png")
        );
        assert_eq!(
            edited_name(Path::new("/x/.png")),
            OsString::from("image (edited).png")
        );
        assert_eq!(
            edited_name(Path::new("/x/.hidden.jpg")),
            OsString::from(".hidden (edited).png")
        );
    }

    #[test]
    fn second_save_is_numbered() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("shot.jpg");
        fs::write(&original, b"original bytes").unwrap();
        let png = encode_png(&picture());
        let first = write_png_next_to(&original, &png).unwrap();
        let second = write_png_next_to(&original, &png).unwrap();
        assert!(first.output.exists());
        assert!(second.output.exists());
        assert_ne!(first.output, second.output);
        assert_eq!(
            first.output.file_name().unwrap(),
            edited_name(&original).as_os_str()
        );
        assert_eq!(fs::read(&original).unwrap(), b"original bytes");
        assert_eq!(fs::read(&first.output).unwrap(), png);
        // The original, two outputs and no partial.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn no_partial_left_on_error() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("shot.jpg");
        fs::write(&original, b"x").unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        // Root ignores the mode: nothing to test then.
        let probe = dir.path().join("probe");
        if fs::write(&probe, b"").is_ok() {
            fs::remove_file(&probe).unwrap();
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let result = write_png_next_to(&original, &encode_png(&picture()));
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_err());
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![OsString::from("shot.jpg")]);
    }

    /// The names in `dir`, hidden ones included, sorted.
    fn listing(dir: &Path) -> Vec<OsString> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn failed_write_leaves_no_partial() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("shot.jpg");
        fs::write(&original, b"x").unwrap();
        let before = listing(dir.path());
        let result = write_via(
            &original,
            |file| {
                file.write_all(b"some bytes")?;
                Err(io::Error::other("disk full"))
            },
            Fingerprint::of,
        );
        assert!(result.is_err());
        assert_eq!(listing(dir.path()), before);
    }

    #[test]
    fn placed_file_without_fingerprint_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("shot.jpg");
        fs::write(&original, b"x").unwrap();
        let written = write_via(
            &original,
            |file| file.write_all(b"png bytes"),
            |_| Err(io::Error::other("cannot read")),
        )
        .expect("a placed file is a save");
        assert_eq!(written.output, dir.path().join("shot (edited).png"));
        assert_eq!(fs::read(&written.output).unwrap(), b"png bytes");
        assert!(written.fingerprint.is_none());
    }

    #[test]
    fn written_has_the_placed_file_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("shot.jpg");
        fs::write(&original, b"x").unwrap();
        let written = write_png_next_to(&original, b"png bytes").unwrap();
        assert_eq!(
            written.fingerprint,
            Some(Fingerprint::of(&written.output).unwrap())
        );
    }

    #[test]
    fn png_has_no_metadata_chunks() {
        let png = encode_png(&picture());
        let types = chunk_types(&png);
        assert_eq!(types.first().map(String::as_str), Some("IHDR"));
        assert_eq!(types.get(1).map(String::as_str), Some("sRGB"));
        assert_eq!(types.last().map(String::as_str), Some("IEND"));
        assert!(types[2..types.len() - 1].iter().all(|t| t == "IDAT"));
        assert!(types.len() >= 4);
    }

    #[test]
    fn png_round_trips_pixels() {
        let p = picture();
        let png = encode_png(&p);
        let mut reader = png::Decoder::new(io::Cursor::new(&png))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.width, info.height), (p.width, p.height));
        assert_eq!(info.color_type, png::ColorType::Rgba);
        assert_eq!(info.bit_depth, png::BitDepth::Eight);
        assert_eq!(&buf[..info.buffer_size()], p.rgba.as_slice());
    }
}
