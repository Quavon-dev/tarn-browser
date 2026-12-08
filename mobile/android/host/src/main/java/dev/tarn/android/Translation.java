// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.icu.util.ULocale;
import android.os.Build;
import android.os.CancellationSignal;
import android.os.LocaleList;
import android.util.SparseArray;
import android.view.translation.TranslationCapability;
import android.view.translation.TranslationContext;
import android.view.translation.TranslationManager;
import android.view.translation.TranslationRequest;
import android.view.translation.TranslationRequestValue;
import android.view.translation.TranslationResponse;
import android.view.translation.TranslationResponseValue;
import android.view.translation.TranslationSpec;
import android.view.translation.Translator;
import android.webkit.WebView;

import androidx.webkit.JavaScriptExecutionException;
import androidx.webkit.JavaScriptExecutionWorld;
import androidx.webkit.JavaScriptReplyProxy;
import androidx.webkit.ScriptHandler;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewOutcomeReceiver;

import org.json.JSONArray;
import org.json.JSONException;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;

/**
 * Page translation with the system's on-device translator, language pairs already on the device
 * only, and the page's text read and written in a world of its own, which the page cannot see.
 */
final class Translation {
    private static final String WORLD = "tarn-translation";
    private static final String PORT = "__tarnTranslationPort";
    private static final String LOADER = "if (window === window.top) globalThis." + PORT + ".postMessage('ready');";
    private static final Set<String> ANY = Set.of("*");
    private static final int MAX_TEXTS = 64;
    private static final long WAIT_MS = 30_000;
    private static final String NOT_INSTALLED = "not installed";
    private static final String FAILED = "failed";
    private static final ExecutorService WORKER = Executors.newSingleThreadExecutor();
    private static final Map<Integer, String> ANSWERS = new ConcurrentHashMap<>();
    private static final Set<Integer> PENDING = ConcurrentHashMap.newKeySet();
    private static final Map<Integer, Translator> TRANSLATORS = new ConcurrentHashMap<>();
    private static final AtomicInteger REQUESTS = new AtomicInteger();

    private Translation() {}

    static boolean available() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || Host.app == null || !Extensions.worldsSupported()) return false;
        return Host.app.getSystemService(TranslationManager.class) != null;
    }

    static String preferredLanguages() {
        return LocaleList.getDefault().toLanguageTags();
    }

    static String languageName(String code) {
        String name = Locale.forLanguageTag(code).getDisplayLanguage();
        return name.isEmpty() ? code : name;
    }

    /** Starts translating a JSON array of texts; the request's number, or null when it cannot start. */
    static String start(String texts, String source, String target) {
        if (!available()) return null;
        List<TranslationRequestValue> values = new ArrayList<>();
        try {
            JSONArray array = new JSONArray(texts);
            if (array.length() > MAX_TEXTS) return null;
            for (int i = 0; i < array.length(); i++) values.add(TranslationRequestValue.forText(array.getString(i)));
        } catch (JSONException e) {
            return null;
        }
        int request = REQUESTS.incrementAndGet();
        PENDING.add(request);
        WORKER.execute(() -> translate(request, values, source, target));
        Host.MAIN.postDelayed(() -> finish(request, FAILED), WAIT_MS);
        return Integer.toString(request);
    }

    /** The answer to request {@code request} once, as {@code engine::translation::parse} reads it; null while it runs. */
    static String answer(String request) {
        int id;
        try {
            id = Integer.parseInt(request);
        } catch (NumberFormatException e) {
            return FAILED;
        }
        String answer = ANSWERS.remove(id);
        return answer != null || PENDING.contains(id) ? answer : FAILED;
    }

    private static void finish(int request, String answer) {
        if (PENDING.remove(request)) ANSWERS.put(request, answer);
        Translator translator = TRANSLATORS.remove(request);
        if (translator != null) translator.destroy();
    }

    private static void translate(int request, List<TranslationRequestValue> values, String source, String target) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return;
        TranslationManager manager = Host.app.getSystemService(TranslationManager.class);
        TranslationSpec from = new TranslationSpec(ULocale.forLanguageTag(source), TranslationSpec.DATA_FORMAT_TEXT);
        TranslationSpec to = new TranslationSpec(ULocale.forLanguageTag(target), TranslationSpec.DATA_FORMAT_TEXT);
        boolean installed = false;
        for (TranslationCapability pair : manager.getOnDeviceTranslationCapabilities(TranslationSpec.DATA_FORMAT_TEXT, TranslationSpec.DATA_FORMAT_TEXT)) {
            installed |= pair.getState() == TranslationCapability.STATE_ON_DEVICE && same(pair.getSourceSpec(), source) && same(pair.getTargetSpec(), target);
        }
        if (!installed) {
            finish(request, NOT_INSTALLED);
            return;
        }
        manager.createOnDeviceTranslator(new TranslationContext.Builder(from, to).build(), WORKER, translator -> {
            if (translator == null) {
                finish(request, FAILED);
                return;
            }
            TRANSLATORS.put(request, translator);
            if (!PENDING.contains(request)) {
                finish(request, FAILED);
                return;
            }
            TranslationRequest ask = new TranslationRequest.Builder().setTranslationRequestValues(values).setFlags(TranslationRequest.FLAG_TRANSLATION_RESULT).build();
            try {
                translator.translate(ask, new CancellationSignal(), WORKER, response -> finish(request, texts(response, values.size())));
            } catch (IllegalStateException e) {
                finish(request, FAILED);
            }
        });
    }

    private static boolean same(TranslationSpec spec, String language) {
        return spec.getLocale().getLanguage().equals(ULocale.forLanguageTag(language).getLanguage());
    }

    private static String texts(TranslationResponse response, int count) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || response.getTranslationStatus() != TranslationResponse.TRANSLATION_STATUS_SUCCESS) return FAILED;
        SparseArray<TranslationResponseValue> answers = response.getTranslationResponseValues();
        JSONArray texts = new JSONArray();
        for (int i = 0; i < count; i++) {
            TranslationResponseValue value = answers.get(i);
            if (value == null || value.getStatusCode() != TranslationResponseValue.STATUS_SUCCESS || value.getText() == null) return FAILED;
            texts.put(value.getText().toString());
        }
        return texts.toString();
    }

    /** The world one web view reads and writes page text in; its top document answers through {@link #run}. */
    static final class World {
        private final WebView web;
        private JavaScriptExecutionWorld world;
        private ScriptHandler loader;
        private JavaScriptReplyProxy top;

        World(WebView web) {
            this.web = web;
            if (!available()) return;
            try {
                world = WebViewCompat.getExecutionWorld(web, WORLD);
                loader = WebViewCompat.addJavaScriptOnEvent(web, LOADER, WebViewCompat.INJECTION_EVENT_DOCUMENT_START, ANY, world);
                WebViewCompat.addWebMessageListener(web, PORT, ANY, world, (view, message, origin, main, reply) -> {
                    if (view == web && main) top = reply;
                });
            } catch (IllegalArgumentException | UnsupportedOperationException e) {
                if (loader != null) loader.remove();
                loader = null;
                Hooks.log("translation world not added");
            }
        }

        /** Runs a step's function body in the top document's world; {@code done} gets its string value, or "" when it fails or takes longer than {@code waitMs}. */
        void run(String body, long waitMs, Consumer<String> done) {
            JavaScriptReplyProxy proxy = loader == null ? null : top;
            if (body == null || proxy == null) {
                done.accept("");
                return;
            }
            AtomicBoolean answered = new AtomicBoolean();
            Consumer<String> once = text -> {
                if (!answered.getAndSet(true)) done.accept(text);
            };
            Host.MAIN.postDelayed(() -> once.accept(""), waitMs);
            proxy.executeJavaScript("(() => {" + body + "})()", new WebViewOutcomeReceiver<>() {
                @Override
                public void onResult(String result) {
                    once.accept(Extensions.text(result));
                }

                @Override
                public void onError(JavaScriptExecutionException error) {
                    once.accept("");
                }
            });
        }

        void clear() {
            if (loader == null) return;
            loader.remove();
            WebViewCompat.removeWebMessageListener(web, world, PORT);
            loader = null;
            top = null;
        }
    }
}
