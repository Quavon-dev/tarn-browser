// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.app.Application;
import android.util.Log;
import android.webkit.ServiceWorkerClient;
import android.webkit.ServiceWorkerController;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;

import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewOutcomeReceiver;
import androidx.webkit.WebViewStartUpConfig;
import androidx.webkit.WebViewStartUpResult;
import androidx.webkit.WebViewStartupException;

import java.io.ByteArrayInputStream;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

public final class TarnApp extends Application {
    private static final String TAG = "tarn";
    /** Web views stop waiting for a screen that is not drawn, as behind a locked one. */
    private static final long SCREEN_MS = 3_000;
    private static final List<Runnable> WAITING = new ArrayList<>();
    private static boolean engineStarted;
    private static boolean screenDrawn;
    private static boolean enginePrepared;

    @Override
    public void onCreate() {
        super.onCreate();
        Host.app = this;
        if (getProcessName().endsWith(":private")) return;
        if (!PrivateSpace.running(this)) {
            PrivateSpace.sweep(this, true);
            PrivateSpace.sweepCopies(this);
        }
        if (!Native.start(Host.class, getFilesDir().getPath(), null)) Log.e(TAG, "native host not started");
        warm();
        startEngine();
        Downloads.sweep(this);
    }

    /**
     * WebView starts beside the first screen, which needs no web page: waiting for it was most of a cold start. What needs
     * it waits in {@link #withEngine} until it has started and the screen is drawn.
     */
    private void startEngine() {
        WebViewStartUpConfig config = new WebViewStartUpConfig.Builder(task -> new Thread(task, "tarn-engine").start()).setShouldRunUiThreadStartUpTasks(false).build();
        WebViewCompat.startUpWebView(this, config, new WebViewOutcomeReceiver<WebViewStartUpResult, WebViewStartupException>() {
            @Override
            public void onResult(WebViewStartUpResult result) {
                started();
            }

            @Override
            public void onError(WebViewStartupException error) {
                started();
            }

            private void started() {
                Host.onMain(() -> {
                    engineStarted = true;
                    release();
                });
            }
        });
        Host.MAIN.postDelayed(TarnApp::screenDrawn, SCREEN_MS);
    }

    static void screenDrawn() {
        screenDrawn = true;
        release();
    }

    static void withEngine(Runnable run) {
        if (enginePrepared) {
            run.run();
        } else {
            WAITING.add(run);
        }
    }

    private static void release() {
        if (!engineStarted || !screenDrawn) return;
        prepareEngine();
        List<Runnable> waiting = new ArrayList<>(WAITING);
        WAITING.clear();
        waiting.forEach(Runnable::run);
    }

    /** What holds for every page, before the first web view of the process has a store. */
    static void prepareEngine() {
        if (enginePrepared) return;
        enginePrepared = true;
        ServiceWorkerController.getInstance().setServiceWorkerClient(SERVICE_WORKERS);
        Hooks.configure(Host.app);
        if (Host.privateSession == null) Stores.cleanUpAtLaunch(Host.app);
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        Host.trimmed(level);
    }

    static final ServiceWorkerClient SERVICE_WORKERS = new ServiceWorkerClient() {
        @Override
        public WebResourceResponse shouldInterceptRequest(WebResourceRequest request) {
            String url = request.getUrl().toString();
            String scheme = request.getUrl().getScheme();
            if (!"http".equals(scheme) && !"https".equals(scheme)) return null;
            if (Native.verdict(url, null, Native.OTHER, Native.STANDARD, true) == Native.VERDICT_ALLOW) return null;
            Hooks.log("service-worker request refused " + url);
            return new WebResourceResponse("text/plain", "utf-8", 403, "Blocked",
                    Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
        }
    };

    static void warm() {
        Thread thread = new Thread(() -> {
            long start = System.nanoTime();
            int rules = Native.warm();
            Hooks.log("rule lists built: " + rules + " rules in " + (System.nanoTime() - start) / 1000 + " us");
        }, "tarn-rules");
        thread.start();
    }
}
