// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

final class Native {
    static {
        System.loadLibrary("tarn");
    }

    static final int TYPED = 0;
    static final int LINK = 1;
    static final int POPUP = 2;
    static final int FILE_OPEN = 3;

    static final int ALLOW = 0;
    static final int PROMPT = 1;
    static final int BLOCK = 2;

    static final int REBUILD = 0;
    static final int CONTINUE_JS = 1;
    static final int CONTINUE_NO_JS = 2;
    static final int BLOCK_INSECURE = 3;

    static final int UNDER_WAY = 0;
    static final int DISPLACED = 1;
    static final int DISPLACING = 2;
    static final int UNANNOUNCED = 3;

    static final int VERDICT_ALLOW = 0;
    static final int VERDICT_BLOCK = 1;
    static final int VERDICT_MAKE_HTTPS = 2;

    static final int MAIN_FRAME = 0;
    static final int SUB_FRAME = 1;
    static final int IMAGE = 2;
    static final int STYLE_SHEET = 3;
    static final int SCRIPT = 4;
    static final int FONT = 5;
    static final int MEDIA = 6;
    static final int FETCH = 7;
    static final int OTHER = 10;

    static final String[] LEVELS = {"standard", "strict", "lockdown"};
    static final int STANDARD = 0;
    static final int LOCKDOWN = 2;

    private Native() {}

    static int level(Object name) {
        for (int i = 0; i < LEVELS.length; i++) {
            if (LEVELS[i].equals(name)) return i;
        }
        return LOCKDOWN;
    }

    static int stricter(int a, int b) {
        if (a == VERDICT_BLOCK || b == VERDICT_BLOCK) return VERDICT_BLOCK;
        return Math.max(a, b);
    }

    static native boolean start(Class<?> host, String dataDir, String privateSession);

    static native int warm();

    static native boolean strongKey(int kind, int bits);

    static native int decide(String url, int source);

    static native int levelAction(String url, int site, int view, boolean fromShell);

    static native int remadeLevel(int held, int before, int now);

    static native boolean openedAnyway(String allowed, String hop);
    /** What a main-frame request is while {@code underWay} loads and {@code displaced} waits behind it ({@code nav_policy::Asked}). */
    static native int asked(String target, boolean get, String underWay, boolean user, String displaced);

    static native boolean intoPrivateNetwork(String target, String from, boolean userStarted, int level);

    static native int verdict(String url, String top, int kind, int level, boolean filtered);

    /** Whether the filter lists apply to the page {@code url}, by the tab's {@code blocking} choices. */
    static native boolean filtered(String url, String blocking);

    static native boolean popupAllowed(String opener, String blocking);

    static native String listed(String url, boolean fromShell, String exceptions);

    static native String malware(String url);

    static native String webUrl(String url);

    static native String urlHost(String url);

    static native String hidingScript(String url);

    static native String downloadName(String suggested);

    /** The address an extension's download starts at, upgraded to https where its site's level asks; null when refused. */
    static native String extensionDownloadUrl(String url, int siteLevel);

    /** Whether an extension's download that started at a site of {@code startLevel} may go on to {@code url}. */
    static native boolean extensionDownloadAllowed(String url, int startLevel, int siteLevel);

    static native String storeInstall(String url);

    /** Whether a sign-in sheet waiting for {@code redirect} stops at {@code url} without requesting it. */
    static native boolean authStops(String redirect, String url);

    static native boolean mayAskCredentials(String challenge, String page, int failures);

    static native boolean certAllowed(String url, int primary, byte[] leaf, String exceptions, int level);

    static native int popupBurst();

    static native int promptBurst();

    /** Whether a frame's address of another app is offered as a link's is ({@code nav_policy::frame_external}). */
    static native boolean frameExternal(String url, boolean gesture);

    static native int historyShown();

    static native boolean historyMatches(String shown, String current);

    static native int downloadBurst();

    static native String readerScript(String page, boolean probe);

    static native String pageTextScript(String page, int maxChars);

    static native String resultLinksScript(String page);

    static native boolean browseMayLoad(String url, int site);

    static native String pageSourceScript(String page);

    static native String jsonTextScript(String page);

    static native String iconLinksScript(String page);

    static native String fetchIconScript(String page, String[] urls);

    static native String picker();

    static native String pickRect();

    static native String insertTextScript(String text);

    static native String translationStep(String args);

    static native boolean inserted(String answer);

    static native String pingScript();

    static native String selectedTextScript();

    static native String askSelectionLabel();

    static native String assistantCommandsLabel();

    static native String insertSnippetLabel();

    static native int maxMenuCommands();

    static native String selectionAnswer(String answer);

    static native String extensionMenu(String menu, String ctx);

    static native String mediaAnswer(String answer);

    static native String mediaStateScript();

    static native String keepScript();

    static native String popupSizeScript();

    static native String liveItemsScript(String page);

    static native String scrollScript(double x, double y);

    static native String mediaCommandScript(String action, double seconds);

    static native String muteScript(boolean muted);

    static native double[] snapshotArea(boolean fullPage, double x, double y, double width, double height, double scale);

    static native String findTextScript(String page);

    static native String[] findSnippets(String text, String query);

    static native String siteStylesScript(String host, String css, String[] zaps, String theme);

    static native String themeStylesScript(String theme);

    static native String[] themeOrigins(String theme);

    static native String[] siteOrigins(String host, String page);

    static native String alwaysVisibleScript();

    static native String pageColorScript();

    /** {@code pageColorScript}'s answer as red, green and blue from 0 to 1, or null. */
    static native float[] pageColor(String answer);

    static native String tarnPageScript(String source, int view, String levels, int fallback, String blocking);

    static native String[] siteScripts(String scripts, int view, String levels, int fallback);

    static native String siteScriptWorld();

    static native String downloadFolder(String name);

    static native long burstWindowMs();

    static native String[] extensionWorlds(String store);

    static native String extensionLoader();

    static native String extensionPageScript(String host, String bootstrap);

    static native int extensionVerdict(String store, String url, String top, int level, String next, int nextLevel, int kind);

    static native int extensionPageVerdict(String rules, String url, int kind, int level);

    static native Object[] extensionResource(String store, String url);
}
