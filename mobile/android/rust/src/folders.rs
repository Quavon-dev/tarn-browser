// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sync folder on Android: a Storage Access Framework tree the user picks, kept with a
//! persisted grant and reached through `DocumentsContract` in the Java host (`Folders.java`).

use std::io;

use browser_core::ext_package;
use browser_core::sync::{MAX_FILE_LEN, SyncDir};
use jni::JNIEnv;
use jni::objects::{JByteArray, JObject, JObjectArray, JString, JValueOwned};

use crate::host::throwing;

fn text<'local>(env: &mut JNIEnv<'local>, value: &str) -> jni::errors::Result<JValueOwned<'local>> {
    Ok(JValueOwned::Object(env.new_string(value)?.into()))
}

fn optional_string(env: &mut JNIEnv, value: JValueOwned) -> jni::errors::Result<Option<String>> {
    let object = value.l()?;
    if object.is_null() {
        return Ok(None);
    }
    Ok(Some(env.get_string(&JString::from(object))?.into()))
}

/// Opens the folder picker; the pick's number for `picked`, or 0 when it could not open.
pub fn pick() -> u64 {
    throwing("folderPick", "()I", |_| Ok(Vec::new()), |_, v| v.i()).ok().and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
}

/// `None` while pick `request` is open, then the folder or `Some(None)`; a newer pick cancels it.
pub fn picked(request: u64) -> Option<Option<String>> {
    let Ok(request) = i32::try_from(request) else { return Some(None) };
    match throwing("folderPicked", "(I)Ljava/lang/String;", |_| Ok(vec![JValueOwned::Int(request)]), optional_string) {
        Ok(None) => None,
        Ok(Some(tree)) => Some(Some(tree).filter(|t| !t.is_empty())),
        Err(_) => Some(None),
    }
}

/// Gives up the lasting grant to a folder sync no longer uses.
pub fn release(folder: &str) {
    throwing("folderRelease", "(Ljava/lang/String;)V", |env| Ok(vec![text(env, folder)?]), |_, _| Ok(())).ok();
}

pub struct Dir(String);

impl Dir {
    pub fn new(folder: &str) -> io::Result<Self> {
        if !folder.starts_with("content://") {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "the folder grant is damaged"));
        }
        Ok(Dir(folder.to_owned()))
    }

    /// The folder's name, for the pane.
    pub fn name(&self) -> io::Result<String> {
        throwing("folderName", "(Ljava/lang/String;)Ljava/lang/String;", |env| Ok(vec![text(env, &self.0)?]), optional_string)
            .map(Option::unwrap_or_default)
            .map_err(io::Error::other)
    }

    /// The folder packed as a zip by `ext_package::zip_folder`, from a copy made within its limits.
    pub fn packed(&self) -> io::Result<Vec<u8>> {
        let copy = std::env::temp_dir().join(format!("tarn-folder-{}", uuid::Uuid::new_v4().simple()));
        let to = copy.to_string_lossy().into_owned();
        let entries = i32::try_from(ext_package::MAX_ENTRIES).unwrap_or(i32::MAX);
        let depth = i32::try_from(ext_package::MAX_DEPTH).unwrap_or(i32::MAX);
        let bytes = i64::try_from(ext_package::MAX_WRITTEN).unwrap_or(i64::MAX);
        let limits = [JValueOwned::Int(entries), JValueOwned::Int(depth), JValueOwned::Long(bytes)];
        let packed = throwing(
            "folderCopy",
            "(Ljava/lang/String;Ljava/lang/String;IIJ)V",
            |env| Ok([text(env, &self.0)?, text(env, &to)?].into_iter().chain(limits).collect()),
            |_, _| Ok(()),
        )
        .map_err(io::Error::other)
        .and_then(|()| ext_package::zip_folder(&copy).map_err(io::Error::other));
        std::fs::remove_dir_all(&copy).ok();
        packed
    }
}

impl SyncDir for Dir {
    fn list(&self) -> io::Result<Vec<String>> {
        throwing(
            "folderList",
            "(Ljava/lang/String;)[Ljava/lang/String;",
            |env| Ok(vec![text(env, &self.0)?]),
            |env, value| {
                let array = JObjectArray::from(value.l()?);
                let mut names = Vec::new();
                for i in 0..env.get_array_length(&array)? {
                    let item = JString::from(env.get_object_array_element(&array, i)?);
                    let item = env.auto_local(item);
                    if !item.is_null() {
                        names.push(env.get_string(&item)?.into());
                    }
                }
                Ok(names)
            },
        )
        .map_err(io::Error::other)
    }

    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let max = i32::try_from(MAX_FILE_LEN).map_err(io::Error::other)?;
        throwing(
            "folderRead",
            "(Ljava/lang/String;Ljava/lang/String;I)[B",
            |env| Ok(vec![text(env, &self.0)?, text(env, name)?, JValueOwned::Int(max)]),
            |env, value| env.convert_byte_array(JByteArray::from(value.l()?)),
        )
        .map_err(io::Error::other)
    }

    fn write_atomic(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        throwing(
            "folderWrite",
            "(Ljava/lang/String;Ljava/lang/String;[B)V",
            |env| Ok(vec![text(env, &self.0)?, text(env, name)?, JValueOwned::Object(JObject::from(env.byte_array_from_slice(bytes)?))]),
            |_, _| Ok(()),
        )
        .map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_content_trees_are_folders_and_without_a_host_nothing_is_reached() {
        assert!(Dir::new("/sdcard/Tarn").is_err());
        assert!(Dir::new("file:///sdcard/Tarn").is_err());
        let dir = Dir::new("content://com.android.externalstorage.documents/tree/primary%3ATarn").unwrap();
        assert!(dir.list().is_err());
        assert!(dir.read("a.tarnsync").is_err());
        assert!(dir.write_atomic("a.tarnsync", b"x").is_err());
        assert_eq!(pick(), 0);
        assert_eq!(picked(1), Some(None));
    }
}
