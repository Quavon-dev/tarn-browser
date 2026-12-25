// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.res.TypedArray;
import android.graphics.Bitmap;
import android.net.Uri;
import android.net.http.SslCertificate;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.os.Message;
import android.os.SystemClock;
import android.view.ContextMenu;
import android.view.ContextThemeWrapper;
import android.view.MenuItem;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.webkit.ClientCertRequest;
import android.webkit.CookieManager;
import android.webkit.GeolocationPermissions;
import android.webkit.HttpAuthHandler;
import android.webkit.JsPromptResult;
import android.webkit.JsResult;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.SslErrorHandler;
import android.webkit.ValueCallback;
import android.webkit.WebBackForwardList;
import android.webkit.WebChromeClient;
import android.webkit.WebHistoryItem;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

import androidx.webkit.JavaScriptExecutionWorld;
import androidx.webkit.ScriptHandler;
import androidx.webkit.WebSettingsCompat;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;

import com.longbridge.nsh.NshComponent;
import com.longbridge.nsh.NshComponentContext;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.TreeSet;
import java.util.function.Consumer;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.json.JSONTokener;

final class TarnWebView implements NshComponent {
    /** `own` is the site's level when the page was loaded, `level` the one it got, which a navigation may have carried over. */
    private record Page(String url, int level, int own, String from) {
        Page at(String next) {
            return new Page(next, level, own, null);
        }
    }

    private record PageText(String url, String text) {}

    private record Parked(PageView view, String url, String store, String profile, boolean javaScriptOn, int viewLevel) {}

    private static Parked parked;
    private static final long PARKED_MS = 5_000;

    private static final int MIN_ZOOM = 50;
    private static final int MAX_ZOOM = 300;
    private static final long POPUP_WAIT_MS = 5_000;
    private static final int POPUP_BURST = Native.popupBurst();
    private static final int DOWNLOAD_BURST = Native.downloadBurst();
    private static final int HISTORY_SHOWN = Native.historyShown();
    private static final long BURST_WINDOW_MS = Native.burstWindowMs();
    private static final long POLL_MS = 100;
    private static final long SCRIPT_WAIT_MS = 10_000;
    private static final String CANCEL_PICK = "if (window.tarnPick) window.tarnPick();";
    private static final java.security.SecureRandom RANDOM = new java.security.SecureRandom();
    private static final long FIND_CACHE_MS = 60_000;
    private static final java.util.concurrent.ExecutorService FINDER = java.util.concurrent.Executors.newSingleThreadExecutor();
    private static final Set<TarnWebView> LIVE = new java.util.LinkedHashSet<>();
    private static final Set<String> YOUTUBE_ORIGINS = Set.of("https://youtube.com", "https://*.youtube.com", "https://youtube-nocookie.com",
            "https://*.youtube-nocookie.com", "https://youtubekids.com", "https://*.youtubekids.com");
    private static final List<Map<String, Object>> UNSENT = new ArrayList<>();

    private final ArrayDeque<Long> popups = new ArrayDeque<>();
    private final ArrayDeque<Long> downloads = new ArrayDeque<>();
    private final Map<String, Integer> authAttempts = new HashMap<>();

    private final NshComponentContext context;
    private final FrameLayout container;
    private final PullLayout pull;
    private final FrameLayout pageHolder;
    private final boolean noPersonalizedLearning;
    private final Prompts prompts = new Prompts();
    private final Set<String> upgraded = Collections.synchronizedSet(new HashSet<>());
    private final Object navigation = new Object();

    private PageView web;
    private String tab = "";
    private String store;
    private String profileName;
    private String builtStore;
    private String loadUrl;
    private String loadOpener;
    private boolean loadFile;
    private Page remade;
    private boolean loadAdopt;
    private volatile String fileFolder;
    private Object loadSeq;
    private Object appliedSeq;
    private boolean active = true;
    private boolean applyPosted;
    private boolean destroyed;
    private boolean jsDialogOpen;
    private volatile String refusedUrl;
    private volatile String refusedFrame;
    private String findText = "";
    private int textZoom = 100;
    private float pageScale = 1f;
    private Map<String, String> styles = Map.of();
    private String themeStyles = "[]";
    private String siteScripts = "{}";
    private Map<String, List<String>> zaps = Map.of();
    private boolean sortDownloads;
    private boolean safeBrowsing = true;
    private boolean inspectable;
    /** The YouTube ad script, or null while Block YouTube ads is off. */
    private String youtube;
    private boolean dark;
    private boolean splitLinks;
    private List<String> assistantMenu;
    /** What the tab's extensions add to its menus (`PageMenu` JSON), read through `Native.extensionMenu`. */
    private String extensionMenu = "null";
    private boolean builtDark;
    private String appliedContent;
    private final List<ScriptHandler> contentScripts = new ArrayList<>();
    private String pickToken;
    private Consumer<String> pickDone;
    private PageText findCache;
    private long findUsed;
    private Extensions extensions;
    private Translation.World translation;
    private volatile String ruleStore;
    private volatile String certExceptions = "[]";
    private volatile String siteExceptions = "[]";
    /** The redirect an extension's sign-in sheet stops at; null outside one. */
    private volatile String authRedirect;
    private volatile boolean browse;
    // WebView remembers a proceeded certificate per profile; it forgets on the first apply and
    // whenever the exceptions or the levels change, so a removed exception or Lockdown asks again.
    private boolean sslStale = true;

    private volatile int level = Native.STANDARD;
    private volatile Map<String, Integer> levels = Map.of();
    private volatile String levelsJson = "{}";
    private volatile int viewLevel = Native.STANDARD;
    private volatile Page top;
    private volatile Page pending;
    private volatile boolean shellNavigation;
    private volatile boolean shellLoaded;
    private volatile boolean pendingStarted;
    private boolean documentStarted;
    private volatile boolean javaScriptOn;
    private boolean skipCache;
    /** Mirrors {@code browser_core::gesture::scroll_due} and {@code by_user}. */
    private static final long SCROLL_EVERY_MS = 100;
    private static final long FLING_GAP_MS = 100;
    private static final long FLING_MS = 2500;
    private static final float AT_TOP = 4f;
    private float downX;
    private float downY;
    private boolean holding;
    private boolean dragged;
    /** The two-finger pinch under way began with a zoomable page at its minimum zoom, with the fingers' first and last spread. */
    private boolean pinchArmed;
    private double pinchFrom;
    private double pinchTo;
    private long userScrolledAt;
    private long releasedAt;
    private float scrolledY = Float.NaN;
    private boolean scrolledEnd;
    private long scrolledAt;

    TarnWebView(NshComponentContext context, boolean noPersonalizedLearning) {
        this.context = context;
        this.noPersonalizedLearning = noPersonalizedLearning;
        container = new FrameLayout(context.getContext());
        container.setContentDescription("Web content");
        pull = new PullLayout(context.getContext());
        pull.setOnRefreshListener(() -> emit("pullReload"));
        pageHolder = new FrameLayout(context.getContext());
        pull.addView(pageHolder, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        container.addView(pull, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        container.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> {
            if (r - l != or - ol || b - t != ob - ot) v.post(this::applyPageScale);
        });
        LIVE.add(this);
    }

    @Override
    public View view() {
        return container;
    }

    @Override
    public void setProp(String name, Object value) {
        switch (name) {
            case "tab" -> tab = value instanceof String s ? s : "";
            case "profile" -> store = value instanceof String s ? s : null;
            case "level" -> {
                int next = Native.level(value);
                sslStale |= next != level;
                level = next;
            }
            case "levels" -> {
                Map<String, Integer> next = parseLevels(value);
                sslStale |= !next.equals(levels);
                levels = next;
                levelsJson = value instanceof Map<?, ?> map ? new JSONObject(map).toString() : "{}";
            }
            case "active" -> active = !Boolean.FALSE.equals(value);
            case "styles" -> styles = parseStyles(value);
            case "themeStyles" -> themeStyles = value instanceof List<?> list ? new JSONArray(list).toString() : "[]";
            case "siteScripts" -> siteScripts = value instanceof Map<?, ?> map ? new JSONObject(map).toString() : "{}";
            case "zaps" -> zaps = parseZaps(value);
            case "sortDownloads" -> sortDownloads = Boolean.TRUE.equals(value);
            case "safeBrowsing" -> safeBrowsing = !Boolean.FALSE.equals(value);
            case "youtube" -> youtube = value instanceof String s ? s : null;
            case "inspectable" -> {
                inspectable = Boolean.TRUE.equals(value);
                applyDebugging();
                return;
            }
            case "dark" -> {
                dark = Boolean.TRUE.equals(value);
                pull.setProgressBackgroundColorSchemeColor(floating(dark));
            }
            case "accent" -> {
                if (value instanceof List<?> rgba && rgba.size() == 4 && rgba.stream().allMatch(c -> c instanceof Number)) {
                    float[] c = new float[4];
                    for (int i = 0; i < 4; i++) c[i] = ((Number) rgba.get(i)).floatValue();
                    pull.setColorSchemeColors(android.graphics.Color.argb(c[3], c[0], c[1], c[2]));
                }
                return;
            }
            case "splitLinks" -> {
                splitLinks = Boolean.TRUE.equals(value);
                return;
            }
            case "browse" -> {
                browse = Boolean.TRUE.equals(value);
                return;
            }
            case "authRedirect" -> {
                authRedirect = value instanceof String s ? s : null;
                return;
            }
            case "pageScale" -> {
                float scale = value instanceof Number n ? n.floatValue() : 1f;
                pageScale = scale > 0f && scale < 1f ? scale : 1f;
                applyPageScale();
                return;
            }
            case "assistantMenu" -> {
                assistantMenu = parseCommands(value);
                return;
            }
            case "extensionMenu" -> {
                extensionMenu = value instanceof Map<?, ?> map ? new JSONObject(map).toString() : "null";
                return;
            }
            case "siteExceptions" -> {
                siteExceptions = value instanceof List<?> list ? new JSONArray(list).toString() : "[]";
                return;
            }
            case "certExceptions" -> {
                String next = value instanceof List<?> list ? new JSONArray(list).toString() : "[]";
                sslStale |= !next.equals(certExceptions);
                certExceptions = next;
            }
            case "load" -> {
                if (value instanceof Map<?, ?> load && load.get("url") instanceof String url) {
                    loadUrl = url;
                    loadSeq = load.get("seq");
                    loadOpener = load.get("opener") instanceof String opener ? opener : null;
                    loadFile = Boolean.TRUE.equals(load.get("file"));
                    remade = null;
                    loadAdopt = Boolean.TRUE.equals(load.get("adopt"));
                }
            }
            default -> {
                return;
            }
        }
        if (!applyPosted) {
            applyPosted = true;
            container.post(this::apply);
        }
    }

    @Override
    public void command(String name, Object args) {
        Map<?, ?> map = args instanceof Map<?, ?> m ? m : Map.of();
        if ("answer".equals(name)) {
            prompts.answer(map);
            return;
        }
        if (transferCommand(name, map) || scriptCommand(name, map)) return;
        if ("extensionPost".equals(name)) {
            if (extensions != null) {
                extensions.post(Prompts.text(map, "world"), map.get("frame") instanceof Number n ? n.longValue() : null, Prompts.text(map, "json"));
            }
            return;
        }
        if ("extensionRun".equals(name)) {
            runExtension(map);
            return;
        }
        if ("extensionDownload".equals(name)) {
            extensionDownload(map);
            return;
        }
        if (web == null) {
            if (("reload".equals(name) || "reloadFromOrigin".equals(name)) && loadUrl != null) {
                skipCache = "reloadFromOrigin".equals(name);
                appliedSeq = null;
                apply();
            } else {
                pull.setRefreshing(false);
            }
            return;
        }
        switch (name) {
            case "back" -> step(-1);
            case "forward" -> step(1);
            case "readHistory" -> readHistory(Boolean.TRUE.equals(map.get("back")));
            case "goToHistory" -> {
                int offset = map.get("offset") instanceof Number n ? n.intValue() : 0;
                String url = Prompts.text(map, "url");
                if (offset != 0 && Math.abs(offset) <= HISTORY_SHOWN && url != null && Native.historyMatches(url, historyUrl(offset))) step(offset);
            }
            case "reload" -> reload();
            case "reloadFromOrigin" -> {
                web.getSettings().setCacheMode(WebSettings.LOAD_NO_CACHE);
                reload();
            }
            case "stop" -> {
                web.getSettings().setCacheMode(WebSettings.LOAD_DEFAULT);
                web.stopLoading();
                endNavigation();
            }
            case "find" -> find(Prompts.text(map, "text"), Boolean.TRUE.equals(map.get("backwards")));
            case "clearFind" -> {
                findText = "";
                web.clearMatches();
            }
            case "zoom" -> zoom(map.get("factor"));
            case "dropBackForwardCache" -> {
                // Android WebView has no call to drop its back/forward cache.
            }
            default -> {
                if (!Hooks.command(name, web)) Hooks.log("unknown command " + name);
            }
        }
    }

    @Override
    public void destroy() {
        destroyed = true;
        LIVE.remove(this);
        applyDebugging();
        tearDown();
    }

    private static final String DEFAULT_LEVEL_KEY = "*";
    private static final Set<String> ENDS_PULL = Set.of("finished", "failed", "stopped", "certificate_error", "crashed", "storeInstall", "external");

    private static List<String> parseCommands(Object value) {
        if (!(value instanceof List<?> list)) return null;
        int max = Native.maxMenuCommands();
        List<String> names = new ArrayList<>();
        for (Object item : list) if (item instanceof String name && names.size() < max) names.add(name);
        return List.copyOf(names);
    }

    private void askSelection(String command) {
        Page page = top;
        String url = page == null ? "" : page.url();
        runAsync(page == null ? null : Native.selectedTextScript(), SCRIPT_WAIT_MS, text -> {
            Map<String, Object> data = new LinkedHashMap<>();
            data.put("url", url);
            data.put("text", Native.selectionAnswer(text));
            if (command != null) data.put("command", command);
            emitMap("assistantSelection", data);
        });
    }

    private static Map<String, String> parseStyles(Object value) {
        if (!(value instanceof Map<?, ?> map)) return Map.of();
        Map<String, String> parsed = new HashMap<>();
        for (Map.Entry<?, ?> entry : map.entrySet()) {
            if (entry.getKey() instanceof String host && entry.getValue() instanceof String css) parsed.put(normalHost(host), css);
        }
        return Map.copyOf(parsed);
    }

    private static Map<String, List<String>> parseZaps(Object value) {
        if (!(value instanceof Map<?, ?> map)) return Map.of();
        Map<String, List<String>> parsed = new HashMap<>();
        for (Map.Entry<?, ?> entry : map.entrySet()) {
            if (!(entry.getKey() instanceof String host) || !(entry.getValue() instanceof List<?> list)) continue;
            List<String> selectors = new ArrayList<>();
            for (Object item : list) if (item instanceof String selector) selectors.add(selector);
            parsed.put(normalHost(host), List.copyOf(selectors));
        }
        return Map.copyOf(parsed);
    }

    private void applyContent() {
        String key = styles + "|" + zaps + "|" + themeStyles + "|" + siteScripts + "|" + youtube + "|" + viewLevel + "|" + level + "|" + levelsJson;
        if (web == null || key.equals(appliedContent)) return;
        for (ScriptHandler handler : contentScripts) handler.remove();
        contentScripts.clear();
        appliedContent = key;
        addSiteScripts();
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) return;
        String netflix = Native.tarnPageScript(Native.alwaysVisibleScript(), viewLevel, levelsJson, level);
        if (netflix != null) contentScripts.add(WebViewCompat.addDocumentStartJavaScript(web, netflix, Set.of("https://netflix.com", "https://*.netflix.com")));
        String youtubeScript = youtube == null ? null : Native.tarnPageScript(youtube, viewLevel, levelsJson, level);
        if (youtubeScript != null) contentScripts.add(WebViewCompat.addDocumentStartJavaScript(web, youtubeScript, YOUTUBE_ORIGINS));
        String themeScript = Native.themeStylesScript(themeStyles);
        if (themeScript != null) {
            try {
                contentScripts.add(WebViewCompat.addDocumentStartJavaScript(web, themeScript, Set.of(Native.themeOrigins(themeStyles))));
            } catch (IllegalArgumentException e) {
                Hooks.log("no theme style sheet");
            }
        }
        Set<String> hosts = new TreeSet<>(styles.keySet());
        hosts.addAll(zaps.keySet());
        for (String host : hosts) {
            String script = Native.siteStylesScript(host, styles.getOrDefault(host, ""),
                    zaps.getOrDefault(host, List.of()).toArray(new String[0]), themeStyles);
            if (script == null) continue;
            try {
                contentScripts.add(WebViewCompat.addDocumentStartJavaScript(web, script, Set.of("https://" + host, "http://" + host)));
            } catch (IllegalArgumentException e) {
                Hooks.log("no style sheet for host " + host);
            }
        }
    }

    /**
     * The user's site scripts, each in the frames of its own host only and in a world of their own,
     * never the page's: a WebView without named worlds runs none.
     */
    private void addSiteScripts() {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.JS_INJECTION_IN_FRAME_AND_WORLD)) return;
        String[] scripts = Native.siteScripts(siteScripts, viewLevel, levelsJson, level);
        if (scripts == null || scripts.length == 0) return;
        try {
            JavaScriptExecutionWorld world = WebViewCompat.getExecutionWorld(web, Native.siteScriptWorld());
            for (int i = 0; i + 1 < scripts.length; i += 2) {
                String host = scripts[i];
                contentScripts.add(WebViewCompat.addJavaScriptOnEvent(web, scripts[i + 1], WebViewCompat.INJECTION_EVENT_DOCUMENT_START,
                        Set.of("https://" + host, "http://" + host), world));
            }
        } catch (IllegalArgumentException | UnsupportedOperationException e) {
            Hooks.log("site scripts not added");
        }
    }

    private boolean locked() {
        Page page = top;
        return web == null || !javaScriptOn || page == null || levelFor(page.url()) == Native.LOCKDOWN;
    }

    static String decoded(String json) {
        if (json == null) return null;
        try {
            return new JSONTokener(json).nextValue() instanceof String text ? text : null;
        } catch (JSONException e) {
            return null;
        }
    }

    private void runSync(String body, Consumer<String> done) {
        if (body == null || locked()) {
            done.accept("");
            return;
        }
        web.evaluateJavascript("(() => {" + body + "})()", result -> {
            String text = decoded(result);
            done.accept(text == null ? "" : text);
        });
    }

    private String runAsync(String body, long waitMs, Consumer<String> done) {
        if (body == null || locked()) {
            done.accept("");
            return null;
        }
        String key = "t" + new java.math.BigInteger(128, RANDOM).toString(16);
        web.evaluateJavascript("(async () => {" + body + "})().then(r => { window['" + key + "'] = String(r); }, () => { window['" + key + "'] = ''; })", null);
        poll(web, key, waitMs == Long.MAX_VALUE ? -1 : SystemClock.elapsedRealtime() + waitMs, done);
        return key;
    }

    private void poll(WebView view, String key, long deadline, Consumer<String> done) {
        container.postDelayed(() -> {
            boolean picker = deadline < 0;
            if (destroyed || web != view || picker && !key.equals(pickToken)) {
                if (!picker) done.accept("");
                return;
            }
            view.evaluateJavascript("(() => { const r = window['" + key + "']; delete window['" + key + "']; return r; })()", result -> {
                String text = decoded(result);
                if (text != null) {
                    done.accept(text);
                } else if (picker || SystemClock.elapsedRealtime() < deadline) {
                    poll(view, key, deadline, done);
                } else {
                    done.accept("");
                }
            });
        }, POLL_MS);
    }

    private boolean scriptCommand(String name, Map<?, ?> args) {
        Object seq = args.get("seq");
        Page page = top;
        String url = page == null ? "" : page.url();
        switch (name) {
            case "readArticle" -> {
                String body = page == null ? null : Native.readerScript(url, Boolean.TRUE.equals(args.get("probe")));
                runAsync(body, SCRIPT_WAIT_MS, text -> emit("article", "seq", seq, "url", url, "text", text));
            }
            case "readText" -> {
                int max = args.get("maxChars") instanceof Number n ? n.intValue() : 0;
                runSync(page == null ? null : Native.pageTextScript(url, max), text -> emit("pageText", "seq", seq, "url", url, "text", text));
            }
            case "readResultLinks" -> runAsync(page == null ? null : Native.resultLinksScript(url), SCRIPT_WAIT_MS, text -> emit("resultLinks", "seq", seq, "url", url, "text", text));
            case "readSource" -> runSync(page == null ? null : Native.pageSourceScript(url), text -> emit("pageSource", "seq", seq, "url", url, "text", text));
            case "readJson" -> runSync(page == null ? null : Native.jsonTextScript(url), text -> emit("jsonText", "seq", seq, "url", url, "text", text));
            case "readIconLinks" -> runAsync(page == null ? null : Native.iconLinksScript(url), SCRIPT_WAIT_MS, text -> emit("iconLinks", "seq", seq, "url", url, "text", text));
            case "fetchIcon" -> {
                List<String> urls = new ArrayList<>();
                if (args.get("urls") instanceof List<?> list) for (Object item : list) if (item instanceof String icon) urls.add(icon);
                String asked = args.get("page") instanceof String requested ? requested : null;
                String body = page == null || asked == null ? null : Native.fetchIconScript(asked, urls.toArray(new String[0]));
                runAsync(body, SCRIPT_WAIT_MS, text -> emit("iconData", "seq", seq, "url", url, "text", text));
            }
            case "findText" -> {
                String query = Prompts.text(args, "query");
                Consumer<String> search = text -> FINDER.execute(() -> {
                    String[] found = text.isEmpty() ? new String[] {"0"} : Native.findSnippets(text, query);
                    List<String> snippets = found.length > 1 ? List.of(java.util.Arrays.copyOfRange(found, 1, found.length)) : List.of();
                    int matched = found.length > 0 ? Integer.parseInt(found[0]) : 0;
                    emit("textFound", "seq", seq, "url", url, "snippets", snippets, "matched", matched);
                });
                PageText cached = findCache;
                keepFindCache();
                if (cached != null && cached.url().equals(url) && query != null && !query.isEmpty()) {
                    search.accept(cached.text());
                    return true;
                }
                String body = page == null || query == null || query.isEmpty() ? null : Native.findTextScript(url);
                runSync(body, text -> {
                    if (body != null && top == page) findCache = new PageText(url, text);
                    search.accept(text);
                });
            }
            case "translationStep" -> {
                String body = page == null || locked() || translation == null ? null : Native.translationStep(new JSONObject(args).toString());
                if (translation == null) emit("translationStep", "seq", seq, "url", url, "text", "");
                else translation.run(body, SCRIPT_WAIT_MS, text -> emit("translationStep", "seq", seq, "url", url, "text", text));
            }
            case "insertText" -> {
                String text = Prompts.text(args, "text");
                String body = page == null || text == null ? null : Native.insertTextScript(text);
                runAsync(body, SCRIPT_WAIT_MS, answer -> emit("textInserted", "seq", seq, "inserted", Native.inserted(answer)));
            }
            case "ping" -> runSync(page == null ? null : Native.pingScript(), answer -> emit("pong", "seq", seq));
            case "readSelection" -> runAsync(page == null ? null : Native.selectedTextScript(), SCRIPT_WAIT_MS, text -> emit("selection", "seq", seq, "url", url, "text", Native.selectionAnswer(text)));
            case "readMedia" -> runAsync(page == null ? null : Native.mediaStateScript(), SCRIPT_WAIT_MS, text -> emit("mediaState", "seq", seq, "url", url, "text", Native.mediaAnswer(text)));
            case "readLiveItems" -> runSync(page == null ? null : Native.liveItemsScript(url), text -> emit("liveItems", "seq", seq, "url", url, "text", text));
            case "readKeep" -> runAsync(page == null ? null : Native.keepScript(), SCRIPT_WAIT_MS, text -> emit("pageKeep", "seq", seq, "url", url, "text", text));
            case "scrollTo" -> {
                double x = args.get("x") instanceof Number n ? n.doubleValue() : 0;
                double y = args.get("y") instanceof Number n ? n.doubleValue() : 0;
                runAsync(page == null ? null : Native.scrollScript(x, y), SCRIPT_WAIT_MS, text -> {});
            }
            case "media" -> {
                double seconds = args.get("seconds") instanceof Number n ? n.doubleValue() : Double.NaN;
                runAsync(page == null ? null : Native.mediaCommandScript(Prompts.text(args, "action"), seconds), SCRIPT_WAIT_MS, text -> {});
            }
            case "mute" -> runAsync(page == null ? null : Native.muteScript(Boolean.TRUE.equals(args.get("muted"))), SCRIPT_WAIT_MS, text -> {});
            case "snapshotRect" -> snapshotRect(seq, args);
            case "screenshot" -> screenshot(seq, args);
            case "print" -> {
                if (web == null) return true;
                String title = Prompts.text(args, "title");
                String job = title == null || title.isEmpty() ? "Tarn" : title;
                android.print.PrintManager printer = web.getContext().getSystemService(android.print.PrintManager.class);
                if (printer != null) printer.print(job, web.createPrintDocumentAdapter(job), null);
            }
            case "pick" -> {
                endPick();
                boolean rect = Boolean.TRUE.equals(args.get("rect"));
                Consumer<String> done = new Consumer<>() {
                    @Override
                    public void accept(String answer) {
                        if (pickDone != this) return;
                        pickDone = null;
                        pickToken = null;
                        emit("picked", "seq", seq, "url", url, rect ? "rect" : "selector", answer);
                    }
                };
                pickDone = done;
                pickToken = runAsync(page == null ? null : rect ? Native.pickRect() : Native.picker(), Long.MAX_VALUE, done);
            }
            case "pickCancel" -> {
                if (web != null && javaScriptOn) web.evaluateJavascript(CANCEL_PICK, null);
                endPick();
            }
            default -> {
                return false;
            }
        }
        return true;
    }

    @SuppressWarnings("deprecation")
    private double[] area(Map<?, ?> args) {
        double scale = web == null ? 1 : web.getScale();
        return Native.snapshotArea(Boolean.TRUE.equals(args.get("fullPage")), number(args, "x"), number(args, "y"), number(args, "width"), number(args, "height"), scale);
    }

    /** Android WebView draws only the visible page, so a full page is that. */
    @SuppressWarnings("deprecation")
    private Bitmap drawn(double[] area) {
        if (web == null || area == null || web.getWidth() <= 0 || web.getHeight() <= 0) return null;
        double scale = web.getScale();
        int left = area.length == 4 ? (int) Math.min(web.getWidth(), Math.floor(area[0] * scale)) : 0;
        int top = area.length == 4 ? (int) Math.min(web.getHeight(), Math.floor(area[1] * scale)) : 0;
        int right = area.length == 4 ? (int) Math.min(web.getWidth(), Math.ceil((area[0] + area[2]) * scale)) : web.getWidth();
        int bottom = area.length == 4 ? (int) Math.min(web.getHeight(), Math.ceil((area[1] + area[3]) * scale)) : web.getHeight();
        if (right <= left || bottom <= top) return null;
        Bitmap bitmap = Bitmap.createBitmap(right - left, bottom - top, Bitmap.Config.ARGB_8888);
        android.graphics.Canvas canvas = new android.graphics.Canvas(bitmap);
        canvas.translate(-web.getScrollX() - left, -web.getScrollY() - top);
        web.draw(canvas);
        return bitmap;
    }

    /** Not copied: Android's clipboard holds an image only as a content URI that any app reading the clipboard could open. */
    private void screenshot(Object seq, Map<?, ?> args) {
        double[] area = args.containsKey("fullPage") || args.containsKey("x") ? area(args) : new double[0];
        Bitmap bitmap = drawn(area);
        if (bitmap == null) {
            emit("screenshot", "seq", seq, "message", area == null ? "Nothing to capture in that area" : "The page could not be captured");
            return;
        }
        File dir = Downloads.directory(context.getContext());
        String name = Native.downloadName(Objects.requireNonNullElse(Prompts.text(args, "name"), ""));
        FINDER.execute(() -> {
            try {
                java.nio.file.Files.createDirectories(dir.toPath());
                File file;
                synchronized (Downloads.class) {
                    file = Downloads.unique(dir, name);
                    try (java.io.OutputStream out = java.nio.file.Files.newOutputStream(file.toPath(), java.nio.file.StandardOpenOption.CREATE_NEW)) {
                        if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)) throw new IOException("The page could not be encoded");
                    }
                }
                emit("screenshot", "seq", seq, "path", file.getPath());
            } catch (IOException e) {
                emit("screenshot", "seq", seq, "message", String.valueOf(e.getMessage()));
            } finally {
                bitmap.recycle();
            }
        });
    }

    private void snapshotRect(Object seq, Map<?, ?> args) {
        Bitmap bitmap = drawn(area(args));
        if (bitmap == null) {
            emit("snapshotRect", "seq", seq, "png", null);
            return;
        }
        FINDER.execute(() -> {
            java.io.ByteArrayOutputStream png = new java.io.ByteArrayOutputStream();
            boolean done = bitmap.compress(Bitmap.CompressFormat.PNG, 100, png);
            bitmap.recycle();
            emit("snapshotRect", "seq", seq, "png", done ? "data:image/png;base64," + android.util.Base64.encodeToString(png.toByteArray(), android.util.Base64.NO_WRAP) : null);
        });
    }

    private static double number(Map<?, ?> args, String key) {
        return args.get(key) instanceof Number n ? n.doubleValue() : Double.NaN;
    }

    private void keepFindCache() {
        long now = SystemClock.elapsedRealtime();
        findUsed = now;
        container.postDelayed(() -> {
            if (findUsed == now) findCache = null;
        }, FIND_CACHE_MS);
    }

    private void endPick() {
        Consumer<String> done = pickDone;
        if (done != null) done.accept("");
    }

    private boolean transferCommand(String name, Map<?, ?> args) {
        if (!name.startsWith("download")) return false;
        Downloads.Transfer transfer = Downloads.find(Prompts.text(args, "id"));
        if (transfer == null) return true;
        switch (name) {
            case "downloadPause" -> transfer.pause();
            case "downloadResume" -> transfer.resume();
            case "downloadCancel" -> transfer.cancel();
            case "downloadKeep" -> {
                if (Boolean.TRUE.equals(args.get("keep"))) {
                    transfer.keep();
                } else {
                    transfer.cancel();
                }
            }
            default -> {
                return false;
            }
        }
        return true;
    }

    private static Map<String, Integer> parseLevels(Object value) {
        if (!(value instanceof Map<?, ?> map)) return Map.of();
        Map<String, Integer> parsed = new HashMap<>();
        for (Map.Entry<?, ?> entry : map.entrySet()) {
            if (!(entry.getKey() instanceof String host)) continue;
            String key = DEFAULT_LEVEL_KEY.equals(host) ? host : normalHost(host);
            if (DEFAULT_LEVEL_KEY.equals(key) && !DEFAULT_LEVEL_KEY.equals(host)) continue;
            parsed.put(key, Native.level(entry.getValue()));
        }
        return Map.copyOf(parsed);
    }

    private static String normalHost(String host) {
        String lower = host.toLowerCase(Locale.ROOT);
        return lower.endsWith(".") ? lower.substring(0, lower.length() - 1) : lower;
    }

    private boolean browseRefuses(String url) {
        if (!browse || Native.browseMayLoad(url, levelFor(url))) return false;
        block(url, "nav_policy");
        return true;
    }

    private int levelFor(String url) {
        String host = url == null ? null : Uri.parse(url).getHost();
        Integer site = host == null ? null : levels.get(normalHost(host));
        if (site != null) return site;
        Integer fallback = levels.get(DEFAULT_LEVEL_KEY);
        return fallback == null ? level : fallback;
    }

    private int loadLevel(String url) {
        int now = levelFor(url);
        return remade == null ? now : Native.remadeLevel(remade.level(), remade.own(), now);
    }

    private void apply() {
        applyPosted = false;
        if (destroyed) return;
        if (!browse && !UNSENT.isEmpty()) {
            List<Map<String, Object>> held = new ArrayList<>(UNSENT);
            UNSENT.clear();
            for (Map<String, Object> data : held) emitMap("download", data);
        }
        boolean moved = !Objects.equals(store, builtStore);
        if (web != null && (moved || dark != builtDark && !retheme())) {
            rebuildOnCurrentPage(false);
        }
        if (web == null) {
            if (!build()) return;
        }
        if (sslStale) {
            sslStale = false;
            web.clearSslPreferences();
        }
        web.getSettings().setSafeBrowsingEnabled(safeBrowsing);
        if (active) {
            web.onResume();
        } else {
            web.onPause();
        }
        applyContent();
        extensions.apply();
        if (loadUrl != null && !Objects.equals(loadSeq, appliedSeq)) {
            appliedSeq = loadSeq;
            if (skipCache) web.getSettings().setCacheMode(WebSettings.LOAD_NO_CACHE);
            skipCache = false;
            shellLoad(loadUrl, loadOpener, loadFile);
        }
    }

    private int floating(boolean dark) {
        int theme = dark ? android.R.style.Theme_Material_NoActionBar : android.R.style.Theme_Material_Light_NoActionBar;
        TypedArray attrs = new ContextThemeWrapper(context.getContext(), theme).obtainStyledAttributes(new int[] {android.R.attr.colorBackgroundFloating});
        try {
            return attrs.getColor(0, android.graphics.Color.WHITE);
        } finally {
            attrs.recycle();
        }
    }

    void park() {
        if (web == null || loadUrl == null || web.getProgress() < 100 || viewLevel == Native.LOCKDOWN) return;
        PageView view = web;
        String name = profileName;
        Parked page = new Parked(view, view.getUrl(), builtStore, name, javaScriptOn, viewLevel);
        view.onPause();
        view.setWebChromeClient(null);
        view.setWebViewClient(new Frozen());
        destroyed = true;
        profileName = null;
        web = null;
        tearDown();
        pageHolder.removeView(view);
        pull.setPage(null);
        dropParked();
        parked = page;
        Host.MAIN.postDelayed(() -> {
            if (parked == page) dropParked();
        }, PARKED_MS);
    }

    private static void dropParked() {
        Parked page = parked;
        parked = null;
        if (page == null) return;
        page.view().destroy();
        Stores.detach(page.profile());
    }

    private Parked adoptable(String name) {
        Parked page = parked;
        boolean wanted = loadAdopt;
        loadAdopt = false;
        if (!wanted || Objects.equals(loadSeq, appliedSeq) || page == null || page.url() == null || !page.url().equals(loadUrl) || !page.url().equals(page.view().getUrl()) || levelFor(page.url()) > page.viewLevel() || !Objects.equals(page.store(), store) || !Objects.equals(page.profile(), name)) return null;
        parked = null;
        return page;
    }

    private boolean build() {
        tearDown();
        String name = Stores.profileName(store);
        if (name == null) {
            emit("failed", "url", loadUrl == null ? "" : loadUrl, "message", "This profile's data store is not available here");
            return false;
        }
        Parked adopted = adoptable(name);
        PageView view = adopted != null ? adopted.view() : new PageView(new ContextThemeWrapper(context.getContext(), theme(dark)), noPersonalizedLearning);
        view.setAssistantMenu(() -> assistantMenu, this::askSelection);
        view.setSnippetMenu(() -> emit("insertSnippet"));
        view.setExtensionMenu(new PageView.ExtensionMenu() {
            private Map<String, Object> ctx;

            @Override
            public JSONArray groups() {
                ctx = menuContext(null, null, view.getHitTestResult().getType() == WebView.HitTestResult.EDIT_TEXT_TYPE, true);
                return extensionGroups(ctx);
            }

            @Override
            public void choose(String install, String id) {
                if (ctx != null) chooseExtension(install, id, ctx);
            }
        });
        builtDark = dark;
        if (adopted == null) Stores.attach(view, name);
        configure(view, name);
        pageHolder.addView(view, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        pull.setPage(view);
        web = view;
        profileName = name;
        builtStore = store;
        ruleStore = store;
        translation = new Translation.World(view);
        extensions = new Extensions(view, new Extensions.Owner() {
            @Override
            public String tab() {
                return tab;
            }

            @Override
            public String store() {
                return builtStore;
            }

            @Override
            public boolean runs() {
                return level != Native.LOCKDOWN && viewLevel != Native.LOCKDOWN && javaScriptOn;
            }

            @Override
            public void frame(Map<String, Object> request) {
                emitMap("extensionFrame", request);
            }

            @Override
            public void message(String world, long frame, String origin, String json) {
                emit("extensionMessage", "world", world, "frame", frame, "origin", origin, "json", json);
            }
        });
        viewLevel = adopted == null ? level : Math.max(adopted.viewLevel(), levelFor(adopted.url()));
        applyDebugging();
        appliedSeq = null;
        if (adopted != null) {
            javaScriptOn = javaScriptOn && adopted.javaScriptOn() && viewLevel != Native.LOCKDOWN;
            view.getSettings().setJavaScriptEnabled(javaScriptOn);
            appliedSeq = loadSeq;
            top = new Page(adopted.url(), viewLevel, levelFor(adopted.url()), null);
            emitPage("committed", view, adopted.url());
            emitPage("finished", view, adopted.url());
        }
        Hooks.log("tab " + tab + " web view on store " + (name.isEmpty() ? "process default" : name) + (adopted != null ? ", moved from the mini window" : ""));
        return true;
    }

    /** WebView debugging is one switch for the whole process, so it stays off while any page is at Lockdown. */
    private static void applyDebugging() {
        boolean wanted = false;
        for (TarnWebView view : LIVE) {
            if (view.viewLevel == Native.LOCKDOWN) {
                wanted = false;
                break;
            }
            wanted |= view.inspectable;
        }
        WebView.setWebContentsDebuggingEnabled(wanted);
    }

    private void configure(PageView view, String name) {
        WebView.setWebContentsDebuggingEnabled(false);
        WebSettings settings = view.getSettings();
        javaScriptOn = level != Native.LOCKDOWN;
        settings.setJavaScriptEnabled(javaScriptOn);
        settings.setJavaScriptCanOpenWindowsAutomatically(false);
        settings.setSupportMultipleWindows(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setGeolocationEnabled(true);
        settings.setSupportZoom(true);
        settings.setBuiltInZoomControls(true);
        settings.setDisplayZoomControls(false);
        settings.setUseWideViewPort(true);
        settings.setLoadWithOverviewMode(true);
        settings.setTextZoom(textZoom);
        settings.setSafeBrowsingEnabled(safeBrowsing);
        CookieManager cookies = Stores.cookies(name);
        if (cookies != null) cookies.setAcceptThirdPartyCookies(view, false);
        view.setWebViewClient(new Client());
        view.setWebChromeClient(new Chrome());
        if (WebViewFeature.isFeatureSupported(WebViewFeature.DOWNLOAD_FAVICONS_ENABLED)) {
            WebSettingsCompat.setDownloadFaviconsEnabled(settings, false);
        }
        view.setDownloadListener(this::download);
        view.setOnCreateContextMenuListener((menu, target, info) -> {
            linkMenu(menu, view);
            extensionMenu(menu, view);
        });
        int slop = ViewConfiguration.get(view.getContext()).getScaledTouchSlop();
        view.setOnTouchListener((touched, event) -> {
            pinched(view, event);
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    downX = event.getX();
                    downY = event.getY();
                    holding = true;
                    dragged = false;
                    emit("pressed");
                    break;
                case MotionEvent.ACTION_MOVE:
                    if (Math.hypot(event.getX() - downX, event.getY() - downY) > slop) dragged = true;
                    break;
                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_CANCEL:
                    holding = false;
                    releasedAt = SystemClock.elapsedRealtime();
                    break;
                default:
                    break;
            }
            return false;
        });
        view.setOnScrollChangeListener((scrolling, x, y, oldX, oldY) -> scrolled(y / scrolling.getResources().getDisplayMetrics().density, !scrolling.canScrollVertically(1)));
        view.setFindListener((activeMatch, matches, done) -> {
            if (!done) return;
            if (matches > 0) {
                emit("found", "matched", matches, "current", activeMatch + 1);
            } else {
                emit("found", "matched", 0);
            }
        });
    }

    /** Sends {@code browser_core::gesture::PINCH_EVENT} for a two-finger pinch that began at a zoomable page's minimum zoom; the page still gets every touch. */
    @SuppressWarnings("deprecation")
    private void pinched(WebView view, MotionEvent event) {
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_POINTER_DOWN) {
            pinchArmed = event.getPointerCount() == 2 && view.canZoomIn() && !view.canZoomOut();
            pinchFrom = pinchArmed ? span(event) : 0;
            pinchTo = pinchFrom;
        } else if (action == MotionEvent.ACTION_MOVE && pinchArmed && event.getPointerCount() == 2) {
            pinchTo = span(event);
        } else if (action == MotionEvent.ACTION_POINTER_UP) {
            if (pinchArmed && event.getPointerCount() == 2 && pinchFrom > 0 && !view.canZoomOut()) emit("pinched", "scale", pinchTo / pinchFrom);
            pinchArmed = false;
        } else if (action == MotionEvent.ACTION_CANCEL) {
            pinchArmed = false;
        }
    }

    private static double span(MotionEvent event) {
        return Math.hypot(event.getX(0) - event.getX(1), event.getY(0) - event.getY(1));
    }

    private void tearDown() {
        prompts.declineAll();
        jsDialogOpen = false;
        endPick();
        for (ScriptHandler handler : contentScripts) handler.remove();
        contentScripts.clear();
        appliedContent = null;
        findCache = null;
        if (extensions != null) extensions.clear();
        extensions = null;
        if (translation != null) translation.clear();
        translation = null;
        ruleStore = null;
        if (web == null) return;
        PageView old = web;
        web = null;
        pull.setPage(null);
        pull.setRefreshing(false);
        pageHolder.removeView(old);
        old.destroy();
        Stores.detach(profileName);
        profileName = null;
        builtStore = null;
        top = null;
        pending = null;
        upgraded.clear();
    }

    private void setJavaScript(int action) {
        javaScriptOn = action == Native.CONTINUE_JS;
        web.getSettings().setJavaScriptEnabled(javaScriptOn);
    }

    private boolean admitPopup(long now) {
        return admit(popups, POPUP_BURST, now);
    }

    /** A pop-up or a link the user opened in a new tab, beside the page with {@code split} or in a peek, after the pop-up checks. */
    private void openPopup(String url, boolean link, boolean split, boolean byPage, boolean peek) {
        Page from = top;
        if (url == null || destroyed || !passesNavPolicy(url, Native.POPUP, from == null ? null : from.url())) return;
        if (isWeb(url) && Native.intoPrivateNetwork(url, from == null ? null : from.url(), false,
                Math.max(levelFor(url), viewLevel))) {
            refusedUrl = url;
            emit("blocked", "url", url, "reason", "shield", "popup", true);
            emit("shielded", "kind", "local_network", "url", url);
            return;
        }
        emit("popup", "url", url, "link", link, "split", split, "page", byPage, "peek", peek);
    }

    /** A link's long-press menu: Open Link in New Tab, Open Link in Split View where the layout shows splits, and Peek. */
    private void linkMenu(ContextMenu menu, WebView view) {
        int type = view.getHitTestResult().getType();
        if (profileName == null || (type != WebView.HitTestResult.SRC_ANCHOR_TYPE && type != WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE)) return;
        // WebView fills the reply with the pressed link before it returns; the main looper handles it only after this.
        Message reply = Host.MAIN.obtainMessage();
        view.requestFocusNodeHref(reply);
        String url = reply.getData().getString("url");
        if (url == null || url.isEmpty()) return;
        menu.add("Open Link in New Tab").setOnMenuItemClickListener(item -> openLink(url, false, false));
        if (splitLinks) menu.add("Open Link in Split View").setOnMenuItemClickListener(item -> openLink(url, true, false));
        menu.add("Peek").setOnMenuItemClickListener(item -> openLink(url, false, true));
    }

    /** Where a menu opened, as `MenuContext::from_json` reads it; the selection's text is read once an entry is chosen. */
    private Map<String, Object> menuContext(String link, String src, boolean editable, boolean selection) {
        Page page = top;
        Map<String, Object> ctx = new LinkedHashMap<>();
        ctx.put("page", page == null ? null : page.url());
        ctx.put("link", link);
        ctx.put("src", src);
        ctx.put("media", src == null ? null : "image");
        ctx.put("selection", selection ? "" : null);
        ctx.put("editable", editable);
        return ctx;
    }

    private JSONArray extensionGroups(Map<String, Object> ctx) {
        if (locked()) return new JSONArray();
        try {
            return new JSONArray(Native.extensionMenu(extensionMenu, new JSONObject(ctx).toString()));
        } catch (JSONException e) {
            return new JSONArray();
        }
    }

    /** The long-press menu's extension entries: a submenu per extension, its entries indented below their parents. */
    private void extensionMenu(ContextMenu menu, WebView view) {
        if (profileName == null) return;
        WebView.HitTestResult hit = view.getHitTestResult();
        int type = hit.getType();
        String link = type == WebView.HitTestResult.SRC_ANCHOR_TYPE ? hit.getExtra() : null;
        boolean image = type == WebView.HitTestResult.IMAGE_TYPE || type == WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE;
        if (type == WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE) {
            Message reply = Host.MAIN.obtainMessage();
            view.requestFocusNodeHref(reply);
            link = reply.getData().getString("url");
        }
        Map<String, Object> ctx = menuContext(link, image ? hit.getExtra() : null, type == WebView.HitTestResult.EDIT_TEXT_TYPE, false);
        JSONArray groups = extensionGroups(ctx);
        for (int g = 0; g < groups.length(); g++) {
            JSONObject group = groups.optJSONObject(g);
            JSONArray rows = group == null ? null : group.optJSONArray("rows");
            if (rows == null) continue;
            android.view.SubMenu sub = menu.addSubMenu(group.optString("title"));
            for (int r = 0; r < rows.length(); r++) {
                JSONObject row = rows.optJSONObject(r);
                if (row == null) continue;
                MenuItem item = sub.add(row.optString("title"));
                item.setEnabled(row.optBoolean("enabled"));
                if (row.optBoolean("checkable")) item.setCheckable(true).setChecked(row.optBoolean("checked"));
                String install = row.optString("install");
                String id = row.isNull("id") ? null : row.optString("id");
                if (id != null) item.setOnMenuItemClickListener(chosen -> chooseExtension(install, id, ctx));
            }
        }
    }

    /** The shell hears the chosen entry; over a selection, with its text and the page it was read from. */
    private boolean chooseExtension(String install, String id, Map<String, Object> ctx) {
        Page page = top;
        if (locked()) return true;
        if (ctx.get("selection") == null) {
            emit("extensionMenu", "install", install, "id", id, "ctx", ctx);
            return true;
        }
        String url = page == null ? "" : page.url();
        runAsync(page == null ? null : Native.selectedTextScript(), SCRIPT_WAIT_MS, text -> {
            Map<String, Object> read = new LinkedHashMap<>(ctx);
            read.put("selection", Native.selectionAnswer(text));
            emit("extensionMenu", "install", install, "id", id, "ctx", read, "url", url);
        });
        return true;
    }

    private boolean openLink(String url, boolean split, boolean peek) {
        if (admitPopup(SystemClock.elapsedRealtime())) {
            openPopup(url, true, split, false, peek);
        } else {
            Page page = top;
            if (page != null) emit("shielded", "kind", "popup", "url", page.url());
        }
        return true;
    }

    private static boolean admit(ArrayDeque<Long> recent, int max, long now) {
        while (!recent.isEmpty() && now - recent.peekFirst() >= BURST_WINDOW_MS) recent.pollFirst();
        if (recent.size() >= max) return false;
        recent.addLast(now);
        return true;
    }

    private boolean leavesJavaScriptOff(int action) {
        return !javaScriptOn && action == Native.CONTINUE_JS && (top != null || pending != null);
    }

    private static int theme(boolean dark) {
        return dark ? android.R.style.Theme_Material_NoActionBar : android.R.style.Theme_Material_Light_NoActionBar;
    }

    private boolean retheme() {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.ALGORITHMIC_DARKENING)) return false;
        web.getContext().getTheme().applyStyle(theme(dark), true);
        WebSettings settings = web.getSettings();
        boolean allowed = WebSettingsCompat.isAlgorithmicDarkeningAllowed(settings);
        WebSettingsCompat.setAlgorithmicDarkeningAllowed(settings, !allowed);
        WebSettingsCompat.setAlgorithmicDarkeningAllowed(settings, allowed);
        builtDark = dark;
        PageView view = web;
        boolean wanted = dark;
        if (javaScriptOn) view.evaluateJavascript("matchMedia('(prefers-color-scheme: dark)').matches", result -> {
            if (web == view && builtDark == wanted && String.valueOf(!wanted).equals(result)) rebuildOnCurrentPage(false);
        });
        return true;
    }

    private void rebuildOnCurrentPage(boolean processEnded) {
        Page current = top;
        if (current != null && Objects.equals(loadSeq, appliedSeq)) {
            loadUrl = current.url();
            remade = new Page(loadUrl, Math.max(current.level(), viewLevel), current.own(), null);
            // A router's own name never counts as a local page, so such a page is no opener of itself,
            // except after its process ended: that reload does not count as the user's (S10).
            boolean opens = isWeb(loadUrl) && (processEnded || !Native.intoPrivateNetwork(loadUrl, loadUrl, false, loadLevel(loadUrl)));
            loadOpener = opens ? loadUrl : null;
            loadFile = isFile(loadUrl) && fileFolder != null;
        }
        tearDown();
        appliedSeq = null;
    }

    private boolean rebuildKeeping(int keptLevel) {
        Object seq = appliedSeq;
        if (!build()) return false;
        viewLevel = keptLevel;
        applyContent();
        extensions.apply();
        appliedSeq = seq;
        applyDebugging();
        if (active) {
            web.onResume();
        } else {
            web.onPause();
        }
        return true;
    }

    private boolean storeLink(String target) {
        String id = Native.storeInstall(target);
        if (id == null) return false;
        emit("storeInstall", "id", id);
        return true;
    }

    private void shellLoad(String target, String opener, boolean file) {
        refusedUrl = null;
        if (opener == null && storeLink(target)) return;
        boolean fileLoad = file && opener == null && isFile(target);
        if (!passesNavPolicy(target, fileLoad ? Native.FILE_OPEN : opener == null ? Native.TYPED : Native.POPUP, opener)) return;
        if (listed(target, true, false)) return;
        int site = loadLevel(target);
        if (opener != null && isWeb(target) && Native.intoPrivateNetwork(target, opener, false, site)) {
            blockLocal(target);
            return;
        }
        if (Native.levelAction(target, site, viewLevel, true) == Native.REBUILD) viewLevel = site;
        int action = Native.levelAction(target, site, viewLevel, true);
        if (action == Native.BLOCK_INSECURE) {
            blockInsecure(target, true);
            return;
        }
        String allowed = documentVerdict(target, site, true);
        if (allowed == null) return;
        if (leavesJavaScriptOff(action)) {
            if (!rebuildKeeping(viewLevel)) return;
            if (!allowed.equals(target)) upgraded.add(allowed);
        }
        setJavaScript(action);
        startNavigation(allowed, site, opener == null, opener, true);
        fileAccess(fileLoad ? allowed : null);
        web.loadUrl(allowed);
    }

    private void fileAccess(String fileUrl) {
        fileFolder = fileUrl == null ? null : folder(fileUrl);
        web.getSettings().setAllowFileAccess(fileFolder != null);
    }

    private static String folder(String url) {
        String path = Uri.parse(url).getPath();
        File parent = path == null ? null : new File(path).getParentFile();
        try {
            return parent == null ? null : parent.getCanonicalPath() + File.separator;
        } catch (IOException e) {
            return null;
        }
    }

    private boolean inFileFolder(String url) {
        String folder = fileFolder;
        String path = Uri.parse(url).getPath();
        if (folder == null || path == null) return false;
        try {
            return new File(path).getCanonicalPath().startsWith(folder);
        } catch (IOException e) {
            return false;
        }
    }

    private static boolean isFile(String url) {
        return "file".equals(Uri.parse(url).getScheme());
    }

    private void startNavigation(String url, int site, boolean userStarted, String from, boolean shell) {
        startNavigation(url, site, levelFor(url), userStarted, from, shell);
    }

    private void startNavigation(String url, int site, int own, boolean userStarted, String from, boolean shell) {
        synchronized (navigation) {
            pending = url == null ? null : new Page(url, site, own, from);
            shellNavigation = userStarted && url != null;
            shellLoaded = shell && url != null;
            pendingStarted = false;
        }
    }

    private String origin() {
        Page next = pending;
        if (next != null) return next.from();
        Page current = top;
        return current == null ? null : current.url();
    }

    private void endNavigation() {
        synchronized (navigation) {
            pending = null;
            shellNavigation = false;
            shellLoaded = false;
            pendingStarted = false;
        }
    }

    private boolean passesNavPolicy(String target, int source, String from) {
        int decision = Native.decide(target, source);
        if (decision == Native.PROMPT) {
            emit("external", "url", target, "origin", origin(from));
            return false;
        }
        if (decision != Native.ALLOW) {
            block(target, "nav_policy");
            return false;
        }
        return true;
    }

    private String documentVerdict(String target, int site, boolean user) {
        if (!isWeb(target)) return target;
        int verdict = Native.stricter(Native.verdict(target, target, Native.MAIN_FRAME, site),
                extensionVerdict(target, target, site, Native.MAIN_FRAME));
        if (verdict == Native.VERDICT_BLOCK) {
            block(target, "shield");
            return null;
        }
        if (verdict == Native.VERDICT_MAKE_HTTPS) {
            String secure = "https" + target.substring("http".length());
            if (!upgraded.add(secure)) {
                blockInsecure(target, user);
                return null;
            }
            Hooks.log("upgraded " + target + " -> " + secure);
            emit("shielded", "kind", "https_upgrade", "url", secure);
            return secure;
        }
        return target;
    }

    private static boolean isWeb(String url) {
        String scheme = Uri.parse(url).getScheme();
        return "http".equals(scheme) || "https".equals(scheme);
    }

    private boolean pageNavigation(String target, boolean redirect) {
        Page current = top;
        String from = redirect ? origin() : current == null ? null : current.url();
        if (!passesNavPolicy(target, Native.LINK, from)) return false;
        if (listed(target, false, false)) return false;
        int site = levelFor(target);
        int action = Native.levelAction(target, site, viewLevel, false);
        if (action == Native.BLOCK_INSECURE) {
            block(target, "https_only");
            return false;
        }
        boolean userStarted = redirect && shellNavigation;
        int pageLevel = Math.max(site, viewLevel);
        if (isWeb(target) && Native.intoPrivateNetwork(target, from, userStarted, pageLevel)) {
            blockLocal(target);
            return false;
        }
        String allowed = documentVerdict(target, pageLevel, false);
        if (allowed == null) return false;
        setJavaScript(leavesJavaScriptOff(action) ? Native.CONTINUE_NO_JS : action);
        fileAccess(null);
        viewLevel = pageLevel;
        if (!allowed.equals(target)) {
            startNavigation(allowed, pageLevel, userStarted, from, false);
            web.loadUrl(allowed);
            return false;
        }
        startNavigation(target, pageLevel, userStarted, from, false);
        return true;
    }

    private void step(int offset) {
        if (!web.canGoBackOrForward(offset)) return;
        String url = historyUrl(offset);
        if (url == null) return;
        Page current = top;
        if (current != null && withoutFragment(url).equals(withoutFragment(current.url()))) {
            startNavigation(url, current.level(), current.own(), true, current.url(), false);
            web.goBackOrForward(offset);
            return;
        }
        if (listed(url, true, false)) return;
        int site = levelFor(url);
        if (isWeb(url)) {
            int verdict = Native.stricter(Native.verdict(url, url, Native.MAIN_FRAME, site),
                    extensionVerdict(url, url, site, Native.MAIN_FRAME));
            if (verdict == Native.VERDICT_BLOCK) {
                block(url, "shield");
                return;
            }
            if (verdict != Native.VERDICT_ALLOW) {
                blockInsecure(url, true);
                return;
            }
        }
        viewLevel = site;
        int action = Native.levelAction(url, site, site, true);
        if (leavesJavaScriptOff(action)) {
            if (!rebuildKeeping(site)) return;
            setJavaScript(action);
            startNavigation(url, site, true, null, false);
            fileAccess(isFile(url) ? url : null);
            web.loadUrl(url);
            return;
        }
        setJavaScript(action);
        startNavigation(url, site, true, current == null ? null : current.url(), false);
        fileAccess(isFile(url) ? url : null);
        web.goBackOrForward(offset);
    }

    private static String withoutFragment(String url) {
        int hash = url.indexOf('#');
        return hash < 0 ? url : url.substring(0, hash);
    }

    private void reload() {
        String url = web.getUrl();
        if (url == null) {
            if (loadUrl != null) {
                appliedSeq = null;
                apply();
            } else {
                pull.setRefreshing(false);
            }
            return;
        }
        Page current = top;
        int site = levelFor(url);
        startNavigation(url, current == null ? site : current.level(), current == null ? site : current.own(), true, url, false);
        fileAccess(isFile(url) ? url : null);
        web.reload();
    }

    private void readHistory(boolean back) {
        WebBackForwardList list = web.copyBackForwardList();
        List<Map<String, Object>> entries = new ArrayList<>();
        for (int n = 1; n <= HISTORY_SHOWN; n++) {
            WebHistoryItem item = list.getItemAtIndex(list.getCurrentIndex() + (back ? -n : n));
            if (item == null || item.getUrl() == null) break;
            Map<String, Object> entry = new LinkedHashMap<>();
            entry.put("url", item.getUrl());
            entry.put("title", item.getTitle() == null ? "" : item.getTitle());
            entries.add(entry);
        }
        emit("historyList", "back", back, "entries", entries);
    }

    private String historyUrl(int offset) {
        WebBackForwardList list = web.copyBackForwardList();
        WebHistoryItem item = list.getItemAtIndex(list.getCurrentIndex() + offset);
        return item == null ? null : item.getUrl();
    }

    private void find(String text, boolean backwards) {
        if (text == null || text.isEmpty()) {
            findText = "";
            web.clearMatches();
            emit("found", "matched", 0);
        } else if (text.equals(findText)) {
            web.findNext(!backwards);
        } else {
            findText = text;
            web.findAllAsync(text);
        }
    }

    /** Lays the page out at the container's size divided by {@code pageScale} and draws it scaled down to fit, as page zoom does on desktop. */
    private void applyPageScale() {
        int width = container.getWidth(), height = container.getHeight();
        ViewGroup.LayoutParams params = pull.getLayoutParams();
        boolean scaled = pageScale < 1f && width > 0 && height > 0;
        int w = scaled ? Math.round(width / pageScale) : ViewGroup.LayoutParams.MATCH_PARENT;
        int h = scaled ? Math.round(height / pageScale) : ViewGroup.LayoutParams.MATCH_PARENT;
        if (params.width != w || params.height != h) {
            params.width = w;
            params.height = h;
            pull.setLayoutParams(params);
        }
        float shown = scaled ? pageScale : 1f;
        pull.setPivotX(0f);
        pull.setPivotY(0f);
        pull.setScaleX(shown);
        pull.setScaleY(shown);
    }

    private void zoom(Object factor) {
        if (!(factor instanceof Number number)) return;
        textZoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, Math.round(number.floatValue() * 100)));
        web.getSettings().setTextZoom(textZoom);
    }

    /**
     * Runs the shell's scripts in the install's world, in the top frame and the subframes {@code frames} names;
     * the answer is {@code extensionScriptDone} with {@code results}, once.
     */
    private void runExtension(Map<?, ?> map) {
        String world = Prompts.text(map, "world");
        Object request = map.get("request");
        List<String> scripts = new ArrayList<>();
        if (map.get("scripts") instanceof List<?> list) for (Object item : list) if (item instanceof String script) scripts.add(script);
        List<String> subframes = new ArrayList<>();
        if (map.get("subframes") instanceof List<?> list) for (Object item : list) if (item instanceof String script) subframes.add(script);
        Set<Long> only = null;
        if (map.get("frames") instanceof List<?> ids) {
            only = new HashSet<>();
            for (Object id : ids) if (id instanceof Number number) only.add(number.longValue());
        }
        Consumer<List<List<Object>>> done = results -> emit("extensionScriptDone", "world", world, "request", request, "results", results);
        Page page = top;
        boolean runs = web != null && extensions != null && page != null && javaScriptOn
                && Math.max(levelFor(page.url()), viewLevel) != Native.LOCKDOWN && level != Native.LOCKDOWN;
        if (!runs) {
            done.accept(new ArrayList<>());
            return;
        }
        extensions.run(world, scripts, subframes, only, done);
    }

    /**
     * {@code downloads.download} of an extension, through the checks of a link the user saved; every hop
     * also as {@code Native.extensionDownloadAllowed} says. Its {@code download} events carry the request.
     */
    private void extensionDownload(Map<?, ?> map) {
        Object request = map.get("request");
        String asked = Prompts.text(map, "url");
        String name = Prompts.text(map, "name");
        Page page = top;
        int start = asked == null ? Native.LOCKDOWN : levelFor(asked);
        String url = asked == null ? null : Native.extensionDownloadUrl(asked, start);
        Consumer<Map<String, Object>> answer = data -> {
            data.put("request", request);
            deliver(this, data);
        };
        if (web == null || url == null) {
            Map<String, Object> failed = new LinkedHashMap<>();
            failed.put("id", "x" + SystemClock.elapsedRealtimeNanos());
            failed.put("state", "failed");
            failed.put("name", name == null ? "" : name);
            failed.put("message", "this address cannot be downloaded.");
            Host.onMain(() -> answer.accept(failed));
            return;
        }
        String cookies = null;
        CookieManager manager = profileName == null ? null : Stores.cookies(profileName);
        String host = Uri.parse(url).getHost();
        boolean sameHost = page != null && host != null && host.equalsIgnoreCase(Uri.parse(page.url()).getHost());
        if (manager != null && sameHost) cookies = manager.getCookie(url);
        Downloads.Request download = new Downloads.Request(url, web.getSettings().getUserAgentString(), null, null,
                page == null ? null : page.url(), page == null ? level : page.level(), cookies, name, start, this::levelFor);
        Downloads.start(context.getContext(), admit(downloads, DOWNLOAD_BURST, SystemClock.elapsedRealtime()), download, sortDownloads, data -> {
            if ("finished".equals(data.get("state"))) {
                data.put("url", withoutCredentials(url));
                data.put("quarantined", false);
            }
            answer.accept(data);
        });
    }

    private void download(String url, String userAgent, String disposition, String mime, long length) {
        Page next = pending;
        if (next != null && url.equals(next.url())) endNavigation();
        if (authRedirect != null || browse) return;
        Page page = top;
        String cookies = null;
        CookieManager manager = profileName == null ? null : Stores.cookies(profileName);
        String host = Uri.parse(url).getHost();
        boolean sameHost = page != null && host != null && host.equalsIgnoreCase(Uri.parse(page.url()).getHost());
        if (manager != null && isWeb(url) && sameHost) cookies = manager.getCookie(url);
        Downloads.Request request = new Downloads.Request(url, userAgent, disposition, mime,
                page == null ? null : page.url(), page == null ? level : page.level(), cookies, null, 0, null);
        // Refused non-web downloads fail in Downloads.start without using the tab's budget.
        boolean admitted = !isWeb(url) || admit(downloads, DOWNLOAD_BURST, SystemClock.elapsedRealtime());
        Downloads.start(context.getContext(), admitted, request, sortDownloads, data -> {
            if ("finished".equals(data.get("state"))) {
                data.put("url", withoutCredentials(url));
                data.put("quarantined", false);
            }
            deliver(this, data);
        });
    }

    static void extensionScriptsChanged(String store) {
        for (TarnWebView view : LIVE) {
            if (view.extensions != null && Objects.equals(view.builtStore, store)) view.extensions.apply();
        }
    }

    private int extensionVerdict(String url, String top, int pageLevel, int kind) {
        return extensionVerdict(url, top, pageLevel, null, kind);
    }

    private int extensionVerdict(String url, String top, int pageLevel, Page next, int kind) {
        String rules = ruleStore;
        return rules == null ? Native.VERDICT_ALLOW : Native.extensionVerdict(rules, url, top, Math.max(pageLevel, viewLevel),
                next == null ? null : next.url(), next == null ? 0 : Math.max(next.level(), viewLevel), kind);
    }

    private static void deliver(TarnWebView from, Map<String, Object> data) {
        TarnWebView target = from.destroyed ? LIVE.stream().filter(v -> !v.browse).findFirst().orElse(null) : from;
        if (target == null) {
            UNSENT.add(data);
        } else {
            target.emitMap("download", data);
        }
    }

    private void blockLocal(String url) {
        block(url, "local_network");
        emit("shielded", "kind", "local_network", "url", url);
    }

    /** {@code popup}: a window the page asked for, refused while this view's own load goes on. */
    private boolean listed(String url, boolean fromShell, boolean popup) {
        String category = isWeb(url) ? Native.listed(url, fromShell, siteExceptions) : null;
        if (category == null) return false;
        emit("blocked", "url", url, "reason", "listed", "category", category, "popup", popup);
        emit("shielded", "kind", "listed", "url", url);
        if (!popup) {
            refusedUrl = url;
            emit("stopped");
        }
        return true;
    }

    private void block(String url, String reason) {
        refusedUrl = url;
        emit("blocked", "url", url, "reason", reason);
        emit("stopped");
    }

    private void blockInsecure(String url, boolean user) {
        refusedUrl = url;
        emit("blocked", "url", url, "reason", "https_only", "user", user);
        emit("stopped");
    }

    /**
     * A sign-in sheet cancels every request to its extension's redirect host before it is made
     * ({@code router::auth_stops}); a main-frame one is reported ({@code authStop}) for the core to judge.
     */
    private boolean authStopped(String url, boolean mainFrame) {
        String redirect = authRedirect;
        if (redirect == null || !Native.authStops(redirect, url)) return false;
        if (mainFrame) emit("authStop", "url", url);
        return true;
    }

    private void scrolled(float y, boolean end) {
        long now = SystemClock.elapsedRealtime();
        if (!(dragged && (holding || (now - releasedAt <= FLING_MS && now - userScrolledAt <= FLING_GAP_MS)))) return;
        userScrolledAt = now;
        boolean due = Float.isNaN(scrolledY)
            || (y != scrolledY && (now - scrolledAt >= SCROLL_EVERY_MS || (y <= AT_TOP && scrolledY > AT_TOP) || (end && !scrolledEnd)));
        if (!due) return;
        scrolledY = y;
        scrolledEnd = end;
        scrolledAt = now;
        emit("scrolled", "y", (double) y, "end", end);
    }

    private void emit(String event, Object... pairs) {
        Map<String, Object> data = new LinkedHashMap<>();
        for (int i = 0; i + 1 < pairs.length; i += 2) data.put((String) pairs[i], pairs[i + 1]);
        emitMap(event, data);
    }

    private void emitMap(String event, Map<String, Object> data) {
        Host.onMain(() -> {
            if (destroyed) return;
            if (ENDS_PULL.contains(event)) pull.setRefreshing(false);
            if (Hooks.LOGS) Hooks.log("tab " + tab + " event " + event + " " + (data.containsKey("png") ? data.keySet() : data));
            context.emit(event, data);
        });
    }

    private void emitPage(String event, WebView view, String url) {
        emit(event, "url", url, "title", String.valueOf(view.getTitle()),
                "canGoBack", view.canGoBack(), "canGoForward", view.canGoForward());
    }

    private void emitSameDocument(WebView view, String url) {
        emit("committed", "url", url, "title", String.valueOf(view.getTitle()),
                "canGoBack", view.canGoBack(), "canGoForward", view.canGoForward(), "sameDocument", true);
    }

    private static byte[] leafDer(SslCertificate certificate) {
        if (certificate == null) return null;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            try {
                java.security.cert.X509Certificate x509 = certificate.getX509Certificate();
                return x509 == null ? null : x509.getEncoded();
            } catch (java.security.cert.CertificateEncodingException e) {
                return null;
            }
        }
        // Before API 29 the DER is only reachable through the saved state's "x509-certificate" bytes.
        Bundle state = SslCertificate.saveState(certificate);
        return state == null ? null : state.getByteArray("x509-certificate");
    }

    private static String hex(byte[] bytes) {
        StringBuilder out = new StringBuilder(bytes.length * 2);
        for (byte b : bytes) out.append(Character.forDigit((b >> 4) & 0xf, 16)).append(Character.forDigit(b & 0xf, 16));
        return out.toString();
    }

    private static String withoutCredentials(String url) {
        Uri uri = Uri.parse(url);
        String user = uri.getEncodedUserInfo();
        return user == null ? url : url.replaceFirst(java.util.regex.Pattern.quote(user + "@"), "");
    }

    private static boolean sameSchemeAndPort(String a, String b) {
        Uri first = Uri.parse(a);
        Uri second = Uri.parse(b);
        return Objects.equals(first.getScheme(), second.getScheme()) && first.getPort() == second.getPort();
    }

    private static boolean sameHostAndPort(String a, String b) {
        Uri first = Uri.parse(a);
        Uri second = Uri.parse(b);
        return first.getHost() != null && first.getHost().equalsIgnoreCase(second.getHost()) && tlsPort(first) == tlsPort(second);
    }

    private static int tlsPort(Uri uri) {
        return uri.getPort() == -1 ? 443 : uri.getPort();
    }

    private static String origin(String url) {
        if (url == null) return "";
        Uri uri = Uri.parse(url);
        if (uri.getScheme() == null || uri.getHost() == null) return "";
        return uri.getScheme() + "://" + uri.getHost() + (uri.getPort() == -1 ? "" : ":" + uri.getPort());
    }

    private void prompt(Prompts.Answer answer, Map<String, Object> data) {
        if (prompts.full()) {
            answer.answer(false, Map.of());
            return;
        }
        Map<String, Object> event = new LinkedHashMap<>();
        event.put("id", prompts.add(answer));
        event.putAll(data);
        emitMap("prompt", event);
    }

    static int kind(WebResourceRequest request) {
        if (request.isForMainFrame()) return Native.MAIN_FRAME;
        String accept = request.getRequestHeaders().getOrDefault("Accept", "");
        String path = request.getUrl().getPath() == null ? "" : request.getUrl().getPath();
        if (accept.startsWith("text/html")) return Native.SUB_FRAME;
        if (accept.startsWith("image/")) return Native.IMAGE;
        if (accept.startsWith("text/css")) return Native.STYLE_SHEET;
        if (path.endsWith(".js") || path.endsWith(".mjs")) return Native.SCRIPT;
        if (path.endsWith(".woff2") || path.endsWith(".woff") || path.endsWith(".ttf")) return Native.FONT;
        return Native.OTHER;
    }

    private static final class Frozen extends WebViewClient {
        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            return true;
        }

        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            return refused();
        }

        @Override
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            if (parked != null && parked.view() == view) dropParked();
            return true;
        }
    }

    private static WebResourceResponse refused() {
        return new WebResourceResponse("text/plain", "utf-8", 403, "Blocked",
                Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
    }

    private final class Client extends WebViewClient {
        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            String target = request.getUrl().toString();
            if (authStopped(target, request.isForMainFrame())) return true;
            if (request.isForMainFrame() && browseRefuses(target)) return true;
            if (!request.isForMainFrame()) return isWeb(target) && Native.listed(target, false, siteExceptions) != null;
            if (!request.isRedirect() && request.hasGesture() && storeLink(target)) return true;
            return !pageNavigation(target, request.isRedirect());
        }

        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            String target = request.getUrl().toString();
            if (request.isForMainFrame() && browseRefuses(target)) return refused();
            if (isFile(target)) return inFileFolder(target) ? null : refused();
            if (!isWeb(target)) return null;
            int kind = kind(request);
            if (authStopped(target, kind == Native.MAIN_FRAME)) return refused();
            if (kind == Native.MAIN_FRAME) {
                synchronized (navigation) {
                    return mainFrame(target);
                }
            }
            Page next = pending;
            Page current = top;
            long start = System.nanoTime();
            Page judge = current != null ? current : next;
            int verdict = Native.verdict(target, judge == null ? null : judge.url(), kind,
                    judge == null ? level : judge.level());
            Page coming = next != null && current != null && !next.url().equals(current.url()) ? next : null;
            if (coming != null) verdict = Native.stricter(verdict, Native.verdict(target, coming.url(), kind, coming.level()));
            if (judge != null) verdict = Native.stricter(verdict, extensionVerdict(target, judge.url(), judge.level(), coming, kind));
            Hooks.log("verdict=" + verdict + " us=" + (System.nanoTime() - start) / 1000 + " kind=" + kind
                    + " url=" + target + " top=" + (current == null ? null : current.url())
                    + " pending=" + (next == null ? null : next.url()));
            return verdict == Native.VERDICT_ALLOW ? null : refused();
        }

        private WebResourceResponse mainFrame(String target) {
            refusedFrame = null;
            Page next = pending;
            String reason = null;
            boolean expected = next != null && target.equals(next.url());
            int site = levelFor(target);
            int pageLevel = expected ? next.level() : Math.max(site, viewLevel);
            int verdict = Native.stricter(Native.verdict(target, target, Native.MAIN_FRAME, pageLevel),
                    extensionVerdict(target, target, pageLevel, Native.MAIN_FRAME));
            boolean userStarted = expected && shellNavigation;
            String from = expected ? next.from() : origin();
            if (verdict != Native.VERDICT_BLOCK && Native.intoPrivateNetwork(target, from, userStarted, pageLevel)) {
                verdict = Native.VERDICT_BLOCK;
                reason = "local_network";
                emit("shielded", "kind", "local_network", "url", target);
            }
            if (verdict == Native.VERDICT_ALLOW && listed(target, expected && (shellNavigation || shellLoaded), false)) {
                refusedFrame = target;
                return refused();
            }
            if (verdict == Native.VERDICT_ALLOW && !expected && javaScriptOn
                    && Native.levelAction(target, site, viewLevel, false) == Native.CONTINUE_NO_JS) {
                verdict = Native.VERDICT_BLOCK;
                reason = "rebuild";
            }
            if (verdict == Native.VERDICT_ALLOW && !expected) {
                pending = new Page(target, pageLevel, site, from);
                shellNavigation = false;
                shellLoaded = false;
            }
            Hooks.log("verdict=" + verdict + " main frame url=" + target + " pending=" + (next == null ? null : next.url()));
            if (verdict == Native.VERDICT_ALLOW) return null;
            if (reason == null) reason = verdict == Native.VERDICT_BLOCK ? "shield" : "https_only";
            block(target, reason);
            refusedFrame = target;
            return refused();
        }

        @Override
        public void onPageStarted(WebView view, String url, Bitmap favicon) {
            Hooks.log("started " + url);
            documentStarted = true;
            dragged = false;
            String answered = refusedFrame;
            refusedFrame = null;
            Page started = pending;
            if (url != null && started != null && url.equals(started.url())) pendingStarted = true;
            if (url != null && !url.equals(answered) && unseenListed(url)) {
                view.stopLoading();
                endNavigation();
                if (view.canGoBack()) view.goBack();
                else view.loadUrl("about:blank");
                return;
            }
            if (url == null || !url.equals(refusedUrl)) emit("started");
        }

        private boolean unseenListed(String url) {
            Page next = pending;
            if (next != null && url.equals(next.url())) return false;
            return listed(url, shellNavigation || shellLoaded, false);
        }

        @Override
        public void onPageCommitVisible(WebView view, String url) {
            if (url != null && url.equals(refusedUrl)) return;
            String hiding = url == null ? null : Native.hidingScript(url);
            if (hiding != null && javaScriptOn && Math.max(levelFor(url), viewLevel) != Native.LOCKDOWN) view.evaluateJavascript(hiding, null);
            Page current = top;
            if (pending == null && current != null && current.url().equals(url)) return;
            commit(view, url);
        }

        private void commit(WebView view, String url) {
            if (url != null && url.equals(refusedUrl)) return;
            synchronized (navigation) {
                Page next = pending;
                top = next != null ? next.at(url) : new Page(url, viewLevel, levelFor(url), null);
                pending = null;
                refusedUrl = null;
                shellNavigation = false;
                shellLoaded = false;
            }
            upgraded.clear();
            authAttempts.clear();
            findCache = null;
            prompts.newPage();
            endPick();
            documentStarted = false;
            emitPage("committed", view, url);
        }

        @Override
        public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {
            emit("history", "canGoBack", view.canGoBack(), "canGoForward", view.canGoForward());
            Page next = pending;
            Page current = top;
            if (next != null && next.url().equals(url)) {
                if (!isReload && !pendingStarted && current != null && !url.equals(current.url()) && withoutFragment(url).equals(withoutFragment(current.url()))) {
                    endNavigation();
                    top = current.at(url);
                    emitSameDocument(view, url);
                } else {
                    commit(view, url);
                }
                return;
            }
            if (next == null && current != null && url != null && !url.equals(current.url())
                    && !url.equals(refusedUrl)) {
                top = current.at(url);
                // No load started since the last commit: a fragment or history.pushState change.
                if (documentStarted) {
                    documentStarted = false;
                    emitPage("committed", view, url);
                } else {
                    emitSameDocument(view, url);
                }
            }
        }

        @Override
        public void onFormResubmission(WebView view, Message dontResend, Message resend) {
            pull.setRefreshing(false);
            super.onFormResubmission(view, dontResend, resend);
        }

        @Override
        public void onPageFinished(WebView view, String url) {
            documentStarted = false;
            view.getSettings().setCacheMode(WebSettings.LOAD_DEFAULT);
            if (url != null && url.equals(refusedUrl)) return;
            emitPage("finished", view, url);
        }

        @Override
        public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
            String message = String.valueOf(error.getDescription());
            if (request.isForMainFrame()) {
                endNavigation();
                documentStarted = false;
                refusedFrame = null;
                view.getSettings().setCacheMode(WebSettings.LOAD_DEFAULT);
            }
            if (request.isForMainFrame() && !message.contains("ERR_ABORTED")) {
                emit("failed", "url", request.getUrl().toString(), "message", message);
            }
        }

        @Override
        public void onReceivedSslError(WebView view, SslErrorHandler handler, SslError error) {
            String url = error.getUrl();
            byte[] leaf = leafDer(error.getCertificate());
            int site = Math.max(levelFor(url), viewLevel);
            if (leaf != null && Native.certAllowed(url, error.getPrimaryError(), leaf, certExceptions, site)) {
                handler.proceed();
                // WebView would remember it for the host on every port; the next connection is checked again.
                view.clearSslPreferences();
                return;
            }
            Page page = pending != null ? pending : top;
            handler.cancel();
            endNavigation();
            if (page == null || !sameHostAndPort(page.url(), url)) {
                emit("failed", "url", url, "message", "The site's certificate is not valid");
                return;
            }
            emit("certificate_error", "url", url, "primary", error.getPrimaryError(), "chain", leaf == null ? List.of() : List.of(hex(leaf)));
        }

        @Override
        public void onReceivedHttpAuthRequest(WebView view, HttpAuthHandler handler, String host, String realm) {
            Page page = pending != null ? pending : top;
            Page shown = top;
            if (page != null && shown != null && !sameSchemeAndPort(page.url(), shown.url())) {
                handler.cancel();
                return;
            }
            Uri pageUri = page == null ? null : Uri.parse(page.url());
            String samePort = pageUri == null || pageUri.getPort() == -1 ? "" : ":" + pageUri.getPort();
            String challenge = pageUri == null ? "" : pageUri.getScheme() + "://" + host + samePort + "/";
            String origin = origin(challenge);
            int failures = authAttempts.getOrDefault(origin, 0);
            if (page == null || !Native.mayAskCredentials(challenge, page.url(), failures)) {
                handler.cancel();
                return;
            }
            authAttempts.put(origin, failures + 1);
            Map<String, Object> data = new LinkedHashMap<>();
            data.put("kind", "credentials");
            data.put("origin", origin);
            data.put("realm", realm == null ? "" : realm);
            data.put("insecure", !challenge.startsWith("https:"));
            prompt((accept, args) -> {
                String user = Prompts.text(args, "user");
                String password = Prompts.text(args, "password");
                if (accept && user != null) {
                    handler.proceed(user, password == null ? "" : password);
                } else {
                    handler.cancel();
                }
            }, data);
        }

        @Override
        public void onReceivedClientCertRequest(WebView view, ClientCertRequest request) {
            Page page = pending != null ? pending : top;
            Page shown = top;
            String host = request.getHost();
            String challenge = "https://" + (host.contains(":") && !host.startsWith("[") ? "[" + host + "]" : host) + ":" + request.getPort() + "/";
            String origin = origin(challenge);
            boolean known = ClientCertificates.answered(builtStore, request);
            int failures = known ? 0 : authAttempts.getOrDefault(origin, 0);
            if (view != web || page == null || !known && !active || shown != null && !sameSchemeAndPort(page.url(), shown.url())
                    || !Native.mayAskCredentials(challenge, page.url(), failures)) {
                request.ignore();
                return;
            }
            if (!known) authAttempts.put(origin, failures + 1);
            ClientCertificates.choose(view, builtStore, request);
        }

        @Override
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            if (view != web) return true;
            rebuildOnCurrentPage(true);
            emit("crashed");
            return true;
        }
    }

    private class Chrome extends WebChromeClient {
        @Override
        public void onCloseWindow(WebView window) {
            if (window == web) emit("closed");
        }

        @Override
        public void onReceivedTitle(WebView view, String title) {
            emit("title", "title", title == null ? "" : title);
        }

        @Override
        public boolean onJsAlert(WebView view, String url, String message, JsResult result) {
            return dialog("alert", url, message, null, result, (accept, args) -> result.confirm());
        }

        @Override
        public boolean onJsConfirm(WebView view, String url, String message, JsResult result) {
            return dialog("confirm", url, message, null, result, (accept, args) -> {
                if (accept) {
                    result.confirm();
                } else {
                    result.cancel();
                }
            });
        }

        @Override
        public boolean onJsPrompt(WebView view, String url, String message, String value, JsPromptResult result) {
            return dialog("text", url, message, value, result, (accept, args) -> {
                String text = Prompts.text(args, "text");
                if (accept) {
                    result.confirm(text == null ? "" : text);
                } else {
                    result.cancel();
                }
            });
        }

        @Override
        public boolean onJsBeforeUnload(WebView view, String url, String message, JsResult result) {
            result.confirm();
            return true;
        }

        private boolean dialog(String kind, String url, String message, String value, JsResult result,
                               Prompts.Answer answer) {
            if (jsDialogOpen) {
                result.cancel();
                return true;
            }
            jsDialogOpen = true;
            Map<String, Object> data = new LinkedHashMap<>();
            data.put("kind", kind);
            data.put("origin", origin(url));
            data.put("message", message == null ? "" : message);
            if (value != null) data.put("default", value);
            prompt((accept, args) -> {
                jsDialogOpen = false;
                answer.answer(accept, args);
            }, data);
            return true;
        }

        @Override
        public void onPermissionRequest(PermissionRequest request) {
            List<String> granted = new ArrayList<>();
            for (String resource : request.getResources()) {
                if (PermissionRequest.RESOURCE_VIDEO_CAPTURE.equals(resource)
                        || PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(resource)) {
                    granted.add(resource);
                }
            }
            boolean drm = granted.isEmpty() && request.getResources().length == 1
                    && PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID.equals(request.getResources()[0]);
            if (drm) granted.add(PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID);
            if (granted.isEmpty()) {
                request.deny();
                return;
            }
            boolean camera = granted.contains(PermissionRequest.RESOURCE_VIDEO_CAPTURE);
            Map<String, Object> data = new LinkedHashMap<>();
            data.put("kind", drm ? "protected media" : camera ? "camera" : "microphone");
            data.put("origin", origin(request.getOrigin().toString()));
            Page page = top;
            if (page != null) data.put("topOrigin", origin(page.url()));
            if (camera && granted.size() > 1) data.put("message", "camera and microphone");
            String[] resources = granted.toArray(new String[0]);
            prompt((accept, args) -> {
                if (accept) {
                    request.grant(resources);
                } else {
                    request.deny();
                }
            }, data);
        }

        @Override
        public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
            return Host.activity instanceof ShellActivity shell && shell.chooseFiles(callback, params);
        }

        @Override
        public void onGeolocationPermissionsShowPrompt(String origin, GeolocationPermissions.Callback callback) {
            Map<String, Object> data = new LinkedHashMap<>();
            data.put("kind", "location");
            data.put("origin", origin(origin));
            Page page = top;
            if (page != null) data.put("topOrigin", origin(page.url()));
            prompt((accept, args) -> callback.invoke(origin, accept, false), data);
        }

        @Override
        public boolean onCreateWindow(WebView view, boolean isDialog, boolean isUserGesture, Message resultMsg) {
            if (!isUserGesture || profileName == null) {
                Page page = top;
                if (!isUserGesture && page != null) emit("shielded", "kind", "popup", "url", page.url());
                Hooks.log("popup without a user gesture refused");
                return false;
            }
            if (!admitPopup(SystemClock.elapsedRealtime())) {
                Page page = top;
                if (page != null) emit("shielded", "kind", "popup", "url", page.url());
                Hooks.log("popup over the burst limit refused");
                return false;
            }
            int hit = view.getHitTestResult().getType();
            boolean link = hit == WebView.HitTestResult.SRC_ANCHOR_TYPE || hit == WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE;
            PageView catcher = new PageView(context.getContext(), noPersonalizedLearning);
            if (!profileName.isEmpty()) WebViewCompat.setProfile(catcher, profileName);
            catcher.getSettings().setJavaScriptEnabled(false);
            catcher.getSettings().setSafeBrowsingEnabled(safeBrowsing);
            PopupCatcher popup = new PopupCatcher(catcher, link);
            catcher.setWebViewClient(popup);
            WebView.WebViewTransport transport = (WebView.WebViewTransport) resultMsg.obj;
            transport.setWebView(catcher);
            resultMsg.sendToTarget();
            container.postDelayed(() -> popup.caught(null), POPUP_WAIT_MS);
            return true;
        }
    }

    private final class PopupCatcher extends WebViewClient {
        private final WebView catcher;
        private final boolean link;
        private boolean done;

        PopupCatcher(WebView catcher, boolean link) {
            this.catcher = catcher;
            this.link = link;
        }

        void caught(String url) {
            Host.onMain(() -> {
                if (done) return;
                done = true;
                Host.MAIN.post(() -> {
                    catcher.stopLoading();
                    catcher.destroy();
                });
                if (url != null && listed(url, false, true)) return;
                openPopup(url, link, false, true, false);
            });
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            caught(request.getUrl().toString());
            return true;
        }

        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            if (request.isForMainFrame()) caught(request.getUrl().toString());
            return refused();
        }

        @Override
        public void onPageStarted(WebView view, String url, Bitmap favicon) {
            if (url != null && !"about:blank".equals(url)) caught(url);
        }
    }
}
