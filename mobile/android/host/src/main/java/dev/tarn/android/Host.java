// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.KeyguardManager;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricPrompt;
import android.content.ClipData;
import android.content.ComponentCallbacks2;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.TypedArray;
import android.graphics.Color;
import android.graphics.drawable.ColorDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.speech.tts.TextToSpeech;
import android.speech.tts.UtteranceProgressListener;
import android.speech.tts.Voice;
import android.view.Window;
import android.view.WindowManager;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;

import androidx.core.content.FileProvider;
import androidx.webkit.Profile;
import androidx.webkit.ProfileStore;
import androidx.webkit.WebViewFeature;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.security.GeneralSecurityException;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

final class Host {
    static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final long IMPORT_WAIT_S = 5;
    private static final String CARD_DIR = "card";
    static volatile Context app;
    static volatile String privateSession;
    static PrivateActivity privateActivity;
    static Activity activity;
    private static TextToSpeech speech;
    private static String pendingSpeech;
    private static String spokenText;
    private static String pausedText;
    private static int spokenRound;
    private static int spokenAt;
    private static int spokenLast;
    /** Runs on the main thread once a text was read to its end. */
    static Runnable spoken;
    static final int SPEECH_PENDING = 0;
    private static final int SPEECH_STARTED = 1;
    static final int SPEECH_FAILED = 2;
    private static volatile int speechState = SPEECH_STARTED;
    /** Request codes of the confirm-credential screen: this bit plus the low bits of its check's number. */
    static final int CONFIRM_OWNER = 0x1000;
    private static final int CHECK_BITS = 0x0fff;
    private static final int OWNER_ASKING = 0;
    private static final int OWNER_CONFIRMED = 1;
    private static final int OWNER_REFUSED = 2;
    private static int ownerState = OWNER_REFUSED;
    private static int ownerRequest;
    private static int ownerScreen;
    private static CancellationSignal ownerPrompt;

    private static final AtomicInteger trim = new AtomicInteger();

    private static volatile String pendingIcon;
    private static volatile boolean seeThrough;

    private static final int MAX_LINKS = 16;
    private static final java.util.ArrayDeque<String> LINKS = new java.util.ArrayDeque<>();

    private Host() {}

    /** A web link another app handed Tarn; the shell takes it once it is active ({@code takeLink}). */
    static synchronized void linkOpened(String url) {
        if (LINKS.size() == MAX_LINKS) LINKS.removeFirst();
        LINKS.addLast(url);
    }

    static int translates() {
        return Translation.available() ? 1 : 0;
    }

    static String preferredLanguages() {
        return Translation.preferredLanguages();
    }

    static String languageName(String code) {
        return Translation.languageName(code);
    }

    static String startTranslation(String texts, String source, String target) {
        return Translation.start(texts, source, target);
    }

    static String translation(String request) {
        return Translation.answer(request);
    }

    static int calendarAccess() {
        return Calendars.access();
    }

    static int askCalendar() {
        return Calendars.ask();
    }

    static int calendarAnswer() {
        return Calendars.answer();
    }

    static int calendarOffset(String seconds) {
        return Calendars.utcOffset(seconds);
    }

    static String calendarEvents(String from, String to) {
        return Calendars.events(from, to);
    }

    /** 1 on a tablet, where a link from another app may open in a mini window ({@link MiniActivity}). */
    static int miniWindows() {
        return app != null && app.getResources().getConfiguration().smallestScreenWidthDp >= 600 ? 1 : 0;
    }

    /** Starts a renderer for the store's profile ahead of its first page, as WebKit keeps a page process ready. */
    @Profile.ExperimentalWarmUpRendererProcess
    static void warmUp(String store) {
        TarnApp.withEngine(() -> {
            String name = Stores.profileName(store);
            if (name == null || name.isEmpty() || !WebViewFeature.isFeatureSupported(WebViewFeature.WARM_UP_RENDERER_PROCESS)) return;
            ProfileStore.getInstance().getOrCreateProfile(name).warmUpRendererProcess();
        });
    }

    /** Lets the wallpaper show behind the chrome while the Glass design's See-through window is on. */
    static void setSeeThrough(String on) {
        seeThrough = !on.isEmpty();
        Activity shown = activity;
        if (shown != null) shown.runOnUiThread(() -> showWallpaper(shown));
    }

    static void showWallpaper(Activity activity) {
        Window window = activity.getWindow();
        if (seeThrough == ((window.getAttributes().flags & WindowManager.LayoutParams.FLAG_SHOW_WALLPAPER) != 0)) return;
        if (seeThrough) {
            window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WALLPAPER);
            window.setBackgroundDrawable(new ColorDrawable(0));
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_SHOW_WALLPAPER);
            TypedArray theme = activity.getTheme().obtainStyledAttributes(new int[] {android.R.attr.windowBackground});
            window.setBackgroundDrawable(theme.getDrawable(0));
            theme.recycle();
        }
    }

    /**
     * Remembers the launcher icon to show; it changes once the user leaves Tarn ({@link #applyAppIcon}
     * from {@code onUserLeaveHint}, not on a picker or prompt Tarn opens), because some launchers
     * close a task whose entry is disabled.
     */
    static void setAppIcon(String icon) {
        pendingIcon = icon;
    }

    /**
     * Shows the launcher entry with the original icon when the pending choice is "original", else the
     * one with Tarn's own; the new entry is enabled before the old one goes, so one always remains.
     */
    static void applyAppIcon() {
        String icon = pendingIcon;
        Context context = app;
        if (icon == null || context == null) return;
        pendingIcon = null;
        PackageManager packages = context.getPackageManager();
        ComponentName tarn = new ComponentName(context, "dev.tarn.android.MainActivity");
        ComponentName original = new ComponentName(context, "dev.tarn.android.LauncherOriginal");
        if ("original".equals(icon)) {
            setComponent(packages, original, PackageManager.COMPONENT_ENABLED_STATE_ENABLED);
            setComponent(packages, tarn, PackageManager.COMPONENT_ENABLED_STATE_DISABLED);
        } else {
            setComponent(packages, tarn, PackageManager.COMPONENT_ENABLED_STATE_DEFAULT);
            setComponent(packages, original, PackageManager.COMPONENT_ENABLED_STATE_DEFAULT);
        }
    }

    private static void setComponent(PackageManager packages, ComponentName component, int state) {
        if (packages.getComponentEnabledSetting(component) != state) {
            packages.setComponentEnabledSetting(component, state, PackageManager.DONT_KILL_APP);
        }
    }

    /** Called by the shell on its own thread: the oldest link waiting, or null. */
    static synchronized String takeLink() {
        return LINKS.pollFirst();
    }

    /**
     * Records the system's memory pressure for the shell: 1 is a warning, 2 critical. Leaving the
     * screen (UI_HIDDEN, BACKGROUND) is not pressure; since API 34 nothing else is delivered, so
     * deviceState also asks whether the system counts memory as low.
     */
    static void trimmed(int level) {
        int pressure = level >= ComponentCallbacks2.TRIM_MEMORY_COMPLETE ? 2
                : level >= ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN ? 0
                : level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_CRITICAL ? 2
                : level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_MODERATE ? 1 : 0;
        trim.accumulateAndGet(pressure, Math::max);
    }

    /** The pressure reported since the last call in the low two bits, and 4 while Battery Saver is on. */
    static int deviceState() {
        PowerManager power = (PowerManager) app.getSystemService(Context.POWER_SERVICE);
        ActivityManager activities = (ActivityManager) app.getSystemService(Context.ACTIVITY_SERVICE);
        ActivityManager.MemoryInfo memory = new ActivityManager.MemoryInfo();
        if (activities != null) activities.getMemoryInfo(memory);
        int pressure = Math.max(trim.getAndSet(0), memory.lowMemory ? 2 : 0);
        return pressure | (power != null && power.isPowerSaveMode() ? 4 : 0);
    }

    static boolean worldsSupported() {
        return Extensions.worldsSupported();
    }

    /** Runs after the pages that leave the store have been rebuilt, which the same command posts. */
    static void wipeStore(String uuid) {
        MAIN.post(() -> MAIN.post(() -> Stores.wipe(app, uuid)));
    }

    /** As {@link #wipeStore}, on the main thread, with the answer. */
    static boolean deleteStore(String uuid) {
        return Stores.wipe(app, uuid);
    }

    static int importCookies(String store, String[] urls, String[] cookies) {
        if (Looper.myLooper() == Looper.getMainLooper()) return Stores.importCookies(store, urls, cookies);
        AtomicInteger written = new AtomicInteger();
        AtomicBoolean abandoned = new AtomicBoolean();
        CountDownLatch done = new CountDownLatch(1);
        MAIN.post(() -> {
            if (!abandoned.get()) written.set(Stores.importCookies(store, urls, cookies));
            done.countDown();
        });
        try {
            if (done.await(IMPORT_WAIT_S, TimeUnit.SECONDS)) return written.get();
            abandoned.set(true);
            return done.getCount() == 0 ? written.get() : 0;
        } catch (InterruptedException e) {
            abandoned.set(true);
            Thread.currentThread().interrupt();
            return 0;
        }
    }

    static boolean share(String url) {
        if (activity == null) return false;
        MAIN.post(() -> {
            if (activity == null) return;
            Intent send = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url);
            activity.startActivity(Intent.createChooser(send, null));
        });
        return true;
    }

    static boolean shareFile(String path) {
        if (activity == null || app == null) return false;
        File source = new File(path);
        File parent = source.getParentFile();
        if (parent == null) return false;
        // A saved download can be large and is offered from where it is; the provider serves that folder.
        boolean saved = source.toPath().normalize().startsWith(new File(app.getFilesDir(), "Downloads").toPath());
        File card = saved ? source : new File(new File(new File(app.getCacheDir(), CARD_DIR), parent.getName()), source.getName());
        Uri uri;
        try {
            if (!saved) {
                Files.createDirectories(card.getParentFile().toPath());
                Files.copy(Paths.get(path), card.toPath(), StandardCopyOption.REPLACE_EXISTING);
            }
            uri = FileProvider.getUriForFile(app, app.getPackageName() + "." + CARD_DIR, card);
        } catch (IOException | RuntimeException e) {
            return false;
        }
        MAIN.post(() -> {
            if (activity == null) return;
            Intent send = new Intent(Intent.ACTION_SEND)
                    .setType(app.getContentResolver().getType(uri))
                    .putExtra(Intent.EXTRA_STREAM, uri)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            send.setClipData(ClipData.newRawUri(null, uri));
            activity.startActivity(Intent.createChooser(send, null));
        });
        return true;
    }

    static void speak(String text) {
        speechState = SPEECH_PENDING;
        MAIN.post(() -> {
            if (app == null) {
                speechState = SPEECH_FAILED;
                return;
            }
            if (speech == null || pendingSpeech != null) {
                boolean starting = speech != null;
                pendingSpeech = text;
                if (starting) return;
                speech = new TextToSpeech(app, status -> {
                    String waiting = pendingSpeech;
                    pendingSpeech = null;
                    if (status != TextToSpeech.SUCCESS) {
                        speech = null;
                        speechState = SPEECH_FAILED;
                    } else {
                        speech.setOnUtteranceProgressListener(new Progress());
                        if (waiting != null) say(waiting);
                    }
                });
                return;
            }
            say(text);
        });
    }

    private static void say(String text) {
        speech.stop();
        spokenText = text;
        pausedText = null;
        spokenAt = 0;
        spokenRound++;
        Bundle params = new Bundle();
        params.putString(TextToSpeech.Engine.KEY_FEATURE_NETWORK_SYNTHESIS, "false");
        params.putString(TextToSpeech.Engine.KEY_FEATURE_EMBEDDED_SYNTHESIS, "true");
        Voice local = speech.getVoices() == null ? null : speech.getVoices().stream()
                .filter(v -> !v.isNetworkConnectionRequired() && !v.getFeatures().contains(TextToSpeech.Engine.KEY_FEATURE_NETWORK_SYNTHESIS))
                .filter(v -> speech.getVoice() == null || v.getLocale().equals(speech.getVoice().getLocale()))
                .findFirst().orElse(null);
        if (local == null) {
            speechState = SPEECH_FAILED;
            return;
        }
        speechState = SPEECH_STARTED;
        speech.setVoice(local);
        int max = TextToSpeech.getMaxSpeechInputLength();
        for (int at = 0; at < text.length(); ) {
            int end = Math.min(text.length(), at + max);
            if (end < text.length() && Character.isHighSurrogate(text.charAt(end - 1))) end--;
            spokenLast = at;
            speech.speak(text.substring(at, end), at == 0 ? TextToSpeech.QUEUE_FLUSH : TextToSpeech.QUEUE_ADD, params, "tarn-" + spokenRound + "-" + at);
            at = end;
        }
    }

    static int speechState() {
        return speechState;
    }

    static void stopSpeaking(String ignored) {
        MAIN.post(() -> {
            pendingSpeech = null;
            spokenText = null;
            pausedText = null;
            if (speech != null) speech.stop();
        });
    }

    /** TextToSpeech cannot pause: stop, and keep the text from the word it was speaking. */
    static void pauseSpeaking(String ignored) {
        MAIN.post(() -> {
            if (speech == null || spokenText == null || pausedText != null) return;
            pausedText = spokenText.substring(Math.min(spokenAt, spokenText.length()));
            speech.stop();
        });
    }

    static void resumeSpeaking(String ignored) {
        MAIN.post(() -> {
            if (speech == null || pausedText == null) return;
            say(pausedText);
        });
    }

    private static final class Progress extends UtteranceProgressListener {
        @Override
        public void onStart(String id) {}

        @Override
        public void onDone(String id) {
            MAIN.post(() -> {
                if (id.equals("tarn-" + spokenRound + "-" + spokenLast) && pausedText == null && spoken != null) spoken.run();
            });
        }

        @Override
        public void onError(String id) {}

        @Override
        public void onRangeStart(String id, int start, int end, int frame) {
            String[] parts = id.split("-");
            if (parts.length != 3) return;
            MAIN.post(() -> {
                if (Integer.parseInt(parts[1]) == spokenRound) spokenAt = Integer.parseInt(parts[2]) + start;
            });
        }
    }

    /** Starts owner check number n (above 0) and returns it, or 0 while another runs. */
    static synchronized int confirmOwner(String reason) {
        if (activity == null || ownerState == OWNER_ASKING) return 0;
        int request = ++ownerRequest;
        ownerState = OWNER_ASKING;
        MAIN.post(() -> askOwner(reason, request));
        return request;
    }

    @SuppressWarnings("deprecation")
    private static void askOwner(String reason, int request) {
        Activity shown = activity;
        String title = "Confirm it is you";
        String description = "Tarn is trying to " + reason + ".";
        try {
            if (shown == null) {
                ownerAnswered(request, false);
            } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                BiometricPrompt.CryptoObject crypto = new BiometricPrompt.CryptoObject(ownerCipher());
                CancellationSignal cancel = new CancellationSignal();
                ownerPrompt = cancel;
                new BiometricPrompt.Builder(shown).setTitle(title).setDescription(description)
                        .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG | BiometricManager.Authenticators.DEVICE_CREDENTIAL)
                        .build()
                        .authenticate(crypto, cancel, shown.getMainExecutor(), new BiometricPrompt.AuthenticationCallback() {
                            @Override
                            public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult result) {
                                ownerAnswered(request, keyUnlocked(result.getCryptoObject()));
                            }

                            @Override
                            public void onAuthenticationError(int code, CharSequence message) {
                                ownerAnswered(request, false);
                            }
                        });
            } else {
                KeyguardManager keyguard = shown.getSystemService(KeyguardManager.class);
                Intent ask = keyguard == null ? null : keyguard.createConfirmDeviceCredentialIntent(title, description);
                if (ask == null) {
                    ownerAnswered(request, false);
                } else {
                    ownerScreen = request;
                    shown.startActivityForResult(ask, CONFIRM_OWNER | (request & CHECK_BITS));
                }
            }
        } catch (RuntimeException | GeneralSecurityException e) {
            ownerAnswered(request, false);
        }
    }

    /** A fresh Keystore key that encrypts only right after the owner confirmed, so a success the system did not send cannot use it. */
    private static Cipher ownerCipher() throws GeneralSecurityException {
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder("tarn-owner-check", KeyProperties.PURPOSE_ENCRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setUserAuthenticationRequired(true)
                .setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG | KeyProperties.AUTH_DEVICE_CREDENTIAL)
                .build());
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.ENCRYPT_MODE, generator.generateKey());
        return cipher;
    }

    private static boolean keyUnlocked(BiometricPrompt.CryptoObject crypto) {
        try {
            return crypto != null && crypto.getCipher() != null && crypto.getCipher().doFinal(new byte[16]).length > 0;
        } catch (GeneralSecurityException | RuntimeException e) {
            return false;
        }
    }

    static synchronized void ownerAnswered(int request, boolean confirmed) {
        if (request == ownerRequest && ownerState == OWNER_ASKING) ownerState = confirmed ? OWNER_CONFIRMED : OWNER_REFUSED;
    }

    /**
     * The confirm-credential screen answered. Its request code names the check that opened it, so a
     * screen left over from a destroyed activity cannot answer a newer check.
     */
    static synchronized void ownerScreenAnswered(int requestCode, boolean confirmed) {
        if (ownerScreen == 0 || (ownerScreen & CHECK_BITS) != (requestCode & CHECK_BITS)) return;
        ownerAnswered(ownerScreen, confirmed);
        ownerScreen = 0;
    }

    /** The activity that showed the prompt is gone: its prompt closes and its check is refused. */
    static synchronized void ownerPromptGone() {
        if (ownerPrompt != null) ownerPrompt.cancel();
        ownerPrompt = null;
        ownerScreen = 0;
        ownerAnswered(ownerRequest, false);
    }

    /** 0 while check {@code request} runs, then its answer; a newer check refuses it. */
    static synchronized int ownerState(String request) {
        if (!String.valueOf(ownerRequest).equals(request)) return OWNER_REFUSED;
        return ownerState;
    }

    static void releaseStore(String session) {
        MAIN.post(() -> Stores.release(app, session));
    }

    static void endDownload(String id) {
        MAIN.post(() -> Downloads.end(id));
    }

    static void openPrivateSpace(String looks) {
        MAIN.post(() -> PrivateSpace.open(app, looks));
    }

    static void closePrivateSpace() {
        MAIN.post(() -> {
            if (privateActivity != null) privateActivity.close();
        });
    }

    static void extensionScriptsChanged(String store) {
        MAIN.post(() -> TarnWebView.extensionScriptsChanged(store));
    }

    static void extensionFrameReady(String request, String[] units) {
        MAIN.post(() -> Extensions.ready(request, units));
    }

    static Object[] fetch(String url, long max, String agent, int stallMs, int totalMs) {
        return Fetch.get(url, max, agent, stallMs, totalMs);
    }

    static Object[] post(String url, String[] headers, byte[] body, int stallMs, int totalMs) {
        return Fetch.post(url, headers, body, stallMs, totalMs);
    }

    static String brandTile(String slug, String color) throws IOException {
        return app == null ? null : BrandTile.png(app.getAssets(), slug, Color.parseColor(color));
    }

    /** Where the normal spaces keep their data, in every process. */
    static String filesDir() {
        return app == null ? null : app.getFilesDir().getPath();
    }

    static String cacheDir() {
        return app == null ? null : app.getCacheDir().getPath();
    }

    static String secretGet(String name) throws GeneralSecurityException {
        return Secrets.get(app, name);
    }

    static void secretSet(String name, String value) throws GeneralSecurityException {
        Secrets.set(app, name, value);
    }

    static void secretDelete(String name) throws GeneralSecurityException {
        Secrets.delete(app, name);
    }

    static int folderPick() {
        return Folders.pick();
    }

    static String folderPicked(int request) {
        return Folders.picked(request);
    }

    static void folderRelease(String tree) {
        Folders.release(tree);
    }

    static String folderName(String tree) throws IOException {
        return Folders.name(tree);
    }

    static String[] folderList(String tree) throws IOException {
        return Folders.list(tree);
    }

    static byte[] folderRead(String tree, String name, int max) throws IOException {
        return Folders.read(tree, name, max);
    }

    static void folderCopy(String tree, String dest, int maxEntries, int maxDepth, long maxBytes) throws IOException {
        Folders.copy(tree, dest, maxEntries, maxDepth, maxBytes);
    }

    static void folderWrite(String tree, String name, byte[] bytes) throws IOException {
        Folders.write(tree, name, bytes);
    }

    /** Called on any thread: the browser has something to take in. */
    static void wake() {
        MAIN.post(Browser::wake);
    }

    static void onMain(Runnable task) {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            task.run();
        } else {
            MAIN.post(task);
        }
    }
}
