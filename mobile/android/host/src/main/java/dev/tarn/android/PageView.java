// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.Context;
import android.graphics.Rect;
import android.os.Bundle;
import android.view.ActionMode;
import android.view.KeyEvent;
import android.view.Menu;
import android.view.MenuItem;
import android.view.View;
import android.view.WindowInsets;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.webkit.WebView;
import androidx.core.view.WindowInsetsCompat;
import dev.tarn.android.shell.ReaderPlace;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.function.BiConsumer;
import java.util.function.Consumer;
import java.util.function.Supplier;

final class PageView extends WebView implements ReaderPlace {
    private static final int ASK = 0x7a5e0000;
    private static final int ORDER = 200;
    private static final int EXTENSION = 0x7a5f0000;
    private static final int SNIPPET = 0x7a5d0000;
    private static final int SEARCH = 0x7a5c0000;
    private final boolean noPersonalizedLearning;
    private Supplier<List<String>> assistantMenu = () -> null;
    private BiConsumer<String, Runnable> askAssistant = (command, read) -> read.run();
    private ExtensionMenu extensionMenu;
    private Runnable insertSnippet = () -> {};
    private Supplier<String> searchMenu = () -> null;
    private Consumer<Runnable> search = Runnable::run;
    private boolean topReached;
    private boolean raised;
    private int covered;
    private Consumer<Boolean> pastEnd = down -> {};
    private AccessibilityNodeProvider page;
    private Nodes nodes;

    /** What the tab's extensions add to a selection's toolbar, as `Native.extensionMenu` lists it. */
    interface ExtensionMenu {
        JSONArray groups();

        /** `read` runs once the selection's text is read, which needs the selection to stay until then. */
        void choose(String install, String id, Runnable read);
    }

    PageView(Context context, boolean noPersonalizedLearning) {
        super(context);
        this.noPersonalizedLearning = noPersonalizedLearning;
    }

    @Override
    public AccessibilityNodeProvider getAccessibilityNodeProvider() {
        AccessibilityNodeProvider now = super.getAccessibilityNodeProvider();
        if (now != page) {
            page = now;
            nodes = now == null ? null : new Nodes(now);
        }
        return nodes;
    }

    @Override
    public Runnable readerPlace() {
        Nodes from = nodes;
        if (from == null || from.stands == null) return null;
        int at = from.stands;
        return () -> from.performAction(at, AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null);
    }

    /** The page's own nodes, and which of them a screen reader stands on. */
    private final class Nodes extends AccessibilityNodeProvider {
        private final AccessibilityNodeProvider page;
        private Integer stands;

        Nodes(AccessibilityNodeProvider page) {
            this.page = page;
        }

        @Override
        public boolean performAction(int id, int action, Bundle arguments) {
            boolean done = page.performAction(id, action, arguments);
            if (done && action == AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS) createAccessibilityNodeInfo(id);
            if (action == AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS && stands != null && stands == id) stands = null;
            return done;
        }

        @Override
        public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
            AccessibilityNodeInfo node = page.createAccessibilityNodeInfo(id);
            // A step from element to element moves within the page, and shows only here.
            if (node != null && node.isAccessibilityFocused() && !Objects.equals(stands, id)) {
                stands = id;
                Rect at = new Rect();
                node.getBoundsInScreen(at);
                post(() -> uncover(at));
            }
            return node;
        }

        @Override
        public void addExtraDataToAccessibilityNodeInfo(int id, AccessibilityNodeInfo info, String key, Bundle arguments) {
            page.addExtraDataToAccessibilityNodeInfo(id, info, key, arguments);
        }

        @Override
        public List<AccessibilityNodeInfo> findAccessibilityNodeInfosByText(String text, int id) {
            return page.findAccessibilityNodeInfosByText(text, id);
        }

        @Override
        public AccessibilityNodeInfo findFocus(int focus) {
            return page.findFocus(focus);
        }
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        InputConnection connection = super.onCreateInputConnection(info);
        if (noPersonalizedLearning) info.imeOptions |= EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        return connection;
    }

    @Override
    public WindowInsets dispatchApplyWindowInsets(WindowInsets insets) {
        covered = WindowInsetsCompat.toWindowInsetsCompat(insets).getInsets(WindowInsetsCompat.Type.systemBars()).bottom;
        return super.dispatchApplyWindowInsets(insets);
    }

    /** Where the page has nothing left to scroll, what a screen reader steps to can lie beneath the bar, or above the screen once the page is raised. */
    private void uncover(Rect at) {
        int[] place = new int[2];
        getLocationOnScreen(place);
        at.offset(0, -place[1]);
        if (at.height() > getHeight() - covered) return;
        if (raised ? at.top < covered : at.bottom > getHeight() - covered && !canScrollVertically(1)) pastEnd.accept(!raised);
    }

    @Override
    protected void onOverScrolled(int scrollX, int scrollY, boolean clampedX, boolean clampedY) {
        super.onOverScrolled(scrollX, scrollY, clampedX, clampedY);
        if (clampedY && scrollY == 0) topReached = true;
    }

    @Override
    protected boolean overScrollBy(int byX, int byY, int scrollX, int scrollY, int rangeX, int rangeY, int maxX, int maxY, boolean touch) {
        if (byY > 0 && !canScrollVertically(1)) pastEnd.accept(true);
        return super.overScrollBy(byX, byY, scrollX, scrollY, rangeX, rangeY, maxX, maxY, touch);
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int key = event.getAction() == KeyEvent.ACTION_DOWN ? event.getKeyCode() : KeyEvent.KEYCODE_UNKNOWN;
        boolean down = key == KeyEvent.KEYCODE_PAGE_DOWN || key == KeyEvent.KEYCODE_MOVE_END;
        boolean up = key == KeyEvent.KEYCODE_PAGE_UP || key == KeyEvent.KEYCODE_MOVE_HOME;
        if ((down || up && raised) && !canScrollVertically(down ? 1 : -1)) pastEnd.accept(down);
        return super.dispatchKeyEvent(event);
    }

    /** {@code pulled} runs when the user goes on past the end of the page, or with false back from there by a key or a screen reader. */
    void setPastEnd(Consumer<Boolean> pulled) {
        pastEnd = pulled;
    }

    /** Whether the page was told to stand at its end, which lifts it clear of the bar. */
    boolean raised() {
        return raised;
    }

    void setRaised(boolean raised) {
        this.raised = raised;
    }

    boolean reachedTop() {
        return topReached;
    }

    void forgetTop() {
        topReached = false;
    }

    void setAssistantMenu(Supplier<List<String>> commands, BiConsumer<String, Runnable> ask) {
        assistantMenu = commands;
        askAssistant = ask;
    }

    /** {@code search} gets what closes the menu once the selected text is read. */
    void setSearchMenu(Supplier<String> label, Consumer<Runnable> search) {
        searchMenu = label;
        this.search = search;
    }

    void setSnippetMenu(Runnable insert) {
        insertSnippet = insert;
    }

    void setExtensionMenu(ExtensionMenu menu) {
        extensionMenu = menu;
    }

    @Override
    public ActionMode startActionMode(ActionMode.Callback callback, int type) {
        return super.startActionMode(new AssistantCallback(callback), type);
    }

    /**
     * The floating toolbar shows no submenus, so the commands follow in its overflow, then each
     * extension entry that can be chosen, named with its extension.
     */
    private final class AssistantCallback extends ActionMode.Callback2 {
        private final ActionMode.Callback wrapped;
        private List<String> commands;
        private final List<String[]> extensions = new ArrayList<>();

        AssistantCallback(ActionMode.Callback wrapped) {
            this.wrapped = wrapped;
        }

        @Override
        public boolean onCreateActionMode(ActionMode mode, Menu menu) {
            if (!wrapped.onCreateActionMode(mode, menu)) return false;
            if (getHitTestResult().getType() == HitTestResult.EDIT_TEXT_TYPE) menu.add(Menu.NONE, SNIPPET, ORDER - 1, Native.insertSnippetLabel());
            String label = searchMenu.get();
            if (label != null) menu.add(Menu.NONE, SEARCH, ORDER - 2, label);
            commands = assistantMenu.get();
            if (commands != null) {
                menu.add(Menu.NONE, ASK, ORDER, Native.askSelectionLabel());
                String to = Native.assistantCommandsLabel();
                for (int i = 0; i < commands.size(); i++) menu.add(Menu.NONE, ASK + 1 + i, ORDER + 1 + i, to + " " + commands.get(i));
            }
            extensions.clear();
            JSONArray groups = extensionMenu == null ? new JSONArray() : extensionMenu.groups();
            for (int g = 0; g < groups.length(); g++) {
                JSONObject group = groups.optJSONObject(g);
                JSONArray rows = group == null ? null : group.optJSONArray("rows");
                for (int r = 0; rows != null && r < rows.length(); r++) {
                    JSONObject row = rows.optJSONObject(r);
                    if (row == null || row.isNull("id")) continue;
                    int at = extensions.size();
                    extensions.add(new String[] {row.optString("install"), row.optString("id")});
                    MenuItem item = menu.add(Menu.NONE, EXTENSION + at, ORDER + 100 + at, group.optString("title") + ": " + row.optString("title").trim());
                    item.setEnabled(row.optBoolean("enabled"));
                    if (row.optBoolean("checkable")) item.setCheckable(true).setChecked(row.optBoolean("checked"));
                }
            }
            return true;
        }

        @Override
        public boolean onPrepareActionMode(ActionMode mode, Menu menu) {
            return wrapped.onPrepareActionMode(mode, menu);
        }

        @Override
        public boolean onActionItemClicked(ActionMode mode, MenuItem item) {
            if (item.getItemId() == SNIPPET) {
                insertSnippet.run();
                mode.finish();
                return true;
            }
            if (item.getItemId() == SEARCH) {
                search.accept(mode::finish);
                return true;
            }
            int chosen = item.getItemId() - EXTENSION;
            if (chosen >= 0 && chosen < extensions.size() && extensionMenu != null) {
                extensionMenu.choose(extensions.get(chosen)[0], extensions.get(chosen)[1], mode::finish);
                return true;
            }
            int at = item.getItemId() - ASK;
            if (commands == null || at < 0 || at > commands.size()) return wrapped.onActionItemClicked(mode, item);
            askAssistant.accept(at == 0 ? null : commands.get(at - 1), mode::finish);
            return true;
        }

        @Override
        public void onDestroyActionMode(ActionMode mode) {
            wrapped.onDestroyActionMode(mode);
        }

        @Override
        public void onGetContentRect(ActionMode mode, View view, Rect outRect) {
            if (wrapped instanceof ActionMode.Callback2 positioned) {
                positioned.onGetContentRect(mode, view, outRect);
            } else {
                super.onGetContentRect(mode, view, outRect);
            }
        }
    }
}
