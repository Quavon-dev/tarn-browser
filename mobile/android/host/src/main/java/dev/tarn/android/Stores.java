// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.Context;
import android.util.Log;
import android.webkit.CookieManager;
import android.webkit.WebStorage;
import android.webkit.WebView;

import androidx.webkit.Profile;
import androidx.webkit.ProfileStore;
import androidx.webkit.WebStorageCompat;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.StandardCopyOption;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Set;
import java.util.regex.Pattern;

final class Stores {
    static final String DEFAULT = "";
    private static final String TAG = "tarn";
    private static final Pattern UUID =
            Pattern.compile("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$");
    private static final String PRIVATE_PREFIX = "private:";
    private static final String PROFILE = "tarn-";
    private static final String EPHEMERAL_PROFILE = "tarn-private-";
    private static final String BURNER_PREFIX = "burner:";
    private static final String BURNER_PROFILE = "tarn-burner-";
    private static final Map<String, Integer> USERS = new HashMap<>();
    private static final Set<String> RELEASED = new java.util.HashSet<>();
    /** Stores emptied since launch whose folder goes at the next one, unless they are used again. */
    private static final Set<String> EMPTIED = new java.util.HashSet<>();

    private Stores() {}

    static String profileName(String store) {
        String session = Host.privateSession;
        if (store == null) return null;
        if (UUID.matcher(store).matches()) {
            if (session != null) return null;
            return multiProfile() ? PROFILE + store : null;
        }
        if (store.startsWith(BURNER_PREFIX)) {
            String id = store.substring(BURNER_PREFIX.length());
            if (!PrivateSpace.valid(id) || session != null || !multiProfile()) return null;
            return BURNER_PROFILE + id;
        }
        if (!store.startsWith(PRIVATE_PREFIX)) return null;
        String id = store.substring(PRIVATE_PREFIX.length());
        if (!PrivateSpace.valid(id)) return null;
        if (session != null) return session.equals(id) ? DEFAULT : null;
        return multiProfile() ? EPHEMERAL_PROFILE + id : null;
    }

    static boolean persistent(String store) {
        return store != null && UUID.matcher(store).matches();
    }

    static boolean multiProfile() {
        return WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE);
    }

    static void attach(WebView view, String name) {
        TarnApp.prepareEngine();
        if (name.isEmpty()) return;
        keep(name);
        ProfileStore.getInstance().getOrCreateProfile(name).getServiceWorkerController()
                .setServiceWorkerClient(TarnApp.SERVICE_WORKERS);
        WebViewCompat.setProfile(view, name);
        USERS.merge(name, 1, Integer::sum);
    }

    static void detach(String name) {
        if (name.isEmpty()) return;
        USERS.computeIfPresent(name, (k, n) -> n > 1 ? n - 1 : null);
        if (!USERS.containsKey(name) && RELEASED.remove(name)) discard(name);
    }

    static void release(Context context, String session) {
        if (session == null || !PrivateSpace.valid(session) || Host.privateSession != null || !multiProfile()) return;
        for (String name : new String[] {EPHEMERAL_PROFILE + session, BURNER_PROFILE + session}) {
            if (USERS.containsKey(name)) {
                RELEASED.add(name);
            } else if (exists(name)) {
                discard(name);
            }
        }
    }

    private static void discard(String name) {
        if (!delete(name)) empty(name);
    }

    static CookieManager cookies(String name) {
        if (name.isEmpty()) return CookieManager.getInstance();
        return exists(name) ? ProfileStore.getInstance().getOrCreateProfile(name).getCookieManager() : null;
    }

    /** {@code getProfile} throws for a profile that does not exist, where it should answer null. */
    private static boolean exists(String name) {
        return ProfileStore.getInstance().getAllProfileNames().contains(name);
    }

    static WebStorage storage(String name) {
        return name.isEmpty() ? WebStorage.getInstance() : ProfileStore.getInstance().getOrCreateProfile(name).getWebStorage();
    }

    /** Whether the store is gone or its deletion is saved for the next launch. */
    static boolean wipe(Context context, String uuid) {
        if (context == null || uuid == null || !UUID.matcher(uuid).matches() || !multiProfile()) return false;
        String name = PROFILE + uuid;
        TarnWebView.dropParked();
        boolean used = USERS.containsKey(name);
        if (!used && delete(name)) return true;
        boolean emptied = empty(name);
        if (used && emptied) return false;
        try {
            Set<String> pending = pending(pendingFile(context));
            pending.add(name);
            savePending(pendingFile(context), pending);
        } catch (IOException e) {
            Log.e(TAG, "pending store wipe not saved", e);
            return false;
        }
        if (emptied) EMPTIED.add(name);
        Hooks.log("store folder deleted at the next launch " + name);
        return true;
    }

    /** WebView deletes no profile it has loaded, so what websites stored goes from it here; false where some of it waits for the next launch. */
    private static boolean empty(String name) {
        if (!exists(name)) return true;
        Profile profile = ProfileStore.getInstance().getOrCreateProfile(name);
        if (WebViewFeature.isFeatureSupported(WebViewFeature.DELETE_BROWSING_DATA)) {
            WebStorageCompat.deleteBrowsingData(profile.getWebStorage(), () -> Hooks.log("store emptied " + name));
            return true;
        }
        profile.getCookieManager().removeAllCookies(null);
        profile.getCookieManager().flush();
        profile.getWebStorage().deleteAllData();
        return false;
    }

    /** An emptied store in use again keeps what it is given from now on. */
    private static void keep(String name) {
        if (!EMPTIED.contains(name)) return;
        try {
            Set<String> pending = pending(pendingFile(Host.app));
            pending.remove(name);
            savePending(pendingFile(Host.app), pending);
            EMPTIED.remove(name);
        } catch (IOException e) {
            Log.e(TAG, "store in use again stays listed for deletion", e);
        }
    }

    static int importCookies(String store, String[] urls, String[] values) {
        String name = profileName(store);
        if (name == null || urls.length != values.length) return 0;
        if (!name.isEmpty()) {
            keep(name);
            ProfileStore.getInstance().getOrCreateProfile(name);
        }
        CookieManager manager = cookies(name);
        if (manager == null) return 0;
        for (int i = 0; i < urls.length; i++) manager.setCookie(urls[i], values[i]);
        manager.flush();
        return urls.length;
    }

    static void cleanUpAtLaunch(Context context) {
        if (!multiProfile()) return;
        Set<String> left = new LinkedHashSet<>();
        for (String name : ProfileStore.getInstance().getAllProfileNames()) {
            boolean throwaway = name.startsWith(EPHEMERAL_PROFILE) || name.startsWith(BURNER_PROFILE);
            if (throwaway && !delete(name)) left.add(name);
        }
        try {
            for (String name : pending(pendingFile(context))) {
                if (!delete(name)) left.add(name);
            }
            savePending(pendingFile(context), left);
        } catch (IOException e) {
            Log.e(TAG, "pending store wipes stay as saved", e);
        }
    }

    private static boolean delete(String name) {
        try {
            boolean deleted = ProfileStore.getInstance().deleteProfile(name);
            Hooks.log("profile " + name + " deleted=" + deleted);
            return true;
        } catch (IllegalStateException e) {
            Log.w(TAG, "profile in use, not deleted");
            return false;
        }
    }

    private static File pendingFile(Context context) {
        return new File(context.getNoBackupFilesDir(), "wipe-pending");
    }

    static Set<String> pending(File file) throws IOException {
        Set<String> names = new LinkedHashSet<>();
        try {
            for (String line : Files.readAllLines(file.toPath(), StandardCharsets.UTF_8)) {
                if (line.startsWith(PROFILE)) names.add(line);
            }
        } catch (NoSuchFileException none) {
            return names;
        }
        return names;
    }

    /** Replaces the list in one step, so a failure or a crash leaves the one before. */
    static void savePending(File file, Set<String> names) throws IOException {
        if (names.isEmpty()) {
            Files.deleteIfExists(file.toPath());
            return;
        }
        File next = new File(file.getPath() + ".new");
        try (FileOutputStream out = new FileOutputStream(next)) {
            out.write(String.join("\n", names).getBytes(StandardCharsets.UTF_8));
            out.getFD().sync();
        }
        Files.move(next.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE);
    }
}
