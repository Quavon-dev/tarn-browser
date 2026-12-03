// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.UriPermission;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;

import java.io.ByteArrayOutputStream;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;

/** The sync folder: a Storage Access Framework tree the user picks, kept with a persisted grant. */
final class Folders {
    /** Request code of the folder picker; clear of the owner check's range. */
    static final int PICK = 0x2000;
    private static final int GRANT = Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
    private static final String MIME = "application/octet-stream";
    private static final int ASKING = 0;
    private static final int DONE = 1;
    private static int request;
    private static int state = DONE;
    private static String picked = "";

    private Folders() {}

    /** Opens the folder picker and returns the pick's number (above 0), or 0 while another is open. */
    static synchronized int pick() {
        if (Host.activity == null || state == ASKING) return 0;
        int number = ++request;
        state = ASKING;
        picked = "";
        Host.MAIN.post(() -> {
            Activity shown = Host.activity;
            try {
                if (shown == null) {
                    answered(null);
                } else {
                    shown.startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(GRANT | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION), PICK);
                }
            } catch (ActivityNotFoundException | SecurityException e) {
                answered(null);
            }
        });
        return number;
    }

    /** The picker closed: a tree the user picked is kept with a persisted grant to read and write. */
    static synchronized void answered(Intent data) {
        if (state != ASKING) return;
        Uri tree = data == null ? null : data.getData();
        if (tree != null && (data.getFlags() & GRANT) == GRANT) {
            try {
                Host.app.getContentResolver().takePersistableUriPermission(tree, GRANT);
                picked = tree.toString();
            } catch (SecurityException e) {
                picked = "";
            }
        }
        state = DONE;
    }

    /** Null while pick {@code number} is open, then the tree, or "" when none was picked; a newer pick cancels it. */
    static synchronized String picked(int number) {
        if (number != request) return "";
        return state == ASKING ? null : picked;
    }

    static void release(String tree) {
        try {
            Host.app.getContentResolver().releasePersistableUriPermission(Uri.parse(tree), GRANT);
        } catch (SecurityException e) {
            // Nothing was held for it.
        }
    }

    /** A tree this app still holds a persisted grant to read and write, so no other URI is reached. */
    private static Uri tree(String tree) throws IOException {
        Uri uri = Uri.parse(tree);
        for (UriPermission held : Host.app.getContentResolver().getPersistedUriPermissions()) {
            if (held.getUri().equals(uri) && held.isReadPermission() && held.isWritePermission()) return uri;
        }
        throw new IOException("Tarn may no longer use the folder. Choose it again.");
    }

    private static Uri root(Uri tree) {
        return DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree));
    }

    static String name(String tree) throws IOException {
        Uri uri = tree(tree);
        try (Cursor row = query(root(uri))) {
            if (row != null && row.moveToFirst()) return row.getString(1);
        } catch (RuntimeException e) {
            throw new IOException(e.getMessage(), e);
        }
        return "";
    }

    private static Cursor query(Uri uri) {
        return Host.app.getContentResolver().query(uri, new String[] {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS, Document.COLUMN_SIZE}, null, null, null);
    }

    /** The files in the tree's top folder, as (document id, name, flags, size or "" when unknown). */
    private static List<String[]> children(Uri tree) throws IOException {
        List<String[]> files = new ArrayList<>();
        try (Cursor rows = query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree)))) {
            if (rows == null) throw new IOException("The folder's provider did not answer.");
            while (rows.moveToNext()) {
                if (Document.MIME_TYPE_DIR.equals(rows.getString(2))) continue;
                files.add(new String[] {rows.getString(0), rows.getString(1), String.valueOf(rows.getInt(3)), rows.isNull(4) ? "" : String.valueOf(rows.getLong(4))});
            }
        } catch (RuntimeException e) {
            throw new IOException(e.getMessage(), e);
        }
        return files;
    }

    private static String[] find(Uri tree, String name) throws IOException {
        for (String[] file : children(tree)) {
            if (name.equals(file[1])) return file;
        }
        return null;
    }

    static String[] list(String tree) throws IOException {
        List<String[]> files = children(tree(tree));
        String[] names = new String[files.size()];
        for (int i = 0; i < names.length; i++) names[i] = files.get(i)[1];
        return names;
    }

    /** The file's bytes, at most {@code max} + 1 of them, so an oversized file is seen as one. */
    static byte[] read(String tree, String name, int max) throws IOException {
        Uri uri = tree(tree);
        String[] file = find(uri, name);
        if (file == null) throw new FileNotFoundException(name);
        if (!file[3].isEmpty() && Long.parseLong(file[3]) > max) throw new IOException("The file is too large.");
        try (InputStream in = Host.app.getContentResolver().openInputStream(DocumentsContract.buildDocumentUriUsingTree(uri, file[0]))) {
            if (in == null) throw new IOException("The folder's provider did not answer.");
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            byte[] chunk = new byte[64 * 1024];
            int n;
            while (bytes.size() <= max && (n = in.read(chunk, 0, Math.min(chunk.length, max + 1 - bytes.size()))) > 0) bytes.write(chunk, 0, n);
            return bytes.toByteArray();
        } catch (RuntimeException e) {
            throw new IOException(e.getMessage(), e);
        }
    }

    /**
     * Writes a temporary document, then deletes the old file and renames the temporary one in its
     * place, so a reader finds the whole old file, the whole new one or none. A provider that cannot
     * rename gets the file overwritten in place, which a reader may see half-written: it fails to
     * decrypt, is counted as left out, and is read whole in a later round.
     */
    static void write(String tree, String name, byte[] bytes) throws IOException {
        Uri uri = tree(tree);
        ContentResolver resolver = Host.app.getContentResolver();
        try {
            Uri dir = root(uri);
            String temporary = "." + name + ".tmp";
            String[] stale = find(uri, temporary);
            if (stale != null) DocumentsContract.deleteDocument(resolver, DocumentsContract.buildDocumentUriUsingTree(uri, stale[0]));
            Uri written = create(resolver, dir, temporary);
            put(resolver, written, bytes);
            String[] file = find(uri, temporary);
            boolean renames = file != null && (Integer.parseInt(file[2]) & Document.FLAG_SUPPORTS_RENAME) != 0;
            String[] old = find(uri, name);
            if (!renames) {
                DocumentsContract.deleteDocument(resolver, written);
                put(resolver, old != null ? DocumentsContract.buildDocumentUriUsingTree(uri, old[0]) : create(resolver, dir, name), bytes);
                return;
            }
            if (old != null) DocumentsContract.deleteDocument(resolver, DocumentsContract.buildDocumentUriUsingTree(uri, old[0]));
            DocumentsContract.renameDocument(resolver, written, name);
            if (find(uri, name) == null) throw new IOException("The folder's provider did not keep the file's name.");
        } catch (RuntimeException e) {
            throw new IOException(e.getMessage(), e);
        }
    }

    private static Uri create(ContentResolver resolver, Uri dir, String name) throws IOException {
        Uri created = DocumentsContract.createDocument(resolver, dir, MIME, name);
        if (created == null) throw new IOException("The folder's provider could not create a file.");
        try (Cursor row = query(created)) {
            if (row != null && row.moveToFirst() && name.equals(row.getString(1))) return created;
        }
        DocumentsContract.deleteDocument(resolver, created);
        throw new IOException("The folder's provider did not keep the file's name.");
    }

    private static void put(ContentResolver resolver, Uri document, byte[] bytes) throws IOException {
        try (OutputStream out = resolver.openOutputStream(document, "wt")) {
            if (out == null) throw new IOException("The folder's provider did not answer.");
            out.write(bytes);
        }
    }
}
