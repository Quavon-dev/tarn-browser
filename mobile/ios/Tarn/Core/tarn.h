// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN

// `mobile/ios/src/shell.rs`. Main thread only; `take` is called at most once, before the call returns.
typedef void (*TarnTake)(void *to, const uint8_t *bytes, size_t count);
typedef void (*TarnTakeShapes)(void *to, const float *numbers, size_t count);
// Called from any thread.
typedef void (*TarnWake)(void);
typedef void (*TarnEmit)(uint64_t page, const uint8_t *event, size_t count);
// Main thread only; gives `take` a PNG, or nothing.
typedef void (*TarnTile)(const char *slug, uint32_t rgb, void *to, TarnTake take);
typedef struct TarnPage TarnPage;

void tarn_open(TarnWake wake, TarnTile tile, void *to, TarnTake take);
void tarn_launched(void);
void tarn_call(const char *command, void *to, TarnTake take);
void tarn_image(const char *name, void *to, TarnTake take);
// Any thread; null takes the key out. Gives `take` only why it failed.
void tarn_key(const char *account, const char *_Nullable key, void *to, TarnTake take);
void tarn_frame(float width, float height, float seconds, const float *_Nullable pointer, size_t count, bool still, void *to, TarnTakeShapes take);

TarnPage *tarn_page_new(const char *kind, const char *view, uint64_t page, TarnEmit emit);
UIView *tarn_page_view(const TarnPage *page);
void tarn_page_set(TarnPage *page, const char *name, const char *value);
void tarn_page_command(TarnPage *page, const char *name, const char *args);
void tarn_page_free(TarnPage *page);

NS_ASSUME_NONNULL_END
