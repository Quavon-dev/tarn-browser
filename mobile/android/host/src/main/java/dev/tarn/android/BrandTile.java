// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android;

import android.content.res.AssetManager;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.util.Base64;

import androidx.core.graphics.PathParser;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/** A brand's white glyph on a rounded tile in its colour: a pinned app's icon before its first visit. */
final class BrandTile {
    private static final int SIZE = 64;
    private static final float RADIUS = 14;
    private static final float INSET = 14;
    private static final float SCALE = 1.5f;

    private BrandTile() {
    }

    static String png(AssetManager assets, String slug, int color) throws IOException {
        Path glyph = PathParser.createPathFromPathData(outline(assets, slug));
        Bitmap tile = Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(tile);
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setColor(color);
        canvas.drawRoundRect(0, 0, SIZE, SIZE, RADIUS, RADIUS, paint);
        paint.setColor(Color.WHITE);
        canvas.translate(INSET, INSET);
        canvas.scale(SCALE, SCALE);
        canvas.drawPath(glyph, paint);
        ByteArrayOutputStream png = new ByteArrayOutputStream();
        tile.compress(Bitmap.CompressFormat.PNG, 100, png);
        tile.recycle();
        return "data:image/png;base64," + Base64.encodeToString(png.toByteArray(), Base64.NO_WRAP);
    }

    private static String outline(AssetManager assets, String slug) throws IOException {
        ByteArrayOutputStream svg = new ByteArrayOutputStream();
        try (InputStream in = assets.open(slug + ".svg")) {
            byte[] chunk = new byte[4096];
            for (int read = in.read(chunk); read > 0; read = in.read(chunk)) svg.write(chunk, 0, read);
        }
        String text = new String(svg.toByteArray(), StandardCharsets.UTF_8);
        int from = text.indexOf(" d=\"") + 4;
        return text.substring(from, text.indexOf('"', from));
    }
}
