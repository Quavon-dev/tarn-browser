// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

pub fn glyph(kind: &str) -> &'static str {
    match kind {
        "camera" | "camera and microphone" | "camera+microphone" => "camera",
        "microphone" => "mic",
        "location" | "geolocation" => "map-pin",
        crate::prompts::PROTECTED_MEDIA => "play",
        "notifications" => "bell",
        "credentials" | "certificate" => "key-round",
        "extension" => "shield",
        "alert" | "confirm" | "download" | "malicious download" | "resend form" => "triangle-alert",
        "external" => "external-link",
        _ => "info",
    }
}

pub fn file_glyph(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "zip" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "tar" | "dmg" | "pkg" | "deb" | "rpm" | "msi" | "exe" | "appimage" | "apk" | "ipa" => {
            "file-archive"
        }
        "pdf" | "txt" | "md" | "doc" | "docx" | "odt" | "rtf" | "csv" | "json" | "xml" | "html" | "epub" => "file-text",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "avif" | "bmp" | "tiff" => "file-image",
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "mp3" | "m4a" | "wav" | "flac" | "ogg" => "file-video",
        _ => "file",
    }
}

/// The tile of a file's glyph, `0xRRGGBB`, with the glyph in white on it.
pub fn file_colour(name: &str) -> u32 {
    match file_glyph(name) {
        "file-text" => 0xc4453a,
        "file-archive" => 0xad7615,
        "file-image" => 0x33679c,
        "file-video" => 0x6b568f,
        _ => 0x737b85,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_and_files_get_a_glyph() {
        assert_eq!((glyph("location"), glyph("camera"), glyph("alert"), glyph("text")), ("map-pin", "camera", "triangle-alert", "info"));
        assert_eq!(file_glyph("tarn-1.4.DMG"), "file-archive");
        assert_eq!(file_glyph("threat-model.pdf"), "file-text");
        assert_eq!(file_glyph("photo.HEIC"), "file-image");
        assert_eq!(file_glyph("README"), "file");
        for name in ["a.pdf", "a.zip", "a.png", "a.mp4", "a"] {
            assert!(crate::theme::contrast(0xffffffff, file_colour(name) << 8 | 0xff) >= 3., "{name}");
        }
    }
}
