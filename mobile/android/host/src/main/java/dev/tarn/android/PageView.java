// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.Context;
import android.graphics.Rect;
import android.view.ActionMode;
import android.view.Menu;
import android.view.MenuItem;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.webkit.WebView;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.Supplier;

final class PageView extends WebView {
    private static final int ASK = 0x7a5e0000;
    private static final int ORDER = 200;
    private static final int EXTENSION = 0x7a5f0000;
    private static final int SNIPPET = 0x7a5d0000;
    private final boolean noPersonalizedLearning;
    private Supplier<List<String>> assistantMenu = () -> null;
    private Consumer<String> askAssistant = command -> {};
    private ExtensionMenu extensionMenu;
    private Runnable insertSnippet = () -> {};
    private boolean topReached;

    /** What the tab's extensions add to a selection's toolbar, as `Native.extensionMenu` lists it. */
    interface ExtensionMenu {
        JSONArray groups();

        void choose(String install, String id);
    }

    PageView(Context context, boolean noPersonalizedLearning) {
        super(context);
        this.noPersonalizedLearning = noPersonalizedLearning;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        InputConnection connection = super.onCreateInputConnection(info);
        if (noPersonalizedLearning) info.imeOptions |= EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        return connection;
    }

    @Override
    protected void onOverScrolled(int scrollX, int scrollY, boolean clampedX, boolean clampedY) {
        super.onOverScrolled(scrollX, scrollY, clampedX, clampedY);
        if (clampedY && scrollY == 0) topReached = true;
    }

    boolean reachedTop() {
        return topReached;
    }

    void forgetTop() {
        topReached = false;
    }

    void setAssistantMenu(Supplier<List<String>> commands, Consumer<String> ask) {
        assistantMenu = commands;
        askAssistant = ask;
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
            int chosen = item.getItemId() - EXTENSION;
            if (chosen >= 0 && chosen < extensions.size() && extensionMenu != null) {
                extensionMenu.choose(extensions.get(chosen)[0], extensions.get(chosen)[1]);
                mode.finish();
                return true;
            }
            int at = item.getItemId() - ASK;
            if (commands == null || at < 0 || at > commands.size()) return wrapped.onActionItemClicked(mode, item);
            askAssistant.accept(at == 0 ? null : commands.get(at - 1));
            mode.finish();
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
