// The Rust core's C interface (mobile/swift/core/src/lib.rs).
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef void (*tarn_deliver_fn)(void *ctx, const uint8_t *bytes, size_t len, bool ok);
typedef void (*tarn_fetch_fn)(const char *url, uint64_t max, void *ctx, tarn_deliver_fn deliver);
typedef void (*tarn_wake_fn)(void);
typedef void (*tarn_wipe_fn)(const char *uuid);

void tarn_start(const char *dir, tarn_fetch_fn fetch, tarn_wake_fn wake, tarn_wipe_fn wipe);
char *tarn_call(const char *request);
void tarn_free(char *s);
