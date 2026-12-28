// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.Context;
import android.view.MotionEvent;
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout;

/**
 * Pull to reload, only for a touch that starts with the page at its top and that the page itself
 * hands on past that top: a page scrolling an element of its own, or one that turns overscroll
 * off, keeps the gesture.
 */
final class PullLayout extends SwipeRefreshLayout {
    private PageView page;
    private boolean fromTop;
    private boolean pressing;

    PullLayout(Context context) {
        super(context);
        setOnChildScrollUpCallback((parent, child) -> {
            if (page == null || page.canScrollVertically(-1)) return true;
            return !(pressing || fromTop && page.reachedTop());
        });
    }

    void setPage(PageView page) {
        this.page = page;
    }

    @Override
    public boolean onInterceptTouchEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_DOWN || page == null) return super.onInterceptTouchEvent(event);
        fromTop = !page.canScrollVertically(-1) && !page.raised();
        page.forgetTop();
        pressing = fromTop;
        try {
            return super.onInterceptTouchEvent(event);
        } finally {
            pressing = false;
        }
    }
}
