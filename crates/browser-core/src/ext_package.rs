// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Extension packages: unpack a `.zip`, `.crx` or folder, hash the tree, sweep leftovers.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Cursor, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::{CompressionMethod, ZipArchive};

pub const MAX_ARCHIVE_BYTES: u64 = 64 << 20;
pub const MAX_ENTRIES: usize = 4_000;
pub const MAX_DEPTH: usize = 16;
pub const MAX_WRITTEN: u64 = 64 << 20;
const MAX_MANIFEST: u64 = 1 << 20;
const MAX_CRX_HEADER: usize = 64 << 10;
const MAX_COMPONENT: usize = 255;
pub const TEMP_PREFIX: &str = ".tmp-";

pub type Result<T> = std::result::Result<T, String>;

fn refuse<T>(why: &str) -> Result<T> {
    Err(why.to_owned())
}

/// SHA-256 of the Chrome Web Store's CRX3 publisher key ("ecdsa_2017_public"), as Chromium pins it
/// in `components/crx_file/crx_verifier.cc` (`kPublisherKeyHash`).
const WEB_STORE_KEY_SHA256: [u8; 32] = [
    0x61, 0xf7, 0xf2, 0xa6, 0xbf, 0xcf, 0x74, 0xcd, 0x0b, 0xc1, 0xfe, 0x24, 0x97, 0xcc, 0x9b, 0x04, 0x25, 0x4c, 0x65, 0x8f, 0x79, 0xf2, 0x14, 0x53, 0x92, 0x86,
    0x7e, 0xa8, 0x36, 0x63, 0x67, 0xcf,
];
const MAX_CRX_PROOFS: usize = 8;

/// What a verified CRX3 header proves: the Chrome extension id and whether the Chrome Web Store signed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crx {
    pub id: String,
    pub web_store: bool,
}

/// The zip inside a file, and for a CRX3 file what its verified header proves. Every proof must
/// verify over the header and the zip, and one of them must be by the key the extension id names.
fn crx3<'a>(bytes: &'a [u8], publisher: &[u8; 32]) -> Result<(&'a [u8], Option<Crx>)> {
    if !bytes.starts_with(b"Cr24") {
        return Ok((bytes, None));
    }
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let (header, zip) = match (word(4), word(8)) {
        (Some(3), Some(len)) if len <= MAX_CRX_HEADER => match (bytes.get(12..12 + len), bytes.get(12 + len..)) {
            (Some(h), Some(z)) => (h, z),
            _ => return refuse("the CRX file is truncated"),
        },
        (Some(3), Some(_)) => return refuse("the CRX header is too large"),
        (Some(_), Some(_)) => return refuse("only CRX version 3 is supported"),
        _ => return refuse("the CRX file is truncated"),
    };
    let (mut proofs, mut signed) = (Vec::new(), None);
    for (field, value) in protobuf(header)? {
        match field {
            2 | 3 => {
                let (mut key, mut signature) = (None, None);
                for (f, v) in protobuf(value)? {
                    match f {
                        1 => key = Some(v),
                        2 => signature = Some(v),
                        _ => {}
                    }
                }
                let (Some(key), Some(signature)) = (key, signature) else { return refuse("the CRX header holds an incomplete proof") };
                proofs.push((field == 2, key, signature));
            }
            10000 => signed = Some(value),
            _ => {}
        }
    }
    if proofs.len() > MAX_CRX_PROOFS {
        return refuse("the CRX header holds too many proofs");
    }
    let signed = signed.unwrap_or_default();
    let crx_id = protobuf(signed)?.into_iter().filter(|(f, _)| *f == 1).map(|(_, v)| v).next_back();
    let Some(crx_id) = crx_id.filter(|id| id.len() == 16) else { return refuse("the CRX header names no extension id") };
    let signed_len = u32::try_from(signed.len()).map_err(|e| e.to_string())?;
    let message = [b"CRX3 SignedData\x00".as_slice(), &signed_len.to_le_bytes(), signed, zip].concat();
    let (mut own, mut web_store) = (false, false);
    for (rsa, key, signature) in proofs {
        verify_proof(rsa, key, signature, &message)?;
        let hash = Sha256::digest(key);
        own |= hash[..16] == *crx_id;
        web_store |= hash[..] == publisher[..];
    }
    if !own {
        return refuse("the CRX file is not signed by the key its extension id names");
    }
    let id = crx_id.iter().flat_map(|b| [b >> 4, b & 15]).map(|n| char::from(b'a' + n)).collect();
    Ok((zip, Some(Crx { id, web_store })))
}

fn verify_proof(rsa: bool, key: &[u8], signature: &[u8], message: &[u8]) -> Result<()> {
    use ring::signature::{ECDSA_P256_SHA256_ASN1, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey, VerificationAlgorithm};
    use x509_cert::der::{Decode, asn1::ObjectIdentifier};
    use x509_cert::spki::SubjectPublicKeyInfoRef;
    const RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
    const EC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
    const P256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");
    let spki = SubjectPublicKeyInfoRef::from_der(key).map_err(|_| "the CRX header holds a key that cannot be read".to_owned())?;
    let curve = spki.algorithm.parameters.and_then(|p| p.decode_as::<ObjectIdentifier>().ok());
    let algorithm: &dyn VerificationAlgorithm = match (rsa, spki.algorithm.oid, curve) {
        (true, RSA, _) => &RSA_PKCS1_2048_8192_SHA256,
        (false, EC, Some(P256)) => &ECDSA_P256_SHA256_ASN1,
        _ => return refuse("the CRX header holds a key of an unsupported kind"),
    };
    let point = spki.subject_public_key.as_bytes().ok_or("the CRX header holds a key that cannot be read")?;
    UnparsedPublicKey::new(algorithm, point).verify(message, signature).map_err(|_| "the CRX signature is not valid".to_owned())
}

/// The length-delimited fields of a protobuf message as `(field, bytes)`; other wire types are skipped.
fn protobuf(mut input: &[u8]) -> Result<Vec<(u64, &[u8])>> {
    fn varint(input: &mut &[u8]) -> Result<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = input.split_first().ok_or("the CRX header is malformed")?;
            *input = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        refuse("the CRX header is malformed")
    }
    let mut out = Vec::new();
    while !input.is_empty() {
        let key = varint(&mut input)?;
        let skip = match key & 7 {
            0 => {
                varint(&mut input)?;
                0
            }
            1 => 8,
            5 => 4,
            2 => {
                let len = usize::try_from(varint(&mut input)?).map_err(|e| e.to_string())?;
                let value = input.get(..len).ok_or("the CRX header is malformed")?;
                out.push((key >> 3, value));
                len
            }
            _ => return refuse("the CRX header is malformed"),
        };
        input = input.get(skip..).ok_or("the CRX header is malformed")?;
    }
    Ok(out)
}

/// The checked relative path of an entry, or `None` for the wrapper directory itself.
fn entry_path(name: &str, wrapped: Option<&mut Option<String>>) -> Result<Option<PathBuf>> {
    let mut parts: Vec<&str> = name.split('/').collect();
    if name.ends_with('/') {
        parts.pop();
    }
    if let Some(top) = wrapped {
        if parts.len() < 2 && !name.ends_with('/') {
            return refuse("the archive has files outside its top directory");
        }
        let first = parts.remove(0).to_owned();
        if top.get_or_insert_with(|| first.clone()) != &first {
            return refuse("the archive has more than one top directory");
        }
        if parts.is_empty() {
            return Ok(None);
        }
    }
    if parts.len() > MAX_DEPTH {
        return refuse("the archive is nested too deeply");
    }
    for part in &parts {
        let bad = part.is_empty()
            || *part == "."
            || *part == ".."
            || part.len() > MAX_COMPONENT
            || part.chars().any(|c| c.is_control() || c == '\\' || c == '\0' || c == ':')
            || part.ends_with(['.', ' '])
            || windows_reserved(part);
        if bad {
            return refuse("the archive holds an unsafe file name");
        }
    }
    let path: PathBuf = parts.iter().collect();
    if !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return refuse("the archive holds an unsafe file name");
    }
    Ok(Some(path))
}

fn windows_reserved(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" => true,
        s => s
            .strip_prefix("COM")
            .or_else(|| s.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}")),
    }
}

/// How the file system may see a name: case and Unicode form do not tell entries apart on APFS.
fn fold(path: &Path) -> String {
    path.to_string_lossy().nfd().collect::<String>().to_lowercase().nfc().collect()
}

const S_IFMT: u32 = 0o170_000;
const S_IFREG: u32 = 0o100_000;
const S_IFDIR: u32 = 0o040_000;

/// The file extensions a package file may carry; a Firefox `.xpi` is a `.zip`.
pub const PACKAGE_EXTENSIONS: [&str; 3] = ["zip", "crx", "xpi"];

/// Whether `path` names a package file by its extension.
pub fn is_package_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| PACKAGE_EXTENSIONS.iter().any(|p| e.eq_ignore_ascii_case(p)))
}

/// Unpacks `bytes` into `dest`, which must not exist yet, and returns what a CRX3 header proved.
/// With `wrapped`, the archive's single top directory (as in a GitHub source archive) is stripped.
pub fn unpack(bytes: &[u8], dest: &Path, wrapped: bool) -> Result<Option<Crx>> {
    let (zip, crx) = crx3(bytes, &WEB_STORE_KEY_SHA256)?;
    let parent = dest.parent().ok_or("no parent directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = parent.join(format!("{TEMP_PREFIX}{}", uuid::Uuid::new_v4()));
    let unpacked = extract(zip, &temp, wrapped).and_then(|()| check_manifest(&temp));
    // macOS 15 refuses to rename a directory without write permission, so the top is sealed after the move.
    let done = unpacked.and_then(|()| {
        seal(&temp).and_then(|()| set_mode(&temp, 0o700)).map_err(|e| e.to_string())?;
        fs::rename(&temp, dest).map_err(|e| e.to_string())?;
        set_mode(dest, 0o555).map_err(|e| {
            remove_tree(dest).ok();
            e.to_string()
        })
    });
    if done.is_err() {
        remove_tree(&temp).ok();
    }
    done.map(|()| crx)
}

/// Options to read a file without following a link in the last part of its path (`O_NOFOLLOW`)
/// and without blocking on a FIFO (`O_NONBLOCK`). `own_tree`, for a tree Tarn unpacked itself,
/// also refuses a link anywhere in the path on macOS and iOS (`O_NOFOLLOW_ANY`) and opens a link
/// itself on Windows; without it Windows follows a link, so a cloud drive's placeholder downloads.
pub(crate) fn no_follow(own_tree: bool) -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    OpenOptionsExt::custom_flags(&mut options, if own_tree { 0x2000_0000 } else { 0x100 } | 0x4);
    #[cfg(all(any(target_os = "linux", target_os = "android"), target_arch = "x86_64"))]
    OpenOptionsExt::custom_flags(&mut options, 0o400_000 | 0o4000);
    #[cfg(all(any(target_os = "linux", target_os = "android"), any(target_arch = "aarch64", target_arch = "arm")))]
    OpenOptionsExt::custom_flags(&mut options, 0o100_000 | 0o4000);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, if own_tree { 0x0020_0000 } else { 0 });
    #[cfg(not(any(target_os = "macos", target_os = "ios", windows)))]
    let _ = own_tree;
    options
}

/// Opens a regular file without following a link, and reads it at most `limit` bytes.
fn read_plain_file(path: &Path, before: &fs::Metadata, limit: u64, root: &Path) -> Result<Vec<u8>> {
    let file = no_follow(true).open(path).map_err(|e| e.to_string())?;
    let held = file.metadata().map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let (same, linked) = {
        use std::os::unix::fs::MetadataExt;
        ((held.dev(), held.ino()) == (before.dev(), before.ino()), held.nlink() > 1)
    };
    #[cfg(windows)]
    let linked = winapi_util::file::information(&file).map_err(|e| e.to_string())?.number_of_links() > 1;
    if linked {
        return refuse("a file in the folder is a hard link; copy the folder and choose the copy");
    }
    #[cfg(windows)]
    let same = {
        let _ = before;
        std::os::windows::fs::MetadataExt::file_attributes(&held) & 0x400 == 0
    };
    #[cfg(target_os = "linux")]
    let inside = {
        use std::os::fd::AsRawFd;
        fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).is_ok_and(|opened| opened.starts_with(root))
    };
    #[cfg(not(target_os = "linux"))]
    let inside = {
        let _ = root;
        true
    };
    if !held.is_file() || !same || !inside {
        return refuse("the folder changed while it was read");
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return refuse("the folder is larger than 64 MB");
    }
    Ok(bytes)
}

/// Packs the folder `root` as a zip for `unpack`, which then holds it to the same rules as any
/// archive. Hidden entries are left out; a link, a file that changes while it is read or anything
/// over the limits is refused.
pub fn zip_folder(root: &Path) -> Result<Vec<u8>> {
    let canonical = fs::canonicalize(root).map_err(|e| e.to_string())?;
    fn add(zip: &mut ZipWriter<Cursor<Vec<u8>>>, root: &Path, dir: &Path, depth: usize, count: &mut usize, bytes: &mut u64) -> Result<()> {
        if depth > MAX_DEPTH {
            return refuse("the folder is nested too deeply");
        }
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            if name.starts_with('.') {
                continue;
            }
            let kind = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            *count += 1;
            if *count > MAX_ENTRIES {
                return refuse("the folder has too many files");
            }
            if kind.is_dir() {
                add(zip, root, &path, depth + 1, count, bytes)?;
            } else if kind.is_file() {
                let data = read_plain_file(&path, &kind, MAX_WRITTEN - *bytes, root)?;
                *bytes += data.len() as u64;
                let parts: Option<Vec<&str>> = path.strip_prefix(root).map_err(|e| e.to_string())?.components().map(|c| c.as_os_str().to_str()).collect();
                let Some(parts) = parts else { return refuse("the folder holds an unsafe file name") };
                let relative = parts.join("/");
                zip.start_file(relative, SimpleFileOptions::default().compression_method(CompressionMethod::Stored)).map_err(|e| e.to_string())?;
                zip.write_all(&data).map_err(|e| e.to_string())?;
            } else {
                return refuse("the folder has a link or another kind of file");
            }
        }
        Ok(())
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    add(&mut zip, &canonical, &canonical, 0, &mut 0, &mut 0)?;
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

fn extract(zip: &[u8], temp: &Path, wrapped: bool) -> Result<()> {
    let mut archive = ZipArchive::new(Cursor::new(zip)).map_err(|_| "not a valid zip archive".to_owned())?;
    if archive.len() > MAX_ENTRIES {
        return refuse("the archive has too many files");
    }
    archive.validate_header_consistency().map_err(|_| "the archive's headers disagree".to_owned())?;
    fs::create_dir(temp).map_err(|e| e.to_string())?;
    let mut seen = HashSet::new();
    let mut written = 0u64;
    let mut top = None;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(|_| "not a valid zip archive".to_owned())?;
        let name = std::str::from_utf8(entry.name_raw()).map_err(|_| "the archive holds a file name that is not UTF-8".to_owned())?.to_owned();
        if entry.encrypted() {
            return refuse("the archive is encrypted");
        }
        let kind = entry.unix_mode().map(|m| m & S_IFMT).filter(|k| *k != 0);
        let dir = name.ends_with('/');
        if entry.is_symlink() || kind.is_some_and(|k| k != if dir { S_IFDIR } else { S_IFREG }) {
            return refuse("the archive holds a link or special file");
        }
        let Some(path) = entry_path(&name, wrapped.then_some(&mut top))? else { continue };
        if !seen.insert(fold(&path)) {
            return refuse("the archive holds two files with the same name");
        }
        let target = temp.join(&path);
        if dir {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if !matches!(entry.compression(), CompressionMethod::Stored | CompressionMethod::Deflated) {
            return refuse("the archive uses an unsupported compression method");
        }
        drop(entry);
        let mut entry = archive.by_index(i).map_err(|_| "not a valid zip archive".to_owned())?;
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.write(true).create_new(true).open(&target).map_err(|e| e.to_string())?;
        let room = MAX_WRITTEN - written;
        let copied = std::io::copy(&mut (&mut entry).take(room + 1), &mut file).map_err(|_| "the archive is damaged".to_owned())?;
        if copied > room {
            return refuse("the archive unpacks to more than 64 MB");
        }
        written += copied;
        file.flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn check_manifest(dir: &Path) -> Result<()> {
    let path = dir.join("manifest.json");
    let meta = fs::symlink_metadata(&path).map_err(|_| "no manifest.json at the top of the archive".to_owned())?;
    if !meta.is_file() || meta.len() > MAX_MANIFEST {
        return refuse("manifest.json is missing or too large");
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?).map_err(|_| "manifest.json is not valid JSON".to_owned())?;
    match manifest.get("manifest_version").and_then(|v| v.as_u64()) {
        Some(2 | 3) => Ok(()),
        _ => refuse("manifest.json states no supported manifest_version"),
    }
}

/// Files `0444`, directories `0555`, children before their parent.
fn seal(dir: &Path) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if fs::symlink_metadata(&path)?.is_dir() {
            seal(&path)?;
        } else {
            set_mode(&path, 0o444)?;
        }
    }
    set_mode(dir, 0o555)
}

/// Windows keeps only a read-only flag, which it honours on files.
pub(crate) fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    #[cfg(unix)]
    return fs::set_permissions(path, fs::Permissions::from_mode(mode));
    #[cfg(not(unix))]
    {
        let mut permissions = fs::metadata(path)?.permissions();
        permissions.set_readonly(mode & 0o200 == 0);
        fs::set_permissions(path, permissions)
    }
}

/// Deletes a tree whose directories may be read-only.
pub fn remove_tree(path: &Path) -> std::io::Result<()> {
    let Ok(meta) = fs::symlink_metadata(path) else { return Ok(()) };
    if meta.is_dir() {
        set_mode(path, 0o700)?;
        for entry in fs::read_dir(path)? {
            remove_tree(&entry?.path())?;
        }
        fs::remove_dir(path)
    } else {
        // Windows refuses to delete a read-only file.
        #[cfg(not(unix))]
        if meta.is_file() {
            set_mode(path, 0o600)?;
        }
        fs::remove_file(path)
    }
}

pub(crate) fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            walk(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path.strip_prefix(root).map_err(std::io::Error::other)?;
            out.push(rel.to_str().ok_or_else(|| std::io::Error::other("a file name is not UTF-8"))?.to_owned());
        } else {
            return Err(std::io::Error::other("the extension holds a link or special file"));
        }
    }
    Ok(())
}

/// sha256 over `len(path) ‖ path ‖ len(data) ‖ data` for every file, by sorted relative path.
pub fn tree_sha256(dir: &Path) -> std::io::Result<String> {
    let mut paths = Vec::new();
    walk(dir, dir, &mut paths)?;
    paths.sort();
    let mut hash = Sha256::new();
    for rel in paths {
        let data = fs::read(dir.join(&rel))?;
        hash.update((rel.len() as u64).to_be_bytes());
        hash.update(rel.as_bytes());
        hash.update((data.len() as u64).to_be_bytes());
        hash.update(&data);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Deletes temporary directories and every profile, install or version directory under `root`
/// (`<root>/<profile>/<install>/<n>`) that no path in `keep` lies in.
pub fn sweep(root: &Path, keep: &[PathBuf]) {
    fn level(dir: &Path, depth: usize, keep: &[PathBuf]) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let temp = entry.file_name().to_string_lossy().starts_with(TEMP_PREFIX);
            if temp || !keep.iter().any(|k| k.starts_with(&path)) {
                remove_tree(&path).ok();
            } else if depth < 2 {
                level(&path, depth + 1, keep);
            }
        }
    }
    level(root, 0, keep);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            if name.ends_with('/') {
                zip.add_directory(*name, SimpleFileOptions::default()).unwrap();
            } else {
                zip.start_file(*name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).unwrap();
                zip.write_all(data).unwrap();
            }
        }
        zip.finish().unwrap().into_inner()
    }

    const MANIFEST: (&str, &[u8]) = ("manifest.json", br#"{"manifest_version":3,"name":"x","version":"1"}"#);

    fn try_unpack(bytes: &[u8], wrapped: bool) -> (tempfile::TempDir, Result<Option<Crx>>) {
        let root = tempfile::tempdir().unwrap();
        let result = unpack(bytes, &root.path().join("out"), wrapped);
        (root, result)
    }

    fn refused(files: &[(&str, &[u8])]) {
        let (root, result) = try_unpack(&archive(files), false);
        assert!(result.is_err(), "{files:?} was accepted");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0, "a temporary directory was left behind");
    }

    #[test]
    fn unpacks_read_only_and_hashes_the_same_tree_alike() {
        let bytes = archive(&[MANIFEST, ("js/", b""), ("js/bg.js", b"1")]);
        let (root, result) = try_unpack(&bytes, false);
        result.unwrap();
        let out = root.path().join("out");
        #[cfg(unix)]
        assert_eq!(fs::metadata(out.join("js/bg.js")).unwrap().permissions().mode() & 0o777, 0o444);
        #[cfg(unix)]
        assert_eq!(fs::metadata(out.join("js")).unwrap().permissions().mode() & 0o777, 0o555);
        assert!(fs::metadata(out.join("js/bg.js")).unwrap().permissions().readonly());
        let (again, _) = try_unpack(&bytes, false);
        assert_eq!(tree_sha256(&out).unwrap(), tree_sha256(&again.path().join("out")).unwrap());
        remove_tree(&out).unwrap();
        assert!(!out.exists());
    }

    #[test]
    fn refuses_unsafe_names() {
        refused(&[MANIFEST, ("../evil.js", b"")]);
        refused(&[MANIFEST, ("a/../../evil.js", b"")]);
        refused(&[MANIFEST, ("a/./b.js", b"")]);
        refused(&[MANIFEST, ("/abs.js", b"")]);
        refused(&[MANIFEST, ("a//b.js", b"")]);
        refused(&[MANIFEST, ("a\\b.js", b"")]);
        refused(&[MANIFEST, ("C:evil.js", b"")]);
        refused(&[MANIFEST, ("a.js:stream", b"")]);
        refused(&[MANIFEST, ("a\u{1}b.js", b"")]);
        refused(&[MANIFEST, (&"x".repeat(256), b"")]);
        refused(&[MANIFEST, ("d/".repeat(17).trim_end_matches('/'), b"")]);
        for name in ["CON", "nul.js", "a/Com1.txt", "lpt9", "aux.tar.gz", "a./b.js", "b.js.", "c.js "] {
            refused(&[MANIFEST, (name, b"")]);
        }
        for name in ["CONIN$", "conout$.txt", "a/Com\u{b9}.js", "lpt\u{b2}", "COM\u{b3}.tar.gz"] {
            refused(&[MANIFEST, (name, b"")]);
        }
        let (_, ok) = try_unpack(&archive(&[MANIFEST, ("console.js", b""), ("com10.js", b""), ("lpt0.js", b"")]), false);
        ok.unwrap();
    }

    #[test]
    fn refuses_duplicate_and_colliding_names() {
        refused(&[MANIFEST, ("A.js", b""), ("a.js", b"")]);
        refused(&[MANIFEST, ("caf\u{e9}.js", b""), ("cafe\u{301}.js", b"")]);
    }

    #[test]
    fn a_folder_unpacks_like_its_zip_and_leaves_hidden_entries_out() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("manifest.json"), MANIFEST.1).unwrap();
        fs::create_dir_all(folder.path().join("_locales/en")).unwrap();
        fs::write(folder.path().join("_locales/en/messages.json"), b"{}").unwrap();
        fs::create_dir(folder.path().join(".git")).unwrap();
        fs::write(folder.path().join(".DS_Store"), b"x").unwrap();
        let (from_folder, from_zip) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        unpack(&zip_folder(folder.path()).unwrap(), &from_folder.path().join("out"), false).unwrap();
        unpack(&archive(&[MANIFEST, ("_locales/en/messages.json", b"{}")]), &from_zip.path().join("out"), false).unwrap();
        assert_eq!(tree_sha256(&from_folder.path().join("out")).unwrap(), tree_sha256(&from_zip.path().join("out")).unwrap());
        assert!(!from_folder.path().join("out/.git").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_with_a_symlink_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("manifest.json"), MANIFEST.1).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", folder.path().join("link")).unwrap();
        assert_eq!(zip_folder(folder.path()).unwrap_err(), "the folder has a link or another kind of file");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_file_name_with_a_backslash_is_refused_not_rewritten() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("manifest.json"), MANIFEST.1).unwrap();
        fs::write(folder.path().join("a\\b.js"), b"x").unwrap();
        let zip = zip_folder(folder.path()).unwrap();
        let out = tempfile::tempdir().unwrap();
        assert_eq!(unpack(&zip, &out.path().join("out"), false).unwrap_err(), "the archive holds an unsafe file name");
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_in_the_folder_is_refused_without_blocking() {
        let folder = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(folder.path()).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(root.join("pipe")).status().unwrap().success());
        let meta = fs::symlink_metadata(root.join("pipe")).unwrap();
        assert!(read_plain_file(&root.join("pipe"), &meta, 10, &root).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_with_a_hard_linked_file_is_refused() {
        let (folder, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(folder.path().join("manifest.json"), MANIFEST.1).unwrap();
        fs::write(outside.path().join("secret"), b"x").unwrap();
        fs::hard_link(outside.path().join("secret"), folder.path().join("data.js")).unwrap();
        assert_eq!(zip_folder(folder.path()).unwrap_err(), "a file in the folder is a hard link; copy the folder and choose the copy");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_reached_through_a_directory_linked_outside_is_refused() {
        let (folder, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let root = fs::canonicalize(folder.path()).unwrap();
        fs::write(outside.path().join("secret"), b"x").unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("sub")).unwrap();
        let real = fs::symlink_metadata(outside.path().join("secret")).unwrap();
        assert!(read_plain_file(&root.join("sub/secret"), &real, 10, &root).is_err());
    }

    #[test]
    fn a_file_swapped_for_another_or_too_big_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(folder.path()).unwrap();
        let (a, b) = (root.join("a"), root.join("b"));
        fs::write(&a, b"1").unwrap();
        fs::write(&b, b"2").unwrap();
        let before = fs::symlink_metadata(&a).unwrap();
        assert_eq!(read_plain_file(&a, &before, 10, &root).unwrap(), b"1");
        #[cfg(unix)]
        assert_eq!(read_plain_file(&b, &before, 10, &root).unwrap_err(), "the folder changed while it was read");
        assert_eq!(read_plain_file(&a, &before, 0, &root).unwrap_err(), "the folder is larger than 64 MB");
    }

    #[test]
    fn refuses_a_symlink() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(MANIFEST.0, SimpleFileOptions::default()).unwrap();
        zip.write_all(MANIFEST.1).unwrap();
        zip.add_symlink("link", "/etc/passwd", SimpleFileOptions::default()).unwrap();
        let (_root, result) = try_unpack(&zip.finish().unwrap().into_inner(), false);
        assert_eq!(result.unwrap_err(), "the archive holds a link or special file");
    }

    fn patch(bytes: &mut [u8], from: &[u8], to: &[u8], nth: usize) {
        let at = bytes.windows(from.len()).enumerate().filter(|(_, w)| *w == from).nth(nth).unwrap().0;
        bytes[at..at + to.len()].copy_from_slice(to);
    }

    #[test]
    fn refuses_a_name_that_is_not_utf8() {
        let mut bytes = archive(&[MANIFEST, ("bad.js", b"")]);
        patch(&mut bytes, b"bad.js", b"b\xffd.js", 0);
        patch(&mut bytes, b"bad.js", b"b\xffd.js", 0);
        assert_eq!(try_unpack(&bytes, false).1.unwrap_err(), "the archive holds a file name that is not UTF-8");
    }

    #[test]
    fn refuses_local_and_central_headers_that_disagree() {
        let mut bytes = archive(&[MANIFEST, ("one.js", b"")]);
        patch(&mut bytes, b"one.js", b"two.js", 0);
        assert_eq!(try_unpack(&bytes, false).1.unwrap_err(), "the archive's headers disagree");
    }

    #[test]
    fn refuses_an_encrypted_entry() {
        let mut bytes = archive(&[MANIFEST]);
        bytes[6] |= 1;
        let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[central + 8] |= 1;
        assert_eq!(try_unpack(&bytes, false).1.unwrap_err(), "the archive is encrypted");
    }

    #[test]
    fn counts_what_is_written_not_what_headers_claim() {
        let big = vec![0u8; (MAX_WRITTEN as usize) / 2 + 1];
        let bytes = archive(&[MANIFEST, ("a.bin", &big), ("b.bin", &big)]);
        assert!(try_unpack(&bytes, false).1.is_err());
        let mut small = archive(&[MANIFEST, ("a.bin", &[7u8; 4096])]);
        let size = 4096u32.to_le_bytes();
        patch(&mut small, &size, &10u32.to_le_bytes(), 0);
        patch(&mut small, &size, &10u32.to_le_bytes(), 0);
        assert!(try_unpack(&small, false).1.is_err());
    }

    fn crx(header_len: u32, header: &[u8], zip: &[u8]) -> Vec<u8> {
        [b"Cr24".as_slice(), &3u32.to_le_bytes(), &header_len.to_le_bytes(), header, zip].concat()
    }

    fn field(n: u64, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for mut v in [n << 3 | 2, bytes.len() as u64] {
            while v >= 0x80 {
                out.push(v as u8 | 0x80);
                v >>= 7;
            }
            out.push(v as u8);
        }
        [out, bytes.to_vec()].concat()
    }

    fn keypair() -> ring::signature::EcdsaKeyPair {
        use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).unwrap();
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng).unwrap()
    }

    fn spki(key: &ring::signature::EcdsaKeyPair) -> Vec<u8> {
        use ring::signature::KeyPair;
        let prefix = [
            0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03,
            0x42, 0x00,
        ];
        [prefix.as_slice(), key.public_key().as_ref()].concat()
    }

    /// A CRX3 file whose `crx_id` names `keys[0]`, with one ECDSA proof per key, each over `signed_zip`.
    fn signed_crx(keys: &[&ring::signature::EcdsaKeyPair], zip: &[u8], signed_zip: &[u8]) -> Vec<u8> {
        let id = &Sha256::digest(spki(keys[0]))[..16];
        let signed = field(1, id);
        let message = [b"CRX3 SignedData\x00".as_slice(), &(signed.len() as u32).to_le_bytes(), &signed, signed_zip].concat();
        let rng = ring::rand::SystemRandom::new();
        let mut header = Vec::new();
        for key in keys {
            let signature = key.sign(&rng, &message).unwrap();
            header.extend(field(3, &[field(1, &spki(key)), field(2, signature.as_ref())].concat()));
        }
        header.extend(field(10000, &signed));
        crx(header.len() as u32, &header, zip)
    }

    #[test]
    fn a_crx3_file_unpacks_with_the_id_its_own_key_proves() {
        let (key, zip) = (keypair(), archive(&[MANIFEST]));
        let root = tempfile::tempdir().unwrap();
        let crx = unpack(&signed_crx(&[&key], &zip, &zip), &root.path().join("out"), false).unwrap().unwrap();
        let hash = Sha256::digest(spki(&key));
        let expected: String = hash[..16].iter().flat_map(|b| [b >> 4, b & 15]).map(|n| char::from(b'a' + n)).collect();
        assert_eq!(crx, Crx { id: expected, web_store: false });
        assert!(crx.id.len() == 32 && crx.id.bytes().all(|b| (b'a'..=b'p').contains(&b)));
        assert_eq!(try_unpack(&zip, false).1.unwrap(), None, "a plain zip has no CRX header");
    }

    #[test]
    fn a_proof_by_the_pinned_publisher_key_marks_the_web_store() {
        let (developer, publisher, zip) = (keypair(), keypair(), archive(&[MANIFEST]));
        let pinned: [u8; 32] = Sha256::digest(spki(&publisher)).into();
        let both = signed_crx(&[&developer, &publisher], &zip, &zip);
        assert!(crx3(&both, &pinned).unwrap().1.unwrap().web_store);
        assert!(!crx3(&both, &WEB_STORE_KEY_SHA256).unwrap().1.unwrap().web_store);
        assert!(!crx3(&signed_crx(&[&developer], &zip, &zip), &pinned).unwrap().1.unwrap().web_store);
        assert!(crx3(&signed_crx(&[&publisher, &developer], &zip, &zip), &pinned).unwrap().1.unwrap().web_store);
    }

    #[test]
    fn a_crx3_file_with_a_bad_or_missing_proof_is_refused() {
        let (key, other, zip) = (keypair(), keypair(), archive(&[MANIFEST]));
        let changed = archive(&[MANIFEST, ("x.js", b"1")]);
        assert_eq!(try_unpack(&signed_crx(&[&key], &changed, &zip), false).1.unwrap_err(), "the CRX signature is not valid");
        let mut flipped = signed_crx(&[&key], &zip, &zip);
        let last = flipped.len() - 1;
        flipped[last] ^= 1;
        assert!(try_unpack(&flipped, false).1.is_err());
        assert_eq!(try_unpack(&crx(4, &[0; 4], &zip), false).1.unwrap_err(), "the CRX header names no extension id");
        let unsigned = field(10000, &field(1, &[0; 16]));
        assert_eq!(
            try_unpack(&crx(unsigned.len() as u32, &unsigned, &zip), false).1.unwrap_err(),
            "the CRX file is not signed by the key its extension id names"
        );
        let mut foreign = signed_crx(&[&key], &zip, &zip);
        let (own, theirs) = (&Sha256::digest(spki(&key))[..16], &Sha256::digest(spki(&other))[..16]);
        let at = foreign.windows(16).position(|w| w == own).unwrap();
        foreign[at..at + 16].copy_from_slice(theirs);
        assert!(try_unpack(&foreign, false).1.is_err(), "a crx_id no proof's key names is refused");
        let header = [field(2, &[field(1, &spki(&key)), field(2, b"sig")].concat()), field(10000, &field(1, &[0; 16]))].concat();
        assert_eq!(try_unpack(&crx(header.len() as u32, &header, &zip), false).1.unwrap_err(), "the CRX header holds a key of an unsupported kind");
        let many = signed_crx(&[&key; MAX_CRX_PROOFS + 1], &zip, &zip);
        assert_eq!(try_unpack(&many, false).1.unwrap_err(), "the CRX header holds too many proofs");
    }

    #[test]
    fn crx3_headers_are_bounded() {
        let zip = archive(&[MANIFEST]);
        assert!(try_unpack(&crx(1 << 20, &[], &zip), false).1.is_err());
        assert!(try_unpack(&crx(4000, &[0; 10], &[]), false).1.is_err());
        let crx2 = [b"Cr24".as_slice(), &2u32.to_le_bytes(), &0u32.to_le_bytes(), &zip].concat();
        assert!(try_unpack(&crx2, false).1.is_err());
        assert!(protobuf(&[0x80; 11]).is_err() && protobuf(&[0x0a, 5, 1]).is_err() && protobuf(&[0x0b]).is_err());
    }

    #[test]
    fn the_manifest_must_be_at_the_root() {
        refused(&[("sub/manifest.json", MANIFEST.1)]);
        refused(&[("manifest.json", br#"{"manifest_version":1}"#)]);
        let wrapped = archive(&[("repo-1.0/", b""), ("repo-1.0/manifest.json", MANIFEST.1)]);
        assert!(try_unpack(&wrapped, true).1.is_ok());
        assert!(try_unpack(&wrapped, false).1.is_err());
        assert!(try_unpack(&archive(&[MANIFEST, ("repo/x.js", b"")]), true).1.is_err());
        let two = archive(&[("a/manifest.json", MANIFEST.1), ("b/x.js", b"")]);
        assert!(try_unpack(&two, true).1.is_err());
    }

    #[test]
    fn hashes_tell_apart_where_a_path_ends() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::write(a.path().join("ab"), b"c").unwrap();
        fs::write(b.path().join("a"), b"bc").unwrap();
        assert_ne!(tree_sha256(a.path()).unwrap(), tree_sha256(b.path()).unwrap());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("ab", a.path().join("link")).unwrap();
            assert!(tree_sha256(a.path()).is_err());
        }
    }

    #[test]
    fn sweep_removes_orphans_although_read_only() {
        let root = tempfile::tempdir().unwrap();
        let kept = root.path().join("1/aaa/2");
        let bytes = archive(&[MANIFEST]);
        for dir in ["1/aaa/1", "1/aaa/2", "1/bbb/1", "9/ccc/1"] {
            unpack(&bytes, &root.path().join(dir), false).unwrap();
        }
        fs::create_dir_all(root.path().join(format!("1/{TEMP_PREFIX}x"))).unwrap();
        sweep(root.path(), std::slice::from_ref(&kept));
        let mut left: Vec<_> = ["1", "1/aaa", "1/aaa/1", "1/aaa/2", "1/bbb", "9", "1/.tmp-x"].into_iter().filter(|p| root.path().join(p).exists()).collect();
        left.sort();
        assert_eq!(left, ["1", "1/aaa", "1/aaa/2"]);
        assert!(kept.join("manifest.json").exists());
    }
}
