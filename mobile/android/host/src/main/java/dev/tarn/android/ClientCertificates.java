// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.app.Activity;
import android.content.Context;
import android.content.ContextWrapper;
import android.security.KeyChain;
import android.security.KeyChainException;
import android.webkit.ClientCertRequest;
import android.webkit.WebView;

import java.security.PrivateKey;
import java.security.cert.X509Certificate;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * A TLS client certificate picked in the system's picker, which names the asking host and lists the
 * installed certificates the server accepts; dismissing it sends none and asks again next time. A
 * certificate picked in a saved profile is kept for it, the host and the port until the app quits,
 * as WebView would keep it for the whole process; burner and private tabs are asked each time.
 */
final class ClientCertificates {
    private static final String NONE = "";
    private static final Map<String, String> CHOSEN = new HashMap<>();
    private static final Map<String, List<ClientCertRequest>> WAITING = new HashMap<>();
    private static final ExecutorService KEYS = Executors.newSingleThreadExecutor();

    private ClientCertificates() {}

    /** Whether {@code store} already answered this host and port, which then needs no new ask. */
    static boolean answered(String store, ClientCertRequest request) {
        return CHOSEN.containsKey(key(store, request));
    }

    static void choose(WebView view, String store, ClientCertRequest request) {
        Activity activity = activity(view.getContext());
        if (activity == null) {
            request.ignore();
            return;
        }
        Context app = activity.getApplicationContext();
        String key = key(store, request);
        String known = CHOSEN.get(key);
        if (known != null) {
            answer(app, store, key, known, List.of(request));
            return;
        }
        List<ClientCertRequest> waiting = WAITING.get(key);
        if (waiting != null) {
            waiting.add(request);
            return;
        }
        WAITING.put(key, new ArrayList<>(List.of(request)));
        KeyChain.choosePrivateKeyAlias(activity, alias -> Host.MAIN.post(() -> {
            List<ClientCertRequest> asked = WAITING.remove(key);
            if (asked != null) answer(app, store, key, alias == null ? NONE : alias, asked);
        }), request.getKeyTypes(), request.getPrincipals(), request.getHost(), request.getPort(), null);
    }

    private static void answer(Context app, String store, String key, String alias, List<ClientCertRequest> requests) {
        KEYS.execute(() -> {
            PrivateKey privateKey = null;
            X509Certificate[] chain = null;
            if (!alias.equals(NONE)) {
                try {
                    privateKey = KeyChain.getPrivateKey(app, alias);
                    chain = KeyChain.getCertificateChain(app, alias);
                } catch (KeyChainException e) {
                    Hooks.log("client certificate not read");
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                }
            }
            PrivateKey pickedKey = privateKey;
            X509Certificate[] pickedChain = chain;
            Host.MAIN.post(() -> {
                boolean picked = pickedKey != null && pickedChain != null && pickedChain.length > 0;
                if (picked && Stores.persistent(store)) {
                    CHOSEN.put(key, alias);
                } else {
                    CHOSEN.remove(key);
                }
                for (ClientCertRequest request : requests) {
                    if (picked) {
                        request.proceed(pickedKey, pickedChain);
                    } else {
                        request.ignore();
                    }
                }
                WebView.clearClientCertPreferences(null);
            });
        });
    }

    private static String key(String store, ClientCertRequest request) {
        return (store == null ? "" : store) + "\n" + request.getHost() + ":" + request.getPort();
    }

    private static Activity activity(Context context) {
        while (context instanceof ContextWrapper wrapper) {
            if (wrapper instanceof Activity activity) return activity;
            context = wrapper.getBaseContext();
        }
        return null;
    }
}
