// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The sync folder on iOS: a folder the user picks in Files, kept as a bookmark of its
//! security-scoped URL (threat model S19).

#[cfg(target_os = "ios")]
pub use native::{Dir, pick, picked};

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    text.len().is_multiple_of(2).then_some(())?;
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

/// iCloud Drive lists an item it has not downloaded as `.<name>.icloud`.
pub fn listed_name(name: String) -> String {
    match name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud")) {
        Some(real) => real.to_owned(),
        None => name,
    }
}

/// Whether the folder holds a placeholder for a file `ext_package::zip_folder` would pack, counting
/// the entries it counts; past its limits it refuses the folder itself.
pub fn not_downloaded(dir: &std::path::Path, depth: usize, seen: &mut usize) -> std::io::Result<bool> {
    use browser_core::ext_package::{MAX_DEPTH, MAX_ENTRIES};
    if depth > MAX_DEPTH {
        return Ok(false);
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            if !listed_name(name).starts_with('.') {
                return Ok(true);
            }
            continue;
        }
        *seen += 1;
        if *seen > MAX_ENTRIES {
            return Ok(false);
        }
        if entry.file_type()?.is_dir() && not_downloaded(&entry.path(), depth + 1, seen)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(target_os = "ios")]
mod native {
    use std::cell::{Cell, RefCell};
    use std::io;
    use std::path::PathBuf;
    use std::sync::Mutex;

    use block2::StackBlock;
    use browser_core::sync::{FsDir, MAX_FILE_LEN, SyncDir};
    use objc2::rc::{Allocated, Retained, autoreleasepool};
    use objc2::runtime::{AnyClass, AnyObject, Bool, NSObjectProtocol};
    use objc2::{ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_foundation::{NSArray, NSData, NSError, NSObject, NSString, NSURL};

    use super::{hex, listed_name, unhex};

    #[link(name = "UniformTypeIdentifiers", kind = "framework")]
    unsafe extern "C" {}

    const WRITING_FOR_REPLACING: usize = 1 << 3;

    enum Pick {
        Asking,
        Picked(String),
        Cancelled,
    }

    /// The number of the last folder pick and its state: an answer reaches only the pick with its number.
    static PICK: Mutex<(u64, Pick)> = Mutex::new((0, Pick::Cancelled));

    fn pick_state() -> std::sync::MutexGuard<'static, (u64, Pick)> {
        PICK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    thread_local! {
        /// The open pick's delegate and sheet.
        static PICKER: RefCell<Option<(Retained<Picker>, Retained<AnyObject>)>> = const { RefCell::new(None) };
        /// The open pick's sheet was seen closed once without an answer, which may still follow.
        static CLOSED: Cell<bool> = const { Cell::new(false) };
    }

    define_class!(
        // SAFETY: a plain NSObject that answers UIDocumentPickerDelegate; it has no ivars.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "TarnFolderPicker"]
        struct Picker;

        unsafe impl NSObjectProtocol for Picker {}

        impl Picker {
            #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
            fn picked(&self, _picker: &AnyObject, urls: &NSArray<NSURL>) {
                answer(urls.firstObject().and_then(|url| bookmark(&url)));
            }

            #[unsafe(method(documentPickerWasCancelled:))]
            fn cancelled(&self, _picker: &AnyObject) {
                answer(None);
            }
        }
    );

    fn answer(folder: Option<String>) {
        let mut state = pick_state();
        if matches!(state.1, Pick::Asking) {
            state.1 = folder.map_or(Pick::Cancelled, Pick::Picked);
        }
    }

    /// A bookmark of `url`, which Files granted for this pick only, so Tarn can reach the folder again.
    fn bookmark(url: &NSURL) -> Option<String> {
        // SAFETY: `url` is the security-scoped URL Files just passed to the delegate; access is started
        // and stopped around making its bookmark, and a nil bookmark is checked.
        unsafe {
            let open: Bool = msg_send![url, startAccessingSecurityScopedResource];
            let mut error: *mut NSError = std::ptr::null_mut();
            let data: Option<Retained<NSData>> = msg_send![url, bookmarkDataWithOptions: 0usize, includingResourceValuesForKeys: std::ptr::null::<AnyObject>(), relativeToURL: std::ptr::null::<NSURL>(), error: &mut error];
            if open.as_bool() {
                let _: () = msg_send![url, stopAccessingSecurityScopedResource];
            }
            data.map(|d| hex(&d.to_vec()))
        }
    }

    /// Shows the Files folder picker; the pick's number for `picked`, or 0 when it could not open. A
    /// newer pick cancels an older one, whose sheet the system may have closed without an answer.
    pub fn pick() -> u64 {
        let (Some(mtm), Some(picker_class), Some(types), Some(controller)) =
            (MainThreadMarker::new(), AnyClass::get(c"UIDocumentPickerViewController"), AnyClass::get(c"UTType"), crate::system::top_controller())
        else {
            return 0;
        };
        let request = {
            let mut state = pick_state();
            *state = (state.0 + 1, Pick::Asking);
            state.0
        };
        let delegate: Retained<Picker> = {
            let this = Picker::alloc(mtm).set_ivars(());
            // SAFETY: NSObject's designated initializer on a freshly allocated instance.
            unsafe { msg_send![super(this), init] }
        };
        // SAFETY: main thread (marker); the picker opens folders in place (not copies) for the folder
        // type, its delegate is kept in `PICKER` until the next pick, since UIKit holds it weakly.
        let shown = unsafe {
            let folder: Option<Retained<AnyObject>> = msg_send![types, typeWithIdentifier: &*NSString::from_str("public.folder")];
            folder.and_then(|folder| {
                let kinds = NSArray::from_slice(&[&*folder]);
                let alloc: Allocated<AnyObject> = msg_send![picker_class, alloc];
                let sheet: Option<Retained<AnyObject>> = msg_send![alloc, initForOpeningContentTypes: &*kinds];
                let sheet = sheet?;
                let _: () = msg_send![&*sheet, setDelegate: &*delegate];
                let _: () = msg_send![&*sheet, setAllowsMultipleSelection: false];
                let _: () = msg_send![&*controller, presentViewController: &*sheet, animated: true, completion: std::ptr::null::<AnyObject>()];
                Some(sheet)
            })
        };
        let Some(sheet) = shown else {
            pick_state().1 = Pick::Cancelled;
            return 0;
        };
        PICKER.with_borrow_mut(|p| *p = Some((delegate, sheet)));
        CLOSED.set(false);
        request
    }

    /// `None` while pick `request` is open, then the folder or `Some(None)`; a newer pick cancels it,
    /// and so does a sheet seen closed on two calls without an answer. Call it on the main thread.
    pub fn picked(request: u64) -> Option<Option<String>> {
        let mut state = pick_state();
        if state.0 == request && matches!(state.1, Pick::Asking) && !sheet_open() && CLOSED.replace(true) {
            state.1 = Pick::Cancelled;
        }
        match &*state {
            (number, _) if *number != request => Some(None),
            (_, Pick::Asking) => None,
            (_, Pick::Picked(folder)) => Some(Some(folder.clone())),
            (_, Pick::Cancelled) => Some(None),
        }
    }

    fn sheet_open() -> bool {
        PICKER.with_borrow(|p| {
            p.as_ref().is_some_and(|(_, sheet)| {
                // SAFETY: plain UIKit getters of the sheet this (main) thread presented and keeps.
                unsafe {
                    let presenting: Option<Retained<AnyObject>> = msg_send![&**sheet, presentingViewController];
                    let arriving: Bool = msg_send![&**sheet, isBeingPresented];
                    presenting.is_some() || arriving.as_bool()
                }
            })
        })
    }

    /// The folder a bookmark names, reached only between start and stop of its security scope.
    pub struct Dir(Vec<u8>);

    impl Dir {
        pub fn new(folder: &str) -> io::Result<Self> {
            unhex(folder).filter(|b| !b.is_empty()).map(Dir).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the folder grant is damaged"))
        }

        /// The folder's name, for the pane.
        pub fn name(&self) -> io::Result<String> {
            self.with(|path| Ok(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
        }

        /// The folder packed as a zip by `ext_package::zip_folder`, read within its security scope.
        /// A file iCloud has not downloaded yet is a hidden placeholder the packing would leave out,
        /// so a folder that holds one is refused.
        pub fn packed(&self) -> io::Result<Vec<u8>> {
            self.with(|path| {
                if super::not_downloaded(&path, 0, &mut 0)? {
                    return Err(io::Error::other("Some files in the folder are not downloaded yet. Open it in Files, then try again."));
                }
                browser_core::ext_package::zip_folder(&path).map_err(io::Error::other)
            })
        }

        fn with<R>(&self, f: impl FnOnce(PathBuf) -> io::Result<R>) -> io::Result<R> {
            autoreleasepool(|_| {
                let data = NSData::with_bytes(&self.0);
                let mut stale = Bool::NO;
                let mut error: *mut NSError = std::ptr::null_mut();
                // SAFETY: resolves bookmark data this app made; a nil URL is checked, and access to its
                // scope is stopped once `f` returns, on every path.
                unsafe {
                    let url: Option<Retained<NSURL>> = msg_send![
                        NSURL::class(),
                        URLByResolvingBookmarkData: &*data,
                        options: 0usize,
                        relativeToURL: std::ptr::null::<NSURL>(),
                        bookmarkDataIsStale: &mut stale,
                        error: &mut error
                    ];
                    let url = url.ok_or_else(|| failed(error, "the folder can no longer be found"))?;
                    let path = url.path().map(|p| PathBuf::from(p.to_string())).ok_or_else(|| io::Error::other("the folder has no path"))?;
                    let open: Bool = msg_send![&*url, startAccessingSecurityScopedResource];
                    if !open.as_bool() {
                        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Tarn may no longer use the folder"));
                    }
                    let result = f(path);
                    let _: () = msg_send![&*url, stopAccessingSecurityScopedResource];
                    result
                }
            })
        }
    }

    fn failed(error: *mut NSError, fallback: &str) -> io::Error {
        // SAFETY: `error` is null or the autoreleased NSError the call just set.
        let message = unsafe { error.as_ref() }.map_or_else(|| fallback.to_owned(), |e| e.localizedDescription().to_string());
        io::Error::other(message)
    }

    /// Runs `f` under file coordination of `path`, which brings an item a cloud provider has not
    /// downloaded yet onto the device first, and waits for other writers.
    fn coordinated<R>(path: &std::path::Path, writing: bool, f: impl Fn() -> io::Result<R>) -> io::Result<R> {
        let Some(class) = AnyClass::get(c"NSFileCoordinator") else { return f() };
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let out: Cell<Option<io::Result<R>>> = Cell::new(None);
        let block = StackBlock::new(|_: *mut NSURL| out.set(Some(f())));
        let mut error: *mut NSError = std::ptr::null_mut();
        // SAFETY: a fresh coordinator without a presenter; the accessor runs synchronously on this
        // thread before the call returns, so the borrowed block outlives it.
        unsafe {
            let alloc: Allocated<AnyObject> = msg_send![class, alloc];
            let coordinator: Option<Retained<AnyObject>> = msg_send![alloc, initWithFilePresenter: std::ptr::null::<AnyObject>()];
            let coordinator = coordinator.ok_or_else(|| io::Error::other("file coordination is not available"))?;
            if writing {
                let _: () = msg_send![&*coordinator, coordinateWritingItemAtURL: &*url, options: WRITING_FOR_REPLACING, error: &mut error, byAccessor: &*block];
            } else {
                let _: () = msg_send![&*coordinator, coordinateReadingItemAtURL: &*url, options: 0usize, error: &mut error, byAccessor: &*block];
            }
        }
        out.take().unwrap_or_else(|| Err(failed(error, "the folder's provider did not answer")))
    }

    /// The size a file provider reports for `path`, before the file is downloaded.
    fn size(path: &std::path::Path) -> Option<u64> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let mut value: *mut AnyObject = std::ptr::null_mut();
        let mut error: *mut NSError = std::ptr::null_mut();
        // SAFETY: reads one resource value of a file URL into an autoreleased NSNumber or nil, inside
        // the caller's autorelease pool.
        unsafe {
            let ok: Bool = msg_send![&*url, getResourceValue: &mut value, forKey: &*NSString::from_str("NSURLFileSizeKey"), error: &mut error];
            let number = value.as_ref().filter(|_| ok.as_bool())?;
            let size: u64 = msg_send![number, unsignedLongLongValue];
            Some(size)
        }
    }

    impl SyncDir for Dir {
        fn list(&self) -> io::Result<Vec<String>> {
            self.with(|path| Ok(FsDir(path).list()?.into_iter().map(listed_name).collect()))
        }

        fn read(&self, name: &str) -> io::Result<Vec<u8>> {
            self.with(|path| {
                if size(&path.join(name)).is_some_and(|size| size > MAX_FILE_LEN as u64) {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "the file is too large"));
                }
                coordinated(&path.join(name), false, || FsDir(path.clone()).read(name))
            })
        }

        fn write_atomic(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
            self.with(|path| coordinated(&path.join(name), true, || FsDir(path.clone()).write_atomic(name, bytes)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_round_trip_through_hex_and_odd_text_is_refused() {
        assert_eq!(unhex(&hex(&[0, 1, 0xab, 0xff])), Some(vec![0, 1, 0xab, 0xff]));
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
    }

    #[test]
    fn placeholders_list_under_the_name_they_stand_for() {
        assert_eq!(listed_name(".0123.tarnsync.icloud".into()), "0123.tarnsync");
        assert_eq!(listed_name("0123.tarnsync".into()), "0123.tarnsync");
        assert_eq!(listed_name(".hidden".into()), ".hidden");
    }

    #[test]
    fn a_folder_with_a_file_not_downloaded_is_seen_past_hidden_entries() {
        let dir = std::env::temp_dir().join(format!("tarn-icloud-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("js")).unwrap();
        std::fs::write(dir.join("manifest.json"), "{}").unwrap();
        std::fs::write(dir.join("..eslintrc.icloud"), "").unwrap();
        for n in 0..browser_core::ext_package::MAX_ENTRIES + 5 {
            std::fs::write(dir.join(format!(".h{n}")), "").unwrap();
        }
        let hidden_only = not_downloaded(&dir, 0, &mut 0).unwrap();
        std::fs::write(dir.join("js/.main.js.icloud"), "").unwrap();
        let missing = not_downloaded(&dir, 0, &mut 0).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!hidden_only, "a hidden file is never packed, so its placeholder is not missed");
        assert!(missing);
    }
}
