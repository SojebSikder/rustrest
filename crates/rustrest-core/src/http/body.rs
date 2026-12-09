//! Classifying a response body as text or binary, and the byte-level views
//! (hex dump, Base64) the response pane offers for it.

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;

/// what a response body is, decided once when the response arrives
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BodyKind {
    /// readable text (JSON, HTML, XML, plain text, ...)
    #[default]
    Text,
    /// a raster image in a format the preview can decode
    Image,
    /// an SVG document: text, but it also has an image preview
    Svg,
    /// any other non-text payload (PDF, archives, audio, unknown bytes, ...)
    Binary,
}

impl BodyKind {
    /// whether showing the body as text would just be noise
    pub fn is_binary(self) -> bool {
        matches!(self, BodyKind::Image | BodyKind::Binary)
    }

    /// whether the body has a visual preview
    pub fn has_image_preview(self) -> bool {
        matches!(self, BodyKind::Image | BodyKind::Svg)
    }
}

/// how many leading bytes are sniffed when the `Content-Type` doesn't decide
const SNIFF_LEN: usize = 8 * 1024;

/// classifies a body from its `Content-Type` (if any) and its bytes.
pub fn classify_body(content_type: Option<&str>, body: &[u8]) -> BodyKind {
    let mime = content_type
        .map(|ct| {
            ct.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();

    if mime == "image/svg+xml" {
        return BodyKind::Svg;
    }
    // the bytes win over the header: servers often label images as
    // `application/octet-stream`, and an `image/*` we can't decode is just binary
    if sniff_raster_image(body) {
        return BodyKind::Image;
    }
    if body.is_empty() {
        return BodyKind::Text;
    }
    if is_text_mime(&mime) {
        return BodyKind::Text;
    }
    if is_binary_mime(&mime) {
        return BodyKind::Binary;
    }
    if looks_like_text(body) {
        BodyKind::Text
    } else {
        BodyKind::Binary
    }
}

fn is_text_mime(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.ends_with("/json")
        || mime.ends_with("+json")
        || mime.ends_with("/xml")
        || mime.ends_with("+xml")
        || mime.contains("javascript")
        || mime.contains("ecmascript")
        || mime.contains("yaml")
        || mime.contains("graphql")
        || mime == "application/x-www-form-urlencoded"
        || mime == "application/x-ndjson"
}

fn is_binary_mime(mime: &str) -> bool {
    mime.starts_with("image/")
        || mime.starts_with("audio/")
        || mime.starts_with("video/")
        || mime.starts_with("font/")
        || matches!(
            mime,
            "application/octet-stream"
                | "application/pdf"
                | "application/zip"
                | "application/gzip"
                | "application/x-gzip"
                | "application/x-tar"
                | "application/x-7z-compressed"
                | "application/x-rar-compressed"
                | "application/wasm"
                | "application/msword"
                | "application/protobuf"
                | "application/x-protobuf"
                | "application/grpc"
                | "application/msgpack"
                | "application/x-msgpack"
                | "application/cbor"
        )
        || mime.starts_with("application/vnd.openxmlformats")
        || mime.starts_with("application/vnd.ms-")
}

/// raster formats the preview can decode, recognised by their magic bytes
fn sniff_raster_image(body: &[u8]) -> bool {
    body.starts_with(b"\x89PNG\r\n\x1a\n")
        || body.starts_with(b"\xFF\xD8\xFF")
        || body.starts_with(b"GIF87a")
        || body.starts_with(b"GIF89a")
        || (body.len() >= 12 && &body[..4] == b"RIFF" && &body[8..12] == b"WEBP")
        // "BM" alone is too common a text prefix: also require the header's
        // file size to match
        || (body.starts_with(b"BM")
            && body.len() >= 14
            && u32::from_le_bytes([body[2], body[3], body[4], body[5]]) as usize == body.len())
        || body.starts_with(b"\x00\x00\x01\x00")
}

/// no NULs and valid UTF-8 in the sniffed prefix (a char cut off at the end
/// of the prefix doesn't count against it)
fn looks_like_text(body: &[u8]) -> bool {
    let prefix = &body[..body.len().min(SNIFF_LEN)];
    if prefix.contains(&0) {
        return false;
    }
    match std::str::from_utf8(prefix) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && prefix.len() < body.len(),
    }
}

/// bytes per hex dump row
const HEX_ROW: usize = 16;

/// a classic hex dump: offset, 16 hex bytes, and their printable ASCII.
/// Stops after `max_bytes`, noting how much was left out.
pub fn hex_dump(body: &[u8], max_bytes: usize) -> String {
    use std::fmt::Write as _;

    let shown = &body[..body.len().min(max_bytes)];
    let mut out = String::with_capacity(shown.len() / HEX_ROW * 80 + 80);
    for (row, chunk) in shown.chunks(HEX_ROW).enumerate() {
        if row > 0 {
            out.push('\n');
        }
        let _ = write!(out, "{:08x}  ", row * HEX_ROW);
        for i in 0..HEX_ROW {
            match chunk.get(i) {
                Some(b) => {
                    let _ = write!(out, "{b:02x} ");
                }
                None => out.push_str("   "),
            }
            if i == 7 {
                out.push(' ');
            }
        }
        out.push_str(" |");
        out.extend(chunk.iter().map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '.'
            }
        }));
        out.push('|');
    }
    if shown.len() < body.len() {
        let _ = write!(
            out,
            "\n... {} more bytes not shown (showing the first {})",
            body.len() - shown.len(),
            shown.len()
        );
    }
    out
}

/// characters per line of the wrapped Base64 view (the MIME line length)
const BASE64_LINE: usize = 76;

/// the body as one unbroken Base64 string, for copying
pub fn base64_encode(body: &[u8]) -> String {
    BASE64_STANDARD.encode(body)
}

/// the body as Base64, wrapped so the editor never lays out one huge line
pub fn base64_wrapped(body: &[u8]) -> String {
    let encoded = base64_encode(body);
    let mut out = String::with_capacity(encoded.len() + encoded.len() / BASE64_LINE + 1);
    // Base64 output is pure ASCII, so byte chunks are char chunks
    for (i, line) in encoded.as_bytes().chunks(BASE64_LINE).enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(std::str::from_utf8(line).unwrap_or_default());
    }
    out
}
