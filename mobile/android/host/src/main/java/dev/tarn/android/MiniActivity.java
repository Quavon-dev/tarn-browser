// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.app.Activity;
import android.app.ActivityOptions;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Rect;
import android.os.Bundle;
import android.text.TextUtils;
import android.util.DisplayMetrics;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import android.widget.TextView;

import com.longbridge.nsh.NshComponent;
import com.longbridge.nsh.NshComponentContext;

import java.util.Map;

/**
 * The mini window on a tablet: a link from another app in a small window of its own, in freeform
 * at the bounds it asks for, else floating over Tarn. The shell renders its page as
 * {@code tarn.miniwebview}, a {@link TarnWebView} whose view this window holds.
 */
public final class MiniActivity extends Activity {
    private static final int WIDTH_DP = 480;
    private static final int HEIGHT_DP = 720;
    /** {@code mini_window::EVENT}: what the buttons report. */
    private static final String EVENT = "mini";
    private static Page page;
    private TextView title;
    private TextView site;
    private LinearLayout header;
    private boolean closedByShell;

    static NshComponent create(NshComponentContext context) {
        page = new Page(context);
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
        int pad = (int) (12 * metrics.density);
        title = new TextView(this);
        title.setTextSize(16);
        title.setTypeface(title.getTypeface(), android.graphics.Typeface.BOLD);
        site = new TextView(this);
        site.setTextSize(13);
        for (TextView text : new TextView[] {title, site}) {
            text.setSingleLine(true);
            text.setEllipsize(TextUtils.TruncateAt.END);
        }
        LinearLayout heading = new LinearLayout(this);
        heading.setOrientation(LinearLayout.VERTICAL);
        heading.addView(title);
        heading.addView(site);
        Button open = new Button(this);
        open.setText("Open in Tarn");
        open.setOnClickListener(v -> {
            page.web.park();
            page.emit("open");
            startActivity(new Intent(this, BrowserActivity.class).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT));
        });
        ImageButton close = new ImageButton(this);
        close.setImageResource(android.R.drawable.ic_menu_close_clear_cancel);
        close.setBackground(null);
        close.setContentDescription("Close");
        close.setOnClickListener(v -> finish());
        header = new LinearLayout(this);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setPadding(pad, pad / 2, pad / 2, pad / 2);
        header.addView(heading, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
        header.addView(open);
        header.addView(close);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.addView(header);
        View web = page.web.view();
        if (web.getParent() instanceof ViewGroup parent) parent.removeView(web);
        root.addView(web, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));
        setContentView(root);
        page.activity = this;
        page.show();
    }

    /** Out of sight (Home, another app), the mini window closes, so no page runs unseen and out of reach. */
    @Override
    protected void onStop() {
        super.onStop();
        if (!isChangingConfigurations() && !isFinishing()) finish();
    }

    void show(String text, String host, boolean dark) {
        title.setText(text);
        site.setText(host);
        title.setTextColor(dark ? Color.WHITE : Color.BLACK);
        site.setTextColor(Color.GRAY);
        header.setBackgroundColor(dark ? Color.rgb(0x20, 0x20, 0x22) : Color.rgb(0xf4, 0xf4, 0xf5));
        setTitle(text);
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
    static final class Page implements NshComponent {
        final TarnWebView web;
        private final NshComponentContext context;
        private final View placeholder;
        private MiniActivity activity;
        private String title = "";
        private String site = "";
        private boolean dark;

        Page(NshComponentContext context) {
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
                case "miniTitle" -> title = value instanceof String s ? s : "";
                case "miniSite" -> site = value instanceof String s ? s : "";
                default -> {
                    if ("dark".equals(name)) dark = Boolean.TRUE.equals(value);
                    web.setProp(name, value);
                    return;
                }
            }
            show();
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

        void show() {
            if (activity != null) activity.show(title, site, dark);
        }

        void emit(String action) {
            context.emit(EVENT, Map.of("action", action));
        }
    }
}
