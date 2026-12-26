//! Strips EXIF, GPS, ICC camera-profile, and text-metadata payloads from
//! PNG and JPEG files.
//!
//! Deliberately implemented as a direct container parser (no image
//! decode/re-encode) rather than pulling in a full image crate: this keeps
//! the binary small, keeps pixel data byte-for-byte identical, and keeps
//! the operation fast since we only ever copy bytes, never decode them.

const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// PNG ancillary chunk types that can carry identifying metadata:
/// tEXt/zTXt/iTXt (free-text, often includes software/author/host),
/// eXIf (embedded EXIF block, PNG's EXIF carrier), tIME (last-modified
/// timestamp), and iCCP (embedded ICC color profile, which can fingerprint
/// a specific camera/device).
const PNG_STRIP_CHUNKS: &[&[u8; 4]] = &[b"tEXt", b"zTXt", b"iTXt", b"eXIf", b"tIME", b"iCCP"];

#[derive(Debug)]
pub enum ImageError {
    UnknownFormat,
    Truncated,
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageError::UnknownFormat => write!(f, "not a recognized PNG or JPEG file"),
            ImageError::Truncated => write!(f, "file is truncated or malformed"),
        }
    }
}
impl std::error::Error for ImageError {}

pub enum Format {
    Png,
    Jpeg,
}

pub fn detect_format(data: &[u8]) -> Result<Format, ImageError> {
    if data.len() >= 8 && data[..8] == PNG_SIGNATURE {
        return Ok(Format::Png);
    }
    if data.len() >= 3 && data[0] == 0xFF && data[1] == 0xD8 && data[2] == 0xFF {
        return Ok(Format::Jpeg);
    }
    Err(ImageError::UnknownFormat)
}

/// Removes metadata-carrying ancillary chunks from a PNG file.
/// Pixel data (IDAT), the header (IHDR), palette (PLTE), and any
/// non-metadata ancillary chunks (e.g. pHYs, bKGD, gAMA) are preserved
/// byte-for-byte, so no recompression or CRC recomputation is needed --
/// we only ever drop whole chunks, never touch kept ones.
pub fn strip_png_metadata(data: &[u8]) -> Result<(Vec<u8>, usize), ImageError> {
    if data.len() < 8 || data[..8] != PNG_SIGNATURE {
        return Err(ImageError::UnknownFormat);
    }
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&PNG_SIGNATURE);

    let mut pos = 8usize;
    let mut stripped = 0usize;

    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let chunk_type: [u8; 4] = data[pos + 4..pos + 8].try_into().unwrap();
        let chunk_total_len = 8 + len + 4; // length + type + data + crc
        if pos + chunk_total_len > data.len() {
            return Err(ImageError::Truncated);
        }

        if PNG_STRIP_CHUNKS.iter().any(|t| **t == chunk_type) {
            stripped += 1;
        } else {
            out.extend_from_slice(&data[pos..pos + chunk_total_len]);
        }

        pos += chunk_total_len;
        if &chunk_type == b"IEND" {
            break;
        }
    }

    Ok((out, stripped))
}

/// JPEG marker segments that carry identifying metadata:
/// APP1 (0xE1: EXIF -- camera make/model/GPS, and/or XMP), APP2 (0xE2:
/// often an embedded ICC color profile tied to a specific device), APP13
/// (0xED: Photoshop "IRB" metadata block), and COM (0xFE: free-text
/// comments). SOI/EOI/SOS/scan data and all pixel-bearing segments are
/// copied through untouched.
fn is_strippable_marker(marker: u8) -> bool {
    matches!(marker, 0xE1 | 0xE2 | 0xED | 0xFE)
}

/// Markers with no length/payload at all.
fn is_standalone_marker(marker: u8) -> bool {
    matches!(marker, 0xD0..=0xD7 | 0x01 | 0xD8 | 0xD9)
}

pub fn strip_jpeg_metadata(data: &[u8]) -> Result<(Vec<u8>, usize), ImageError> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return Err(ImageError::UnknownFormat);
    }
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&data[0..2]); // SOI
    let mut pos = 2usize;
    let mut stripped = 0usize;

    while pos + 1 < data.len() {
        if data[pos] != 0xFF {
            // Shouldn't happen between markers; bail out safely by copying
            // the remainder through unmodified.
            out.extend_from_slice(&data[pos..]);
            return Ok((out, stripped));
        }
        // Skip fill bytes (0xFF padding before a marker).
        let mut mpos = pos;
        while mpos < data.len() && data[mpos] == 0xFF {
            mpos += 1;
        }
        if mpos >= data.len() {
            break;
        }
        let marker = data[mpos];
        let marker_start = pos;
        let after_marker = mpos + 1;

        if marker == 0xD9 {
            // EOI: end of image.
            out.extend_from_slice(&data[marker_start..after_marker]);
            pos = after_marker;
            break;
        }

        if is_standalone_marker(marker) {
            out.extend_from_slice(&data[marker_start..after_marker]);
            pos = after_marker;
            continue;
        }

        if after_marker + 2 > data.len() {
            return Err(ImageError::Truncated);
        }
        let seg_len =
            u16::from_be_bytes(data[after_marker..after_marker + 2].try_into().unwrap()) as usize;
        if seg_len < 2 || after_marker + seg_len > data.len() {
            return Err(ImageError::Truncated);
        }
        let segment_end = after_marker + seg_len;

        if marker == 0xDA {
            // Start of Scan: copy the header, then copy entropy-coded data
            // verbatim (scanning past byte-stuffed 0xFF00 and restart
            // markers) until the next real marker.
            out.extend_from_slice(&data[marker_start..segment_end]);
            let mut i = segment_end;
            while i < data.len() {
                if data[i] == 0xFF {
                    let next = data.get(i + 1).copied().unwrap_or(0);
                    if next == 0x00 || (0xD0..=0xD7).contains(&next) {
                        // stuffed byte or restart marker: part of scan data
                        i += 2;
                        continue;
                    } else {
                        break; // real marker follows
                    }
                }
                i += 1;
            }
            out.extend_from_slice(&data[segment_end..i]);
            pos = i;
            continue;
        }

        if is_strippable_marker(marker) {
            stripped += 1;
        } else {
            out.extend_from_slice(&data[marker_start..segment_end]);
        }
        pos = segment_end;
    }

    // In case we exited the loop without hitting EOI (malformed/truncated
    // trailing bytes), pass through whatever remains untouched.
    if pos < data.len() {
        out.extend_from_slice(&data[pos..]);
    }

    Ok((out, stripped))
}

/// Strips metadata from `data`, auto-detecting PNG vs JPEG.
pub fn strip_metadata(data: &[u8]) -> Result<(Vec<u8>, usize), ImageError> {
    match detect_format(data)? {
        Format::Png => strip_png_metadata(data),
        Format::Jpeg => strip_jpeg_metadata(data),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_chunk(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut c = Vec::new();
        c.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        c.extend_from_slice(kind);
        c.extend_from_slice(payload);
        c.extend_from_slice(&[0, 0, 0, 0]); // fake CRC, never validated by us
        c
    }

    fn sample_png_with_text_chunk() -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&PNG_SIGNATURE);
        data.extend_from_slice(&png_chunk(b"IHDR", &[0u8; 13]));
        data.extend_from_slice(&png_chunk(b"tEXt", b"Author\x00Jane Doe"));
        data.extend_from_slice(&png_chunk(b"eXIf", b"fakeexifbytes"));
        data.extend_from_slice(&png_chunk(b"IDAT", b"pixelbytes"));
        data.extend_from_slice(&png_chunk(b"IEND", b""));
        data
    }

    #[test]
    fn strips_png_text_and_exif_chunks() {
        let input = sample_png_with_text_chunk();
        let (out, stripped) = strip_png_metadata(&input).unwrap();
        assert_eq!(stripped, 2);
        assert!(!out.windows(4).any(|w| w == b"tEXt"));
        assert!(!out.windows(4).any(|w| w == b"eXIf"));
        // pixel data and structural chunks survive
        assert!(out.windows(4).any(|w| w == b"IHDR"));
        assert!(out.windows(4).any(|w| w == b"IDAT"));
        assert!(out.windows(4).any(|w| w == b"IEND"));
    }

    #[test]
    fn rejects_non_png_bytes() {
        let input = b"not a png file at all";
        assert!(strip_png_metadata(input).is_err());
    }

    fn sample_jpeg_with_exif() -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&[0xFF, 0xD8]); // SOI
                                               // APP1 EXIF segment
        let exif_payload = b"Exif\x00\x00FAKEEXIFDATA";
        let seg_len = (exif_payload.len() + 2) as u16;
        data.extend_from_slice(&[0xFF, 0xE1]);
        data.extend_from_slice(&seg_len.to_be_bytes());
        data.extend_from_slice(exif_payload);
        // DQT (kept)
        let dqt_payload = [0u8; 5];
        data.extend_from_slice(&[0xFF, 0xDB]);
        data.extend_from_slice(&((dqt_payload.len() + 2) as u16).to_be_bytes());
        data.extend_from_slice(&dqt_payload);
        // SOS + fake scan data
        let sos_payload = [0u8; 4];
        data.extend_from_slice(&[0xFF, 0xDA]);
        data.extend_from_slice(&((sos_payload.len() + 2) as u16).to_be_bytes());
        data.extend_from_slice(&sos_payload);
        data.extend_from_slice(&[0xAA, 0xBB, 0xCC]); // entropy-coded data
        data.extend_from_slice(&[0xFF, 0xD9]); // EOI
        data
    }

    #[test]
    fn strips_jpeg_exif_segment() {
        let input = sample_jpeg_with_exif();
        let (out, stripped) = strip_jpeg_metadata(&input).unwrap();
        assert_eq!(stripped, 1);
        assert!(!out.windows(4).any(|w| w == b"Exif"));
        // DQT and scan data survive
        assert!(out.windows(2).any(|w| w == [0xFF, 0xDB]));
        assert_eq!(&out[out.len() - 2..], &[0xFF, 0xD9]);
    }

    #[test]
    fn rejects_non_jpeg_bytes() {
        let input = b"also not an image";
        assert!(strip_jpeg_metadata(input).is_err());
    }
}
