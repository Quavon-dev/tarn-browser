// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.res.TypedArray;
import android.graphics.Bitmap;
import android.graphics.Rect;
import android.net.Uri;
import android.net.http.SslCertificate;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.Message;
import android.os.SystemClock;
import android.view.ContextThemeWrapper;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.Menu;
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
import android.widget.PopupMenu;

import androidx.webkit.JavaScriptExecutionWorld;
import androidx.webkit.ScriptHandler;
import androidx.webkit.WebSettingsCompat;
import androidx.webkit.WebStorageCompat;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;

import dev.tarn.android.shell.PageStage;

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
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.json.JSONTokener;

final class TarnWebView implements PageHost {
    /** {@code own} is the site's level when the page was loaded, {@code level} the one it got, which a navigation may have carried over. */
    private record Page(String url, int level, int own) {
        Page at(String next) {
            return new Page(next, level, own);
        }
    }

    /**
     * The load under way: the page it comes {@code from}, whether it is the {@code user}'s own, whether the {@code shell}
     * began it, the address the user opened {@code anyway} until it leaves that host, and whether its document {@code started}.
     */
    private record Load(Page page, String from, boolean user, boolean shell, String anyway, boolean started) {
        Load(String url, int level, int own, String from, boolean user) {
            this(new Page(url, level, own), from, user, false, null, false);
        }

        String url() {
            return page.url();
        }

        int level() {
            return page.level();
        }

        /** Whether the user or the shell began it, not the page. */
        boolean asked() {
            return user || shell;
        }

        /** Whether the page at {@code url} is what this load brought: a security policy turns http into https on its way. */
        boolean brings(String url) {
            return url().equals(url) || url != null && (isWeb(url()) ? url.equals(url().replaceFirst("^http:", "https:")) : !isWeb(url));
        }
    }

    /** Whether the filter lists apply to {@code page}: the user's choice as it is now, also for a page that stays while it changes. */
    private boolean filtered(Page page) {
        return page == null || page.url() == null || Native.filtered(page.url(), blocking);
    }

    /** What a paused page kept in WebView's memory would reach the next page without a request that Shield sees. */
    private void afterPause(Page next) {
        Page shown = top;
        if (next == null || !filtered(next) || filtered(shown)) return;
        Host.onMain(() -> {
            if (web != null) web.clearCache(false);
        });
    }

    private record CertFailure(String url, int primary, byte[] leaf) {}

    private record PageText(String url, String text) {}

    private record Parked(PageView view, String url, String store, String profile, boolean javaScriptOn, int viewLevel) {}

    private static Parked parked;
    /** When the page's colour is read again after a light or dark switch, which many pages fade through. */
    private static final long[] TONE_FADES_MS = {500, 1500};
    private static final long PARKED_MS = 5_000;
    private static final long CONTENT_MS = 500;
    /** How long WebView may take to begin a load, whose progress reads as finished until then. */
    private static final long BEGINS_MS = 1_000;

    private static final int MIN_ZOOM = 50;
    private static final int MAX_ZOOM = 300;
    private static final long POPUP_WAIT_MS = 5_000;
    private static final int POPUP_BURST = Native.popupBurst();
    private static final int PROMPT_BURST = Native.promptBurst();
    private static final int DOWNLOAD_BURST = Native.downloadBurst();
    private static final int HISTORY_SHOWN = Native.historyShown();
    private static final long BURST_WINDOW_MS = Native.burstWindowMs();
    private static final long POLL_MS = 100;
    private static final long LOCATION_REPEAT_MS = 1_000;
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
    private final ArrayDeque<Long> popupNotices = new ArrayDeque<>();
    private final ArrayDeque<Long> framePrompts = new ArrayDeque<>();
    private final ArrayDeque<Long> downloads = new ArrayDeque<>();
    private final Map<String, Integer> authAttempts = new HashMap<>();

    private final PageHost.Holder context;
    private final FrameLayout container;
    private final PullLayout pull;
    private final FrameLayout pageHolder;
    private final boolean noPersonalizedLearning;
    private final Prompts prompts = new Prompts();
    private final Set<String> upgraded = Collections.synchronizedSet(new HashSet<>());
    private final Object navigation = new Object();

    private volatile PageView web;
    private String tab = "";
    private String store;
    private String profileName;
    private String builtStore;
    private String loadUrl;
    private String loadOpener;
    private boolean loadAnyway;
    private boolean loadFile;
    private Page remade;
    private boolean loadAdopt;
    private volatile String fileFolder;
    private Object loadSeq;
    private Object appliedSeq;
    private volatile boolean active = true;
    private volatile boolean appearing;
    private boolean applyPosted;
    private boolean destroyed;
    private boolean jsDialogOpen;
    private volatile String refusedUrl;
    private volatile String refusedFrame;
    private volatile Load stepping;
    private String findText = "";
    private int textZoom = 100;
    private float pageScale = 1f;
    private Map<String, String> styles = Map.of();
    /** The certificate that was refused last, until WebView says which load it ended. */
    private CertFailure certFailure;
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
    private boolean drawnMenus;
    private Menu heldMenu;
    private Page heldPage;
    private int heldId;
    private int menuItems;
    private List<String> assistantMenu;
    private String searchMenu;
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
    private volatile String blocking = "{}";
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
    private volatile Load pending;
    /** The user's load that a request {@code pending} did not name took the place of. */
    private Load displaced;
    /** The addresses of the user's loads that their next ones replaced: their requests and pages can still come. */
    private final Set<String> replaced = ConcurrentHashMap.newKeySet();
    /** The address the user's or the shell's last load began at, before any redirect. */
    private String began = "";
    /** The address of the load WebView has not asked about yet. */
    private volatile String unasked;
    /** That address once the user stopped its load: WebView can still ask. */
    private String stopped;
    /** The address of the user's load they stopped after WebView asked for it: its page can still start, until anything but the page before is asked for. */
    private String halted;
    /** The user's load that a refused request took the place of. */
    private Load outrun;
    /** A load of the page's that the user's took over again: a redirect told now can still be this one's. */
    private Load beside;
    /** The page before, while a view made for the load under way has none of its own, or only that load's error page. */
    private Page left;
    /** The address whose error page WebView is about to show. */
    private String failed;
    /** The address of the page on screen as the shell knows it: a page that came while another load was under way is told late. */
    private String told;
    private boolean documentStarted;
    /** The page on screen from its commit until the engine says it is drawn. */
    private String undrawn;
    private volatile boolean javaScriptOn;
    private boolean skipCache;
    /** Mirrors {@code browser_core::gesture::scroll_due} and {@code by_user}. */
    private static final long SCROLL_EVERY_MS = 100;
    private static final long FLING_GAP_MS = 100;
    private static final long FLING_MS = 2500;
    private static final float AT_TOP = 4f;
    /** Further than a fling goes at once: a page that moves this far jumped. */
    private static final float JUMP = 120f;
    private float downX;
    private float downY;
    private boolean holding;
    private boolean dragged;
    private RightClick rightClick;
    /** The two-finger pinch under way began with a zoomable page at its minimum zoom, with the fingers' first and last spread. */
    private boolean pinchArmed;
    private double pinchFrom;
    private double pinchTo;
    private long userScrolledAt;
    private long releasedAt;
    private float scrolledY = Float.NaN;
    private boolean scrolledEnd;
    private float highest;
    private float lowest;
    private float fingerY;
    private final int slop;
    private long scrolledAt;

    TarnWebView(PageHost.Holder context, boolean noPersonalizedLearning) {
        this.context = context;
        this.noPersonalizedLearning = noPersonalizedLearning;
        slop = ViewConfiguration.get(context.getContext()).getScaledTouchSlop();
        container = new FrameLayout(context.getContext());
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
            case "profile" -> {
                String next = value instanceof String s ? s : null;
                if (!Objects.equals(next, store)) left = null;
                store = next;
            }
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
                TarnApp.withEngine(TarnWebView::applyDebugging);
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
            case "drawnMenus" -> {
                drawnMenus = Boolean.TRUE.equals(value);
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
            case "searchMenu" -> {
                searchMenu = value instanceof String label ? label : null;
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
            case "blocking" -> {
                String next = value instanceof Map<?, ?> map ? new JSONObject(map).toString() : "{}";
                boolean changed = !next.equals(blocking);
                blocking = next;
                if (changed && web != null) web.clearCache(false);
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
                    loadAnyway = Boolean.TRUE.equals(load.get("anyway"));
                    loadAdopt = Boolean.TRUE.equals(load.get("adopt"));
                }
            }
            default -> {
                return;
            }
        }
        if (!applyPosted) {
            applyPosted = true;
            container.post(() -> TarnApp.withEngine(this::apply));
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
            case "reload" -> reload(true);
            case "reloadFromOrigin" -> {
                web.getSettings().setCacheMode(WebSettings.LOAD_NO_CACHE);
                reload(true);
            }
            case "stop" -> {
                web.getSettings().setCacheMode(WebSettings.LOAD_DEFAULT);
                web.stopLoading();
                String asked;
                synchronized (navigation) {
                    stopped = unasked;
                    Load load = pending;
                    asked = load != null && load.user() && unasked == null ? load.url() : null;
                }
                endWithoutPage();
                synchronized (navigation) {
                    halted = asked;
                }
            }
            case "pageBefore" -> {
                if (top == null) endWithoutPage();
            }
            case "find" -> find(Prompts.text(map, "text"), Boolean.TRUE.equals(map.get("backwards")));
            case "clearFind" -> {
                findText = "";
                web.clearMatches();
            }
            case "heldPick" -> pickHeld(map);
            case "clearSite" -> clearSite(map.get("host") instanceof String host ? host : "");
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

    private void sendSelection(String event, String command, Runnable read) {
        Page page = top;
        String url = page == null ? "" : page.url();
        runAsync(page == null ? null : Native.selectedTextScript(), SCRIPT_WAIT_MS, text -> {
            read.run();
            Map<String, Object> data = new LinkedHashMap<>();
            data.put("url", url);
            data.put("text", Native.selectionAnswer(text));
            if (command != null) data.put("command", command);
            emitMap(event, data);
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

    private void clearSite(String host) {
        Runnable done = () -> emit("siteCleared", "host", host, "cleared", true);
        if (WebViewFeature.isFeatureSupported(WebViewFeature.DELETE_BROWSING_DATA)) {
            try {
                WebStorageCompat.deleteBrowsingDataForSite(Stores.storage(profileName), host, done);
                return;
            } catch (IllegalArgumentException e) {
                Hooks.log("no site to clear");
            }
        }
        emit("siteCleared", "host", host, "cleared", false);
    }

    private void applyContent() {
        String key = styles + "|" + zaps + "|" + themeStyles + "|" + siteScripts + "|" + youtube + "|" + blocking + "|" + viewLevel + "|" + level + "|" + levelsJson + "|" + portPages();
        if (web == null || key.equals(appliedContent)) return;
        for (ScriptHandler handler : contentScripts) handler.remove();
        contentScripts.clear();
        appliedContent = key;
        addSiteScripts();
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) return;
        String netflix = Native.tarnPageScript(Native.alwaysVisibleScript(), viewLevel, levelsJson, level, "{}");
        if (netflix != null) contentScripts.add(WebViewCompat.addDocumentStartJavaScript(web, netflix, Set.of("https://netflix.com", "https://*.netflix.com")));
        String youtubeScript = youtube == null ? null : Native.tarnPageScript(youtube, viewLevel, levelsJson, level, blocking);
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
                contentScripts.add(WebViewCompat.addDocumentStartJavaScript(web, script, siteOrigins(host)));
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
                        siteOrigins(host), world));
            }
        } catch (IllegalArgumentException | UnsupportedOperationException e) {
            Hooks.log("site scripts not added");
        }
    }

    /** The page on screen and the one on its way: scripts for a port of theirs have to name it. */
    private Set<String> portPages() {
        Set<String> pages = new TreeSet<>();
        Load next = pending;
        for (Page page : new Page[] {top, next == null ? null : next.page()}) {
            Uri url = page == null ? null : Uri.parse(page.url());
            if (url != null && url.getPort() >= 0) pages.add(url.getScheme() + "://" + url.getHost() + ":" + url.getPort());
        }
        return pages;
    }

    private Set<String> siteOrigins(String host) {
        Set<String> origins = new TreeSet<>(List.of(Native.siteOrigins(host, "")));
        for (String page : portPages()) origins.addAll(List.of(Native.siteOrigins(host, page)));
        return origins;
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
            case "snapshotRect" -> {
                if (browse && web != null) onceLaidOut(web, () -> snapshotRect(seq, args));
                else snapshotRect(seq, args);
            }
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
        if (Boolean.TRUE.equals(args.get("uncovered"))) {
            fromScreen(bitmap, () -> answerSnapshot(seq, bitmap));
        } else {
            answerSnapshot(seq, bitmap);
        }
    }

    /**
     * Lays the page as the screen shows it over {@code bitmap}: a WebView drawn in software squashes what the page composites
     * by itself, such as a fixed header. What the bar covers stays as drawn.
     */
    private void fromScreen(Bitmap bitmap, Runnable done) {
        Rect seen = new Rect();
        if (Host.activity == null || Host.privateSession != null || !web.isShown() || !web.getGlobalVisibleRect(seen)) {
            done.run();
            return;
        }
        int[] at = new int[2];
        for (android.view.ViewParent parent = container.getParent(); parent != null; parent = parent.getParent()) {
            if (parent instanceof PageStage stage) {
                stage.getLocationInWindow(at);
                seen.bottom = Math.min(seen.bottom, at[1] + stage.getHeight() - stage.getCovered());
            }
        }
        if (seen.isEmpty()) {
            done.run();
            return;
        }
        web.getLocationInWindow(at);
        Bitmap screen = Bitmap.createBitmap(seen.width(), seen.height(), Bitmap.Config.ARGB_8888);
        try {
            android.view.PixelCopy.request(Host.activity.getWindow(), seen, screen, result -> {
                if (result == android.view.PixelCopy.SUCCESS) new android.graphics.Canvas(bitmap).drawBitmap(screen, seen.left - at[0], seen.top - at[1], null);
                screen.recycle();
                done.run();
            }, Host.MAIN);
        } catch (IllegalArgumentException e) {
            screen.recycle();
            done.run();
        }
    }

    private void answerSnapshot(Object seq, Bitmap bitmap) {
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
            rebuild(false);
        }
        if (web == null) {
            if (!build()) return;
        }
        if (sslStale) {
            sslStale = false;
            web.clearSslPreferences();
        }
        web.getSettings().setSafeBrowsingEnabled(safeBrowsing);
        applyActive();
        applyContent();
        extensions.apply();
        if (loadUrl != null && !Objects.equals(loadSeq, appliedSeq)) {
            appliedSeq = loadSeq;
            if (skipCache) web.getSettings().setCacheMode(WebSettings.LOAD_NO_CACHE);
            skipCache = false;
            shellLoad(loadUrl, loadOpener, loadFile, loadAnyway);
        }
    }

    /** A page the user watches load rests only once it shows: a question that comes earlier would stand over a blank page. */
    private void applyActive() {
        if (web == null) return;
        if (active) {
            web.onResume();
        } else if (!appearing) {
            web.onPause();
        }
    }

    /** Out of sight a page can report its end before it has anything to draw. */
    private void onceLaidOut(WebView view, Runnable then) {
        view.postVisualStateCallback(0, new WebView.VisualStateCallback() {
            @Override
            public void onComplete(long request) {
                if (view == web) then.run();
            }
        });
    }

    private void onceDrawn(WebView view) {
        view.postVisualStateCallback(0, new WebView.VisualStateCallback() {
            @Override
            public void onComplete(long request) {
                // The page is drawn with the next frame, so it is on the screen one frame later.
                view.postOnAnimation(() -> view.postOnAnimation(() -> {
                    if (view != web) return;
                    appearing = false;
                    applyActive();
                }));
            }
        });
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

    static void dropParked() {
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
            emit("failed", "url", loadUrl == null ? "" : loadUrl, "message", "This profile's data store is not available here", "errorPage", true);
            return false;
        }
        Parked adopted = adoptable(name);
        PageView view = adopted != null ? adopted.view() : new PageView(new ContextThemeWrapper(context.getContext(), theme(dark)), noPersonalizedLearning);
        view.setAssistantMenu(() -> assistantMenu, (command, read) -> sendSelection("assistantSelection", command, read));
        // Without scripts there is no reading what is selected.
        view.setSearchMenu(() -> javaScriptOn ? searchMenu : null, read -> sendSelection("searchSelection", null, read));
        view.setSnippetMenu(() -> emit("insertSnippet"));
        view.setExtensionMenu(new PageView.ExtensionMenu() {
            private Map<String, Object> ctx;

            @Override
            public JSONArray groups() {
                ctx = menuContext(null, null, view.getHitTestResult().getType() == WebView.HitTestResult.EDIT_TEXT_TYPE, true);
                return extensionGroups(ctx);
            }

            @Override
            public void choose(String install, String id, Runnable read) {
                if (ctx != null) chooseExtension(install, id, ctx, read);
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
            top = new Page(adopted.url(), viewLevel, levelFor(adopted.url()));
            told = adopted.url();
            emitPage("committed", view, adopted.url());
            emitPage("finished", view, adopted.url());
            tellTone(view);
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
        settings.setOffscreenPreRaster(browse);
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
        settings.setDisabledActionModeMenuItems(WebSettings.MENU_ITEM_WEB_SEARCH);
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
            if (drawnMenus) {
                holdMenu(view);
                return;
            }
            linkMenu(menu, view);
            imageMenu(menu, view);
            extensionMenu(menu, view);
        });
        view.setOnTouchListener((touched, event) -> {
            pinched(view, event);
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    downX = event.getX();
                    downY = event.getY();
                    holding = true;
                    dragged = false;
                    scrolledEnd = false;
                    highest = lowest = fingerY = event.getRawY();
                    rightClick = event.isButtonPressed(MotionEvent.BUTTON_SECONDARY) ? new RightClick(view) : null;
                    emit("pressed");
                    break;
                case MotionEvent.ACTION_MOVE:
                    if (Math.hypot(event.getX() - downX, event.getY() - downY) > slop) dragged = true;
                    fingerY = event.getRawY();
                    highest = Math.min(highest, fingerY);
                    lowest = Math.max(lowest, fingerY);
                    if (view.raised() && !view.canScrollVertically(-1) && fingerY - highest > slop) {
                        lowest = fingerY;
                        tellScroll(view, scrolledY, false);
                    }
                    break;
                case MotionEvent.ACTION_UP:
                    if (rightClick != null && !dragged) rightClick.released();
                    // fall through
                case MotionEvent.ACTION_CANCEL:
                    holding = false;
                    releasedAt = SystemClock.elapsedRealtime();
                    break;
                default:
                    break;
            }
            return false;
        });
        view.setPastEnd(down -> {
            if (down && (scrolledEnd || pulledDown())) return;
            highest = Float.MAX_VALUE;
            tellScroll(view, view.getScrollY() / view.getResources().getDisplayMetrics().density, down);
        });
        view.setOnScrollChangeListener((scrolling, x, y, oldX, oldY) -> {
            float density = scrolling.getResources().getDisplayMetrics().density;
            scrolled(y / density, !scrolling.canScrollVertically(1), (y - oldY) / density);
        });
        view.setFindListener((activeMatch, matches, done) -> {
            if (!done) return;
            if (matches > 0) {
                emit("found", "matched", matches, "current", activeMatch + 1);
            } else {
                emit("found", "matched", 0);
            }
        });
    }

    /**
     * A mouse's right click, which opens the menu a held finger opens. WebView opens none for a mouse, and looks up what lies
     * beneath only for a finger; its answer comes before that of a script asked for afterwards.
     */
    private final class RightClick {
        private final WebView view;
        private final Page page = top;
        private boolean found;
        private boolean released;

        RightClick(WebView view) {
            this.view = view;
            long now = SystemClock.uptimeMillis();
            for (int action : new int[] {MotionEvent.ACTION_DOWN, MotionEvent.ACTION_CANCEL}) {
                MotionEvent finger = MotionEvent.obtain(now, now, action, downX, downY, 0);
                finger.setSource(InputDevice.SOURCE_TOUCHSCREEN);
                view.onTouchEvent(finger);
                finger.recycle();
            }
            view.evaluateJavascript("0", answer -> {
                found = true;
                open();
            });
        }

        void released() {
            released = true;
            open();
        }

        private void open() {
            if (found && released && rightClick == this && view == web && page == top) view.showContextMenu(downX, downY);
        }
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
        left = null;
        told = null;
        synchronized (navigation) {
            pending = null;
            displaced = null;
            beside = null;
        }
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
    private void openPopup(String url, Page from, boolean link, boolean split, boolean byPage, boolean peek) {
        if (url == null || destroyed || !passesNavPolicy(url, Native.POPUP)) return;
        if (byPage && from != null && !Native.popupAllowed(from.url(), blocking)) {
            emit("blocked", "url", url, "reason", "shield", "popup", true);
            return;
        }
        if (isWeb(url) && intoPrivateNetwork(url, from == null ? null : from.url(), false, Math.max(levelFor(url), viewLevel))) {
            refusedUrl = url;
            emit("blocked", "url", url, "reason", "shield", "popup", true);
            emit("shielded", "kind", "local_network", "url", url);
            return;
        }
        emit("popup", "url", url, "link", link, "split", split, "page", byPage, "peek", peek, "from", from == null ? null : from.url());
    }

    /** A link's long-press menu: Open Link in New Tab, Open Link in Split View where the layout shows splits, and Peek. */
    private String linkMenu(Menu menu, WebView view) {
        int type = view.getHitTestResult().getType();
        if (profileName == null || (type != WebView.HitTestResult.SRC_ANCHOR_TYPE && type != WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE)) return null;
        // WebView fills the reply with the pressed link before it returns; the main looper handles it only after this.
        Message reply = Host.MAIN.obtainMessage();
        view.requestFocusNodeHref(reply);
        String url = reply.getData().getString("url");
        if (url == null || url.isEmpty()) return null;
        addItem(menu, "Open Link in New Tab").setOnMenuItemClickListener(item -> openLink(url, false, false));
        if (splitLinks) addItem(menu, "Open Link in Split View").setOnMenuItemClickListener(item -> openLink(url, true, false));
        addItem(menu, "Peek").setOnMenuItemClickListener(item -> openLink(url, false, true));
        return url;
    }

    /** A picture's entry, with a mouse as with a finger. */
    private void imageMenu(Menu menu, WebView view) {
        WebView.HitTestResult hit = view.getHitTestResult();
        String url = hit.getExtra();
        boolean image = hit.getType() == WebView.HitTestResult.IMAGE_TYPE || hit.getType() == WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE;
        if (profileName == null || !image || url == null || !isWeb(url)) return;
        addItem(menu, "Open Image in New Tab").setOnMenuItemClickListener(item -> openLink(url, false, false));
    }

    private MenuItem addItem(Menu menu, String title) {
        return menu.add(Menu.NONE, ++menuItems, Menu.NONE, title);
    }

    /** Hands the menu's entries to the shell, which draws them and answers with {@code heldPick}. */
    private void holdMenu(WebView view) {
        Menu menu = new PopupMenu(context.getContext(), view).getMenu();
        String link = linkMenu(menu, view);
        imageMenu(menu, view);
        extensionMenu(menu, view);
        if (menu.size() == 0) return;
        heldMenu = menu;
        heldPage = top;
        float density = view.getResources().getDisplayMetrics().density;
        emit("heldMenu", "id", ++heldId, "x", downX / density, "y", downY / density, "link", link, "items", heldItems(menu));
    }

    private static List<Map<String, Object>> heldItems(Menu menu) {
        List<Map<String, Object>> items = new ArrayList<>();
        for (int i = 0; i < menu.size(); i++) {
            MenuItem item = menu.getItem(i);
            Map<String, Object> shown = new LinkedHashMap<>();
            shown.put("label", String.valueOf(item.getTitle()));
            if (item.hasSubMenu()) {
                shown.put("items", heldItems(item.getSubMenu()));
            } else {
                shown.put("at", item.getItemId());
                shown.put("enabled", item.isEnabled());
                if (item.isCheckable()) shown.put("on", item.isChecked());
            }
            items.add(shown);
        }
        return items;
    }

    private void pickHeld(Map<?, ?> args) {
        Menu menu = heldMenu;
        heldMenu = null;
        if (menu == null || top != heldPage || !(args.get("id") instanceof Number id) || id.intValue() != heldId) return;
        if (args.get("at") instanceof Number at) menu.performIdentifierAction(at.intValue(), 0);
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
    private void extensionMenu(Menu menu, WebView view) {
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
                MenuItem item = addItem(sub, row.optString("title"));
                item.setEnabled(row.optBoolean("enabled"));
                if (row.optBoolean("checkable")) item.setCheckable(true).setChecked(row.optBoolean("checked"));
                String install = row.optString("install");
                String id = row.isNull("id") ? null : row.optString("id");
                if (id != null) item.setOnMenuItemClickListener(chosen -> chooseExtension(install, id, ctx, () -> {}));
            }
        }
    }

    /** The shell hears the chosen entry; over a selection, with its text and the page it was read from. */
    private boolean chooseExtension(String install, String id, Map<String, Object> ctx, Runnable read) {
        Page page = top;
        if (locked() || ctx.get("selection") == null) read.run();
        if (locked()) return true;
        if (ctx.get("selection") == null) {
            emit("extensionMenu", "install", install, "id", id, "ctx", ctx);
            return true;
        }
        String url = page == null ? "" : page.url();
        runAsync(page == null ? null : Native.selectedTextScript(), SCRIPT_WAIT_MS, text -> {
            read.run();
            Map<String, Object> chosen = new LinkedHashMap<>(ctx);
            chosen.put("selection", Native.selectionAnswer(text));
            emit("extensionMenu", "install", install, "id", id, "ctx", chosen, "url", url);
        });
        return true;
    }

    private boolean openLink(String url, boolean split, boolean peek) {
        if (admitPopup(SystemClock.elapsedRealtime())) {
            openPopup(url, top, true, split, false, peek);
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
            if (web != view || builtDark != wanted) return;
            if (String.valueOf(!wanted).equals(result)) {
                rebuild(false);
                return;
            }
            tellTone(view);
            for (long after : TONE_FADES_MS) view.postDelayed(() -> {
                if (web == view && builtDark == wanted) tellTone(view);
            }, after);
        });
        return true;
    }

    private void tellTone(WebView view) {
        Page page = top;
        view.evaluateJavascript(Native.pageColorScript(), answer -> {
            if (page == null || page != top) return;
            float[] rgb = Native.pageColor(answer.replace("\"", ""));
            emit("tone", "rgb", rgb == null ? null : List.of(rgb[0], rgb[1], rgb[2]));
        });
    }

    private void rebuild(boolean processEnded) {
        Page current = top == null ? left : top;
        Page before = left != null ? left : top;
        Load next = pending;
        boolean asked = next != null && next.asked();
        if ((asked || current != null) && Objects.equals(loadSeq, appliedSeq)) {
            loadUrl = asked ? next.url() : current.url();
            loadFile = isFile(loadUrl) && fileFolder != null;
            remade = asked ? next.page() : new Page(loadUrl, Math.max(current.level(), viewLevel), current.own());
            // A router's own name never counts as a local page, so such a page is no opener of itself,
            // except after its process ended: that reload does not count as the user's (S10).
            boolean opens = isWeb(loadUrl) && (processEnded || !Native.intoPrivateNetwork(loadUrl, loadUrl, false, loadLevel(loadUrl)));
            loadOpener = !asked ? opens ? loadUrl : null : next.user() ? null : next.from();
            loadAnyway = asked && next.anyway() != null;
        }
        boolean stays = (asked || before != current) && Objects.equals(store, builtStore);
        tearDown();
        appliedSeq = null;
        if (stays) left = before;
    }

    private boolean rebuildKeeping(int keptLevel) {
        Object seq = appliedSeq;
        Page before = !Objects.equals(store, builtStore) ? null : left != null ? left : top;
        if (!build()) return false;
        left = before;
        viewLevel = keptLevel;
        applyContent();
        extensions.apply();
        appliedSeq = seq;
        applyDebugging();
        applyActive();
        return true;
    }

    private boolean storeLink(String target) {
        String id = Native.storeInstall(target);
        if (id == null) return false;
        emit("storeInstall", "id", id);
        return true;
    }

    private void shellLoad(String target, String opener, boolean file, boolean anyway) {
        refusedUrl = null;
        if (opener == null && storeLink(target)) return;
        boolean fileLoad = file && opener == null && isFile(target);
        if (!passesNavPolicy(target, fileLoad ? Native.FILE_OPEN : opener == null ? Native.TYPED : Native.POPUP)) return;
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
        startNavigation(new Load(new Page(allowed, site, levelFor(allowed)), opener, opener == null, true, anyway ? target : null, false));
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

    private void startNavigation(Load load) {
        synchronized (navigation) {
            if (load.asked()) refusedUrl = null;
            Load before = pending;
            if (load.user() && before != null && before.user()) replaced.add(before.url());
            else replaced.clear();
            if (load.asked()) began = load.url();
            unasked = load.url();
            stopped = null;
            halted = null;
            failed = null;
            displaced = null;
            beside = null;
            pending = load;
            appearing = active;
            afterPause(load.page());
        }
        certFailure = null;
        applyContent();
    }

    /** Judged from the page on screen too, which can have come after {@code from} began the load. */
    private boolean intoPrivateNetwork(String target, String from, boolean userStarted, int pageLevel) {
        Page shown = top;
        return Native.intoPrivateNetwork(target, from, userStarted, pageLevel)
                || shown != null && !shown.url().equals(from) && Native.intoPrivateNetwork(target, shown.url(), userStarted, pageLevel);
    }

    private boolean untold() {
        Page shown = top;
        return shown != null && !shown.url().equals(told);
    }

    /** A page that came without its load being known here: as strict as its site, the view and the page before it. */
    private Page came(String url, int own) {
        Page current = top;
        return new Page(url, Math.max(levelFor(url), current == null ? viewLevel : Math.max(viewLevel, current.level())), own);
    }

    private String origin() {
        Load next = pending;
        if (next != null) return next.from();
        Page current = top;
        return current == null ? null : current.url();
    }

    /** The load under way ended without a page: where its view has none to stay on, the page before comes again. */
    private void endWithoutPage() {
        Load ended = pending;
        Page before = left;
        endNavigation();
        if (top != null) return;
        left = null;
        String url = before == null ? null : before.url();
        if (url == null || ended != null && ended.brings(url)) {
            emit("history", "canGoBack", goesBack(web), "canGoForward", web.canGoForward());
            return;
        }
        Load again = again(before);
        viewLevel = again.level();
        setJavaScript(Native.levelAction(url, viewLevel, viewLevel, true));
        startNavigation(again);
        fileAccess(isFile(url) ? url : null);
        web.loadUrl(url);
    }

    private Load again(Page page) {
        return new Load(new Page(page.url(), Math.max(page.level(), levelFor(page.url())), levelFor(page.url())), page.url(), false, true, null, false);
    }

    /** Whether {@code load} is the shell's own, which a page that starts late does not end. */
    private static boolean bringsBack(Load load) {
        return load != null && load.shell() && !load.user();
    }

    private boolean goesBack(WebView view) {
        return view.canGoBack() || left != null && top != null;
    }

    private void shows(Page page) {
        top = page;
        if (page.url() == null || !page.url().equals(failed) || left != null && page.url().equals(left.url())) left = null;
    }

    /** The warning about a listed site stays; the page before comes once it is answered. */
    private void endUnlessWarned() {
        String category = refusedUrl == null ? null : Native.listed(refusedUrl, false, siteExceptions);
        if (category == null || category.equals("popups")) endWithoutPage();
        else endNavigation();
    }

    private void endNavigation() {
        synchronized (navigation) {
            pending = null;
            displaced = null;
            beside = null;
            replaced.clear();
            appearing = false;
        }
        if (untold() && !documentStarted) emitSameDocument(web, top.url());
        Host.onMain(() -> {
            applyActive();
            applyContent();
        });
    }

    private boolean passesNavPolicy(String target, int source) {
        int decision = Native.decide(target, source);
        if (decision == Native.PROMPT) {
            // WebView does not say which frame or window started it, so the question names none.
            emit("external", "url", target, "origin", "");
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
        int verdict = Native.stricter(Native.verdict(target, target, Native.MAIN_FRAME, site, true),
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

    /**
     * Whether WebView names the user's load as the one under way. A service worker can answer a load of the page's
     * unasked, and then it names the page on screen; where both have one address, only a local one needs no telling apart.
     */
    private boolean namesOnlyUsers() {
        return began.equals(web.getUrl()) && (!began.equals(historyUrl(0)) || Native.intoPrivateNetwork(began, null, false, viewLevel));
    }

    private boolean pageNavigation(String target, boolean redirect) {
        synchronized (navigation) {
            halted = null;
        }
        Page current = top;
        String from = redirect ? origin() : current == null ? null : current.url();
        String first = began;
        Load before = redirect ? pending : null;
        String anyway = before == null ? null : before.anyway();
        boolean holds = anyway != null && Native.openedAnyway(anyway, target);
        // One WebView has not asked for yet cannot be what is redirected.
        boolean overtaken = before != null && before.user() && (before.url().equals(unasked) || beside != null || !namesOnlyUsers());
        boolean userStarted = before != null && before.user() && !overtaken && (anyway == null || holds);
        // Where the redirect is refused, the user's load leads nowhere else.
        if (before != null && before.user()) unasked = before.url();
        if (!passesNavPolicy(target, Native.LINK)) return false;
        if (listed(target, false, false, overtaken)) return false;
        int site = levelFor(target);
        int action = Native.levelAction(target, site, viewLevel, false);
        if (action == Native.BLOCK_INSECURE) {
            block(target, "https_only", overtaken);
            return false;
        }
        int pageLevel = Math.max(site, viewLevel);
        if (isWeb(target) && intoPrivateNetwork(target, from, userStarted, pageLevel)) {
            blockLocal(target, overtaken);
            return false;
        }
        String allowed = documentVerdict(target, pageLevel, false);
        if (allowed == null) return false;
        setJavaScript(leavesJavaScriptOff(action) ? Native.CONTINUE_NO_JS : action);
        fileAccess(null);
        viewLevel = pageLevel;
        startNavigation(new Load(new Page(allowed, pageLevel, site), from, userStarted, false, holds ? anyway : null, false));
        synchronized (navigation) {
            if (redirect && allowed.equals(target)) began = first;
            if (overtaken) displaced = before;
        }
        if (redirect && allowed.equals(target)) unasked = null;
        if (!allowed.equals(target)) web.loadUrl(allowed);
        emit("started");
        return allowed.equals(target);
    }

    private void step(int offset) {
        if (offset == -1 && left != null && !web.canGoBack()) {
            Load again = again(left);
            loadAnew(again, Native.levelAction(again.url(), again.level(), again.level(), true));
            left = null;
            return;
        }
        if (!web.canGoBackOrForward(offset)) return;
        String url = historyUrl(offset);
        if (url == null) return;
        Page current = top;
        int site = levelFor(url);
        boolean samePage = current != null && withoutFragment(url).equals(withoutFragment(current.url()));
        if (samePage && site == viewLevel) {
            startNavigation(new Load(url, current.level(), current.own(), current.url(), true));
            web.goBackOrForward(offset);
            return;
        }
        if (listed(url, true, false)) return;
        if (isWeb(url)) {
            int verdict = Native.stricter(Native.verdict(url, url, Native.MAIN_FRAME, site, true),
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
        if (samePage || leavesJavaScriptOff(action)) {
            loadAnew(new Load(url, site, site, null, true), action);
            return;
        }
        setJavaScript(action);
        startNavigation(new Load(url, site, site, current == null ? null : current.url(), true));
        stepping = pending;
        fileAccess(isFile(url) ? url : null);
        web.goBackOrForward(offset);
    }

    /** Begins {@code load} in a new web view: the old one would keep a page it only moves within, or one without JavaScript. */
    private void loadAnew(Load load, int action) {
        boolean secured = upgraded.contains(load.url());
        if (!rebuildKeeping(load.level())) return;
        if (secured) upgraded.add(load.url());
        setJavaScript(action);
        startNavigation(load);
        fileAccess(isFile(load.url()) ? load.url() : null);
        web.loadUrl(load.url());
    }

    /** A page at Lockdown came while scripts were on for another load: it stops running them, and that load begins anew. */
    private void stopScripts() {
        PageView view = web;
        setJavaScript(Native.CONTINUE_NO_JS);
        new Handler(Looper.getMainLooper()).post(() -> {
            if (web != view) return;
            Load next = pending;
            if (next != null && next.asked()) {
                loadAnew(new Load(next.page(), next.from(), next.user(), next.shell(), next.anyway(), false),
                        Native.levelAction(next.url(), next.level(), next.level(), true));
            } else {
                web.stopLoading();
                reload(false);
            }
        });
    }

    private static String withoutFragment(String url) {
        int hash = url.indexOf('#');
        return hash < 0 ? url : url.substring(0, hash);
    }

    private void reload(boolean user) {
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
        int site = levelFor(url);
        String allowed = site == viewLevel ? url : documentVerdict(url, site, true);
        if (allowed == null) return;
        viewLevel = site;
        int action = Native.levelAction(allowed, site, site, true);
        if (leavesJavaScriptOff(action)) {
            loadAnew(new Load(new Page(allowed, site, site), user ? null : url, user, true, null, false), action);
            return;
        }
        setJavaScript(action);
        startNavigation(new Load(new Page(allowed, site, site), url, user, true, null, false));
        fileAccess(isFile(url) ? url : null);
        if (allowed.equals(url)) web.reload(); else web.loadUrl(allowed);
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
                page == null ? null : page.url(), page == null ? level : page.level(), filtered(page), cookies, name, start, this::levelFor);
        Downloads.start(context.getContext(), admit(downloads, DOWNLOAD_BURST, SystemClock.elapsedRealtime()), download, sortDownloads, data -> {
            if ("finished".equals(data.get("state"))) {
                data.put("url", withoutCredentials(url));
                data.put("quarantined", false);
            }
            answer.accept(data);
        });
    }

    private void download(String url, String userAgent, String disposition, String mime, long length) {
        Load next;
        synchronized (navigation) {
            next = displaced != null && url.equals(displaced.url()) ? displaced : pending;
        }
        Page page = top == null ? left : top;
        boolean own = next != null && next.user() && url.equals(next.url());
        if (next != null && url.equals(next.url())) {
            endWithoutPage();
            emit("stopped", "loading", pending != null);
        }
        if (authRedirect != null || browse) return;
        // A pop-up's download comes before its first page, so its opener's page stands in.
        String from = page != null ? page.url() : next == null ? null : next.from();
        String judge = own ? url : from;
        String cookies = null;
        CookieManager manager = profileName == null ? null : Stores.cookies(profileName);
        String host = Uri.parse(url).getHost();
        boolean sameHost = from != null && host != null && host.equalsIgnoreCase(Uri.parse(from).getHost());
        if (manager != null && isWeb(url) && sameHost) cookies = manager.getCookie(url);
        Downloads.Request request = new Downloads.Request(url, userAgent, disposition, mime,
                judge, own ? next.level() : page == null ? level : page.level(), judge == null || Native.filtered(judge, blocking), cookies, null, 0, null);
        // Refused non-web downloads fail in Downloads.start without using the tab's budget.
        boolean admitted = !isWeb(url) || admit(downloads, DOWNLOAD_BURST, SystemClock.elapsedRealtime());
        Downloads.start(context.getContext(), admitted, request, sortDownloads, data -> {
            if ("finished".equals(data.get("state"))) {
                data.put("url", withoutCredentials(url));
                data.put("quarantined", false);
            }
            deliver(this, data);
            if (page == null && Set.of("started", "failed").contains(data.get("state"))) emit("onlyDownloaded");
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
        blockLocal(url, false);
    }

    private void blockLocal(String url, boolean overtaken) {
        block(url, "local_network", overtaken);
        emit("shielded", "kind", "local_network", "url", url);
    }

    /** {@code popup}: a window the page asked for, refused while this view's own load goes on. */
    private boolean listed(String url, boolean fromShell, boolean popup) {
        return listed(url, fromShell, popup, false);
    }

    /** {@code overtaken}: a later load is under way, which this refusal does not end. */
    private boolean listed(String url, boolean fromShell, boolean popup, boolean overtaken) {
        String category = isWeb(url) ? Native.listed(url, fromShell, siteExceptions) : null;
        if (category == null) return false;
        emit("blocked", "url", url, "reason", "listed", "category", category, "popup", popup, "loading", overtaken);
        emit("shielded", "kind", "listed", "url", url);
        if (!popup) {
            refusedUrl = url;
            emit("stopped", "loading", overtaken);
        }
        return true;
    }

    private void block(String url, String reason) {
        block(url, reason, false);
    }

    private void block(String url, String reason, boolean overtaken) {
        refusedUrl = url;
        emit("blocked", "url", url, "reason", reason, "loading", overtaken);
        emit("stopped", "loading", overtaken);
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

    private void scrolled(float y, boolean end, float by) {
        boolean down = by > 0;
        long now = SystemClock.elapsedRealtime();
        // The page rising under a finger on its way up looks like a pull down to it, and it can tell so after the finger left.
        boolean rising = !down && dragged && web.raised() && fingerY - highest <= slop && (holding || now - releasedAt <= FLING_MS && -by < JUMP);
        if (!(dragged && (holding || (now - releasedAt <= FLING_MS && now - userScrolledAt <= FLING_GAP_MS)))) {
            // The keyboard and a screen reader scroll too.
            boolean reached = end && down || rising;
            if (reached != web.raised()) tellScroll(web, y, reached);
            return;
        }
        userScrolledAt = now;
        end = (end || rising) && !pulledDown();
        boolean due = Float.isNaN(scrolledY)
            || (y != scrolledY && (now - scrolledAt >= SCROLL_EVERY_MS || (y <= AT_TOP && scrolledY > AT_TOP) || (end && !scrolledEnd)));
        if (due) tellScroll(web, y, end);
    }

    /** The page moves under the finger as it comes back, which looks like a pull upwards to it; the finger's place on the screen tells. */
    private boolean pulledDown() {
        return (holding || SystemClock.elapsedRealtime() - releasedAt <= FLING_MS) && lowest - fingerY <= slop;
    }

    private void tellScroll(PageView view, float y, boolean end) {
        scrolledY = y;
        scrolledEnd = end;
        scrolledAt = SystemClock.elapsedRealtime();
        view.setRaised(end);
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
                "canGoBack", goesBack(view), "canGoForward", view.canGoForward(), "loading", pending != null);
        told = url;
    }

    private void emitSameDocument(WebView view, String url) {
        emit("committed", "url", url, "title", String.valueOf(view.getTitle()),
                "canGoBack", goesBack(view), "canGoForward", view.canGoForward(), "sameDocument", true, "loading", pending != null);
        told = url;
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
            if (!request.isForMainFrame() && Native.frameExternal(target, request.hasGesture())) {
                // WebView does not name the frame that started it, so the question names none.
                if (!browse && admit(framePrompts, PROMPT_BURST, SystemClock.elapsedRealtime())) emit("external", "url", target, "origin", "", "loading", true);
                return true;
            }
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
                if (view != web) return refused();
                Load before = pending;
                WebResourceResponse answer;
                synchronized (navigation) {
                    answer = mainFrame(target, "GET".equals(request.getMethod()));
                }
                if (answer != null && before != null && before == stepping && target.equals(before.url())) awaitMain(() -> leave(view, before));
                else if (pending != before && Uri.parse(target).getPort() >= 0) awaitMain(TarnWebView.this::applyContent);
                return answer;
            }
            Load next = pending;
            Page current = top;
            long start = System.nanoTime();
            Page judge = current != null || next == null ? current : next.page();
            int verdict = Native.verdict(target, judge == null ? null : judge.url(), kind,
                    judge == null ? level : judge.level(), filtered(judge));
            Page coming = next != null && current != null && !next.url().equals(current.url()) ? next.page() : null;
            if (coming != null) verdict = Native.stricter(verdict, Native.verdict(target, coming.url(), kind, coming.level(), filtered(coming)));
            if (judge != null) verdict = Native.stricter(verdict, extensionVerdict(target, judge.url(), judge.level(), coming, kind));
            Hooks.log("verdict=" + verdict + " us=" + (System.nanoTime() - start) / 1000 + " kind=" + kind
                    + " url=" + target + " top=" + (current == null ? null : current.url())
                    + " pending=" + (next == null ? null : next.url()));
            return verdict == Native.VERDICT_ALLOW ? null : refused();
        }

        /** Ends a refused step through the history before its answer comes, so the page on screen and the list stay. */
        private void leave(WebView view, Load step) {
            if (view != web || pending != step) return;
            view.stopLoading();
            endNavigation();
            emit("stopped");
        }

        /** Holds the load WebView asks about until {@code work} is done, such as the scripts for the port of a form's. */
        private void awaitMain(Runnable work) {
            CountDownLatch ready = new CountDownLatch(1);
            Host.onMain(() -> {
                work.run();
                ready.countDown();
            });
            try {
                ready.await(CONTENT_MS, TimeUnit.MILLISECONDS);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }

        private WebResourceResponse mainFrame(String target, boolean get) {
            Load next = pending;
            if (!bringsBack(next) || !target.equals(next.url())) halted = null;
            if (next == null && get && target.equals(stopped)) {
                stopped = null;
                return refused();
            }
            String reason = null;
            int asked = Native.asked(target, get, next == null ? null : next.url(), next != null && next.user(), displaced == null ? null : displaced.url());
            if (asked == Native.DISPLACED) {
                beside = replaced.contains(next.url()) ? null : next;
                pending = next = displaced;
                displaced = null;
            }
            boolean expected = asked == Native.UNDER_WAY || asked == Native.DISPLACED;
            boolean overtaken = !expected && next != null && next.user();
            if (expected) unasked = null;
            // The page of a request refused just before the user's can still start.
            if (!expected || !next.user() || target.equals(refusedFrame)) refusedFrame = null;
            outrun = overtaken ? next : null;
            int site = levelFor(target);
            int pageLevel = expected ? next.level() : Math.max(site, viewLevel);
            int verdict = Native.stricter(Native.verdict(target, target, Native.MAIN_FRAME, pageLevel, true),
                    extensionVerdict(target, target, pageLevel, Native.MAIN_FRAME));
            boolean userStarted = expected && next.user();
            String from = expected ? next.from() : origin();
            if (verdict != Native.VERDICT_BLOCK && intoPrivateNetwork(target, from, userStarted, pageLevel)) {
                if (get && replaced.contains(target)) return refused();
                verdict = Native.VERDICT_BLOCK;
                reason = "local_network";
                emit("shielded", "kind", "local_network", "url", target);
            }
            if (verdict == Native.VERDICT_ALLOW && listed(target, expected && next.asked(), false, overtaken)) {
                refusedFrame = target;
                return refused();
            }
            if (verdict == Native.VERDICT_ALLOW && !expected && javaScriptOn
                    && Native.levelAction(target, site, viewLevel, false) == Native.CONTINUE_NO_JS) {
                verdict = Native.VERDICT_BLOCK;
                reason = "rebuild";
            }
            if (verdict == Native.VERDICT_ALLOW && !expected) {
                if (asked != Native.DISPLACING) displaced = null;
                else if (next.user()) displaced = next;
                if (!replaced.contains(target)) replaced.clear();
                pending = new Load(target, pageLevel, site, from, false);
                appearing = active;
                afterPause(pending.page());
                emit("started");
            }
            Hooks.log("verdict=" + verdict + " main frame url=" + target + " pending=" + (next == null ? null : next.url()));
            if (verdict == Native.VERDICT_ALLOW) return null;
            if (reason == null) reason = verdict == Native.VERDICT_BLOCK ? "shield" : "https_only";
            block(target, reason, overtaken);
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
            boolean users;
            synchronized (navigation) {
                users = (pending == null || bringsBack(pending)) && url != null && url.equals(halted);
                halted = null;
                if (displaced != null && displaced.url().equals(url)) {
                    pending = displaced;
                    displaced = null;
                }
                Load load = pending;
                if (load != null && load.url().equals(url)) pending = new Load(load.page(), load.from(), load.user(), load.shell(), load.anyway(), true);
                else if (url != null && url.equals(answered) && (load == null || !load.brings(url))) refusedUrl = url;
            }
            if (url != null && url.equals(answered) && outrun != null && outrun == pending) {
                if (outrun.url().equals(unasked)) {
                    endIfNoneCame(view, outrun);
                } else {
                    endNavigation();
                    emit("stopped");
                }
            }
            if (url != null && !url.equals(answered) && unaskedRefused(url, users)) {
                view.stopLoading();
                endNavigation();
                if (view.canGoBack()) view.goBack();
                else view.loadUrl("about:blank");
                return;
            }
            if (url == null || !url.equals(refusedUrl)) emit("started");
        }

        /** Whether a page that WebView names only now is one to refuse. */
        private boolean unaskedRefused(String url, boolean users) {
            Load next = pending;
            if (next != null && next.brings(url) || replaced.contains(url)) return false;
            if (listed(url, next != null && next.asked(), false)) return true;
            if (!isWeb(url) || !intoPrivateNetwork(url, origin(), users, Math.max(levelFor(url), viewLevel))) return false;
            blockLocal(url);
            return true;
        }

        @Override
        public void onPageCommitVisible(WebView view, String url) {
            onceDrawn(view);
            if (url != null && url.equals(refusedUrl)) return;
            String hiding = url == null ? null : Native.hidingScript(url);
            if (hiding != null && Native.filtered(url, blocking) && javaScriptOn && Math.max(levelFor(url), viewLevel) != Native.LOCKDOWN) view.evaluateJavascript(hiding, null);
            // The engine tells of a drawn page late, at times once the next one loads or has taken its place.
            if (url != null && url.equals(undrawn)) {
                undrawn = null;
                return;
            }
            Page current = top;
            boolean untold = untold();
            Load next = pending;
            if (!untold && (next == null || !next.started()) && current != null && current.url().equals(url)) return;
            if (!untold && url != null && !url.equals(current == null ? historyUrl(0) : current.url())) return;
            commit(view, untold ? current.url() : url);
            tellTone(view);
        }

        private void commit(WebView view, String url) {
            if (url != null && url.equals(refusedUrl)) return;
            synchronized (navigation) {
                Load next = pending;
                boolean own = next == null || next.brings(url);
                shows(next != null && own ? new Page(url, Math.max(next.level(), levelFor(url)), next.page().own()) : came(url, levelFor(url)));
                if (own) {
                    pending = null;
                    displaced = null;
                    beside = null;
                    replaced.clear();
                    unasked = null;
                    stopped = null;
                    certFailure = null;
                    upgraded.clear();
                    authAttempts.clear();
                }
                refusedUrl = null;
            }
            findCache = null;
            prompts.newPage();
            endPick();
            web.setRaised(false);
            scrolledEnd = false;
            undrawn = null;
            documentStarted = false;
            applyContent();
            emitPage("committed", view, url);
        }

        @Override
        public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {
            emit("history", "canGoBack", goesBack(view), "canGoForward", view.canGoForward());
            Load next = pending;
            Page current = top;
            if (next != null && next.brings(url)) {
                if (!isReload && !next.started() && current != null && !url.equals(current.url()) && withoutFragment(url).equals(withoutFragment(current.url()))) {
                    endNavigation();
                    top = current.at(url);
                    emitSameDocument(view, url);
                } else {
                    commit(view, url);
                    undrawn = url;
                }
                return;
            }
            if (url == null || url.equals(refusedUrl) || current != null && url.equals(current.url())) return;
            boolean locks = javaScriptOn && levelFor(url) == Native.LOCKDOWN && (current == null || levelFor(current.url()) != Native.LOCKDOWN);
            if (next != null || current != null) shows(came(url, next == null ? current.own() : levelFor(url)));
            if (next == null && current != null) {
                // No load started since the last commit: a fragment or history.pushState change.
                if (documentStarted) {
                    documentStarted = false;
                    undrawn = url;
                    emitPage("committed", view, url);
                } else {
                    emitSameDocument(view, url);
                }
            }
            if (locks) stopScripts();
        }

        @Override
        public void onFormResubmission(WebView view, Message dontResend, Message resend) {
            pull.setRefreshing(false);
            endNavigation();
            super.onFormResubmission(view, dontResend, resend);
        }

        @Override
        public void onPageFinished(WebView view, String url) {
            documentStarted = false;
            onceDrawn(view);
            view.getSettings().setCacheMode(WebSettings.LOAD_DEFAULT);
            Load next = pending;
            if (url != null && url.equals(refusedUrl)) {
                if (view.getProgress() == 100 && (usersAgain() || next != null && !next.brings(url))) {
                    endIfNoneCame(view, pending);
                } else if (view.getProgress() == 100 && (next != null || left != null)) {
                    endUnlessWarned();
                    emit("stopped", "loading", pending != null);
                }
                return;
            }
            Page shown = top;
            boolean uncommitted = shown == null || !shown.url().equals(url) || untold();
            CertFailure refused = certFailure;
            if (refused != null && url != null && withoutFragment(refused.url()).equals(withoutFragment(url)) && (uncommitted || next != null)) {
                certFailure = null;
                endNavigation();
                next = null;
                emit("certificate_error", "url", refused.url(), "primary", refused.primary(), "chain", refused.leaf() == null ? List.of() : List.of(hex(refused.leaf())));
            }
            if (next != null && view.getProgress() == 100 && next.brings(url) && usersAgain()) next = pending;
            // Only a load that goes on keeps the progress below 100: this one ended, without a page or at an address WebView never named.
            if (next != null && view.getProgress() == 100) {
                if (next.brings(url) && !next.url().equals(unasked)) {
                    endUnlessWarned();
                    next = pending;
                } else {
                    endIfNoneCame(view, next);
                }
            }
            emit("finished", "url", url, "title", String.valueOf(view.getTitle()),
                    "canGoBack", goesBack(view), "canGoForward", view.canGoForward(),
                    "uncommitted", uncommitted, "loading", next != null && !next.url().equals(url));
            tellTone(view);
        }

        /** Whether the load that ended had only taken the place of the user's, which goes on. */
        private boolean usersAgain() {
            synchronized (navigation) {
                if (displaced == null) return false;
                pending = displaced;
                unasked = pending.url();
                displaced = null;
                return true;
            }
        }

        /** The end told may be that of the page before {@code load}, whose own progress shows only afterwards: one the page did not begin waits for it. */
        private void endIfNoneCame(WebView view, Load load) {
            Host.MAIN.postDelayed(() -> {
                if (view != web || pending != load || view.getProgress() != 100) return;
                endUnlessWarned();
                emit("stopped", "loading", pending != null);
            }, load.asked() || load.url().equals(unasked) ? BEGINS_MS : 0);
        }

        @Override
        public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
            String message = String.valueOf(error.getDescription());
            if (request.isForMainFrame()) {
                Load next = pending;
                if (next == null || next.brings(request.getUrl().toString()) && !usersAgain()) endNavigation();
                documentStarted = false;
                refusedFrame = null;
                view.getSettings().setCacheMode(WebSettings.LOAD_DEFAULT);
            }
            if (request.isForMainFrame() && !message.contains("ERR_ABORTED")) {
                failed = request.getUrl().toString();
                emit("failed", "url", request.getUrl().toString(), "message", message, "errorPage", true);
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
            // A frame's or a picture's certificate ends up here too; only the end of the page's own load tells them apart.
            certFailure = new CertFailure(url, error.getPrimaryError(), leaf);
            handler.cancel();
        }

        @Override
        public void onUnhandledKeyEvent(WebView view, KeyEvent event) {
            super.onUnhandledKeyEvent(view, event);
            if (!view.onCheckIsTextEditor()) Browser.unusedKey(event);
        }

        /** Whether {@code page} asks for a sign-in while one of another scheme or port is on screen, which the shell tells the user. */
        private boolean signInRefused(Page page, String host) {
            Page shown = top;
            if (page == null || shown == null || sameSchemeAndPort(page.url(), shown.url())) return false;
            if (host.equals(Uri.parse(page.url()).getHost())) emit("signInRefused", "url", page.url());
            return true;
        }

        @Override
        public void onReceivedHttpAuthRequest(WebView view, HttpAuthHandler handler, String host, String realm) {
            Load next = pending;
            Page page = next != null ? next.page() : top;
            if (signInRefused(page, host)) {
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
            Load next = pending;
            Page page = next != null ? next.page() : top;
            String host = request.getHost();
            String challenge = "https://" + (host.contains(":") && !host.startsWith("[") ? "[" + host + "]" : host) + ":" + request.getPort() + "/";
            String origin = origin(challenge);
            boolean known = ClientCertificates.answered(builtStore, request);
            int failures = known ? 0 : authAttempts.getOrDefault(origin, 0);
            if (view != web || page == null || signInRefused(page, host) || !known && !active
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
            rebuild(true);
            emit("crashed");
            return true;
        }
    }

    private class Chrome extends WebChromeClient {
        private String refusedLocation;
        private long refusedAt;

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
            data.put("kind", drm ? "protected media" : camera && granted.size() > 1 ? "camera+microphone" : camera ? "camera" : "microphone");
            data.put("origin", origin(request.getOrigin().toString()));
            Page page = top;
            if (page != null) data.put("topOrigin", origin(page.url()));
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
            if (origin.equals(refusedLocation) && SystemClock.elapsedRealtime() - refusedAt < LOCATION_REPEAT_MS) {
                refuseLocation(origin, callback);
                return;
            }
            Map<String, Object> data = new LinkedHashMap<>();
            data.put("kind", "location");
            data.put("origin", origin(origin));
            Page page = top;
            if (page != null) data.put("topOrigin", origin(page.url()));
            prompt((accept, args) -> {
                if (accept) callback.invoke(origin, true, false);
                else refuseLocation(origin, callback);
            }, data);
        }

        /** WebView asks up to ten times in a row for one request it was refused, so the repeats get the same answer. */
        private void refuseLocation(String origin, GeolocationPermissions.Callback callback) {
            refusedLocation = origin;
            refusedAt = SystemClock.elapsedRealtime();
            callback.invoke(origin, false, false);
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
                if (admit(popupNotices, 1, SystemClock.elapsedRealtime())) emit("blocked", "url", "", "reason", "popup_limit", "popup", true);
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
        private final Page from = top;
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
                openPopup(url, from, link, false, true, false);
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
