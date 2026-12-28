// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.app.ActivityOptions;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Outline;
import android.graphics.Rect;
import android.graphics.drawable.ColorDrawable;
import android.os.Bundle;
import android.util.DisplayMetrics;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewOutlineProvider;
import android.view.WindowManager;
import android.widget.LinearLayout;

import androidx.activity.ComponentActivity;

import dev.tarn.android.shell.Core;
import dev.tarn.android.tablet.MiniHead;
import dev.tarn.android.tablet.MiniKt;

import java.util.Map;

/**
 * The mini window on a tablet: a link from another app in a small window of its own, in freeform
 * at the bounds it asks for, else floating over Tarn. The shell renders its page as
 * {@code tarn.miniwebview}, a {@link TarnWebView} whose view this window holds.
 */
public final class MiniActivity extends ComponentActivity {
    private static final int WIDTH_DP = 480;
    private static final int HEIGHT_DP = 720;
    private static final int CORNER_DP = 22;
    /** {@code mini_window::EVENT}: what the buttons report. */
    private static final String EVENT = "mini";
    private static Page page;
    private boolean closedByShell;

    static PageHost create(PageHost.Holder context, Core core) {
        page = new Page(context, core);
        return page;
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (page == null || page.activity != null) {
            finish();
            return;
        }
        setFinishOnTouchOutside(false);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL);
        DisplayMetrics metrics = getResources().getDisplayMetrics();
        if (isInMultiWindowMode()) {
            getWindow().setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
        } else {
            getWindow().setLayout(
                    Math.min((int) (WIDTH_DP * metrics.density), metrics.widthPixels * 9 / 10),
                    Math.min((int) (HEIGHT_DP * metrics.density), metrics.heightPixels * 85 / 100));
        }
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.addView(MiniKt.miniHeader(this, page.core, page.head, () -> {
            page.web.park();
            page.emit("open");
            startActivity(new Intent(this, BrowserActivity.class).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT));
        }, this::finish));
        View web = page.web.view();
        if (web.getParent() instanceof ViewGroup parent) parent.removeView(web);
        root.addView(web, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));
        if (!isInMultiWindowMode()) {
            getWindow().setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
            float corner = CORNER_DP * metrics.density;
            root.setClipToOutline(true);
            root.setOutlineProvider(new ViewOutlineProvider() {
                @Override
                public void getOutline(View view, Outline outline) {
                    outline.setRoundRect(0, 0, view.getWidth(), view.getHeight(), corner);
                }
            });
        }
        setContentView(root);
        page.activity = this;
        setTitle(page.head.getTitle());
    }

    /** Out of sight (Home, another app), the mini window closes, so no page runs unseen and out of reach. */
    @Override
    protected void onStop() {
        super.onStop();
        if (!isChangingConfigurations() && !isFinishing()) finish();
    }

    @Override
    protected void onDestroy() {
        if (page != null && page.activity == this) {
            page.activity = null;
            View web = page.web.view();
            if (web.getParent() instanceof ViewGroup parent) parent.removeView(web);
            if (isFinishing() && !closedByShell) page.emit("close");
        }
        super.onDestroy();
    }

    /** The shell's element for the mini window's page; its own view in Tarn's window is empty. */
    static final class Page implements PageHost {
        final TarnWebView web;
        private final PageHost.Holder context;
        private final View placeholder;
        private MiniActivity activity;
        final MiniHead head = new MiniHead();
        final Core core;

        Page(PageHost.Holder context, Core core) {
            this.core = core;
            this.context = context;
            web = new TarnWebView(context, false);
            placeholder = new View(context.getContext());
            launch(context.getContext());
        }

        private static void launch(Context context) {
            Intent intent = new Intent(context, MiniActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            ActivityOptions options = ActivityOptions.makeBasic();
            if (context.getPackageManager().hasSystemFeature(PackageManager.FEATURE_FREEFORM_WINDOW_MANAGEMENT)) {
                DisplayMetrics metrics = context.getResources().getDisplayMetrics();
                int margin = (int) (24 * metrics.density);
                int width = Math.min((int) (WIDTH_DP * metrics.density), metrics.widthPixels / 2);
                int height = Math.min((int) (HEIGHT_DP * metrics.density), metrics.heightPixels - 2 * margin);
                int right = metrics.widthPixels - margin;
                options.setLaunchBounds(new Rect(right - width, margin, right, margin + height));
            }
            context.startActivity(intent, options.toBundle());
        }

        @Override
        public View view() {
            return placeholder;
        }

        @Override
        public void setProp(String name, Object value) {
            switch (name) {
                case "miniTitle" -> {
                    head.setTitle(value instanceof String s ? s : "");
                    if (activity != null) activity.setTitle(head.getTitle());
                }
                case "miniSite" -> head.setSite(value instanceof String s ? s : "");
                case "miniWarning" -> head.setWarning(value instanceof String s ? s : null);
                default -> web.setProp(name, value);
            }
        }

        @Override
        public void command(String name, Object args) {
            web.command(name, args);
        }

        @Override
        public void destroy() {
            if (page == this) page = null;
            web.destroy();
            if (activity != null) {
                activity.closedByShell = true;
                activity.finish();
            }
        }

        void emit(String action) {
            context.emit(EVENT, Map.of("action", action));
        }
    }
}
