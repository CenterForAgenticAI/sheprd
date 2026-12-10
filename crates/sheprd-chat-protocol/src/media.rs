//! Pictures in the conversation. The program checks an image's type and size
//! before it enters the transcript; a client still treats the bytes as
//! untrusted and decodes them with the same bounds.

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// The most base64 text one image carries, about 3.75 MiB of image bytes.
pub const MAX_IMAGE_DATA: usize = 5 * 1024 * 1024;

/// Exact length of a lowercase hex SHA-256 media content identifier.
pub const MEDIA_ID_LEN: usize = 64;

/// The most characters a picture's caption carries.
pub const MAX_CAPTION: usize = 300;

/// Whether `id` is a valid content-addressed media ID: exactly [`MEDIA_ID_LEN`]
/// lowercase ASCII hex digits (SHA-256). Strict validation prevents path
/// traversal and case-insensitive cache collisions on disk.
pub fn valid_media_id(id: &str) -> bool {
    id.len() == MEDIA_ID_LEN
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Deterministic lowercase hex SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(MEDIA_ID_LEN);
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Who put a picture in the conversation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    User,
    Agent,
}

/// The raster formats every client decodes. Vector formats are left out:
/// an SVG may name other files and fonts to load.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ImageType {
    #[serde(rename = "image/gif")]
    Gif,
    #[serde(rename = "image/jpeg")]
    Jpeg,
    #[serde(rename = "image/png")]
    Png,
    #[serde(rename = "image/webp")]
    Webp,
}

impl ImageType {
    /// The type a MIME type names, ignoring case and parameters.
    pub fn from_mime(mime: &str) -> Option<Self> {
        let essence = mime.split(';').next().unwrap_or("").trim();
        [Self::Gif, Self::Jpeg, Self::Png, Self::Webp]
            .into_iter()
            .find(|kind| kind.mime().eq_ignore_ascii_case(essence))
            .or_else(|| {
                essence
                    .eq_ignore_ascii_case("image/jpg")
                    .then_some(Self::Jpeg)
            })
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Gif => "image/gif",
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }
}

/// An image as standard base64 text of at most [`MAX_IMAGE_DATA`] bytes, or
/// (when negotiated via `Hello::lazy_media`) a lightweight content-addressed
/// reference with empty `data` and a valid SHA-256 `id`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Image {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub data: String,
    #[serde(rename = "mime_type")]
    pub kind: ImageType,
    /// Content-addressed lowercase hex SHA-256 digest of the decoded image
    /// bytes, present when the image can be fetched lazily via
    /// [`crate::Command::LoadMedia`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Size of the decoded image bytes when `id` is populated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_len: Option<u32>,
}

impl Image {
    /// The image, when its type is one clients decode and its data is
    /// bounded base64 text; whether the bytes decode is left to the client.
    pub fn new(mime: &str, data: String) -> Option<Self> {
        let kind = ImageType::from_mime(mime)?;
        let image = Self {
            data,
            kind,
            id: None,
            byte_len: None,
        };
        image.validate_inline().then_some(image)
    }

    /// A lazy content-addressed reference with no inline base64 bytes.
    pub fn lazy_ref(kind: ImageType, id: String, byte_len: Option<u32>) -> Option<Self> {
        valid_media_id(&id).then_some(Self {
            data: String::new(),
            kind,
            id: Some(id),
            byte_len,
        })
    }

    /// Whether `data` is non-empty bounded base64 text.
    pub fn validate_inline(&self) -> bool {
        !self.data.is_empty()
            && self.data.len() <= MAX_IMAGE_DATA
            && self
                .data
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
    }

    /// Whether this image is a valid lazy reference (empty inline data with a
    /// valid SHA-256 content ID).
    pub fn is_lazy(&self) -> bool {
        self.data.is_empty() && self.id.as_deref().is_some_and(valid_media_id)
    }

    /// Strict validation: non-lazy clients (`allow_lazy == false`) only accept
    /// images carrying bounded inline base64 data.
    pub fn validate(&self, allow_lazy: bool) -> bool {
        if self.data.is_empty() {
            allow_lazy && self.id.as_deref().is_some_and(valid_media_id)
        } else {
            self.validate_inline() && self.id.as_deref().is_none_or(valid_media_id)
        }
    }

    /// Decodes the inline standard base64 payload into raw image bytes.
    pub fn decode_bytes(&self) -> Option<Vec<u8>> {
        if !self.validate_inline() {
            return None;
        }
        base64::engine::general_purpose::STANDARD
            .decode(&self.data)
            .ok()
    }

    /// Computes `(sha256_hex, decoded_byte_len)` from inline base64 data.
    pub fn content_meta(&self) -> Option<(String, u32)> {
        let bytes = self.decode_bytes()?;
        let len = u32::try_from(bytes.len()).ok()?;
        Some((sha256_hex(&bytes), len))
    }

    /// Returns a lazy reference for this image (without inline base64 data),
    /// computing its SHA-256 content ID from the decoded bytes if needed.
    pub fn to_lazy_ref(&self) -> Option<Self> {
        if self.is_lazy() {
            return Some(self.clone());
        }
        let (id, byte_len) = self.content_meta()?;
        Self::lazy_ref(self.kind, id, Some(byte_len))
    }
}
