// The C library for the browser build: only what libwebp and libdeflate use. See ../tool.sh.
#pragma once
#include <stddef.h>

// In crates/wasm-libc, under names of their own.
void* malloc(size_t size) __asm__("firecraft_malloc");
void* calloc(size_t count, size_t size) __asm__("firecraft_calloc");
void free(void* p) __asm__("firecraft_free");
void qsort(void* base, size_t count, size_t size, int (*compare)(const void*, const void*))
    __asm__("firecraft_qsort");

static inline void* bsearch(const void* key, const void* base, size_t count, size_t size,
                            int (*compare)(const void*, const void*)) {
  size_t low = 0, high = count;
  while (low < high) {
    const size_t mid = low + (high - low) / 2;
    const void* const at = (const char*)base + mid * size;
    const int c = compare(key, at);
    if (c == 0) return (void*)at;
    if (c < 0) high = mid; else low = mid + 1;
  }
  return NULL;
}

static inline int abs(int v) { return v < 0 ? -v : v; }
