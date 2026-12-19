// One UI-thread surface. The DMA queue never determines the audio schedule.
#include <native_buffer/native_buffer.h>
#include <native_window/external_window.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <poll.h>
#include <unistd.h>
#include <errno.h>

extern int igmp_frame(uint32_t w, uint32_t h, float scale,
                      void *pixels, size_t bytes, int reset);

static struct {
    OHNativeWindow *target;
    uint8_t *image;
    int w, h;
    int needs_present;
} screen;

int igmp_set_window(const char *id) {
    if (screen.target) {
        // Called on the UI thread, between frames with no outstanding slot.
        OH_NativeWindow_CleanCache(screen.target);
        OH_NativeWindow_DestroyNativeWindow(screen.target);
    }
    free(screen.image);
    memset(&screen, 0, sizeof screen);
    if (!*id) return 0;
    errno = 0;
    char *end = NULL;
    uint64_t token = strtoull(id, &end, 10);
    if (errno || !token || *end || *id == '-') return -1;
    OHNativeWindow *target = NULL;
    if (OH_NativeWindow_CreateNativeWindowFromSurfaceId(token, &target) || !target) return -1;
    uint64_t usage = NATIVEBUFFER_USAGE_CPU_WRITE | NATIVEBUFFER_USAGE_MEM_DMA;
    if (OH_NativeWindow_NativeWindowHandleOpt(target, SET_FORMAT, NATIVEBUFFER_PIXEL_FMT_RGBA_8888) ||
        OH_NativeWindow_NativeWindowHandleOpt(target, SET_USAGE, usage) ||
        OH_NativeWindow_NativeWindowSetScalingModeV2(target, OH_SCALING_MODE_NO_SCALE_CROP_V2)) {
        OH_NativeWindow_DestroyNativeWindow(target);
        return -1;
    }
    screen.target = target;
    return 1;
}

static int copy_to_display(OHNativeWindowBuffer *slot) {
    OH_NativeBuffer *mapped = NULL;
    if (OH_NativeBuffer_FromNativeWindowBuffer(slot, &mapped) || !mapped) return 0;
    OH_NativeBuffer_Config c = {0};
    OH_NativeBuffer_GetConfig(mapped, &c);
    const BufferHandle *info = OH_NativeWindow_GetBufferHandleFromNative(slot);
    const size_t row = (size_t)screen.w * 4;
    if (!info || info->size <= 0 || c.width != screen.w || c.height != screen.h ||
        c.format != NATIVEBUFFER_PIXEL_FMT_RGBA_8888 || c.stride < (int)row ||
        (int64_t)c.stride * screen.h > info->size) return 0;
    void *base = NULL;
    if (OH_NativeBuffer_Map(mapped, &base)) return 0;
    if (base) {
        for (int y = 0; y < screen.h; ++y) {
            memcpy((uint8_t *)base + (size_t)y * c.stride, screen.image + y * row, row);
        }
    }
    return OH_NativeBuffer_Unmap(mapped) == 0 && base != NULL;
}

int igmp_present(int w, int h, float scale) {
    if (!screen.target || w < 1 || h < 1 || w > 8192 || h > 8192 ||
        (int64_t)w * h > 16777216) return -1;
    const size_t size = (size_t)w * h * 4;
    int changed = screen.w != w || screen.h != h;
    if (changed) {
        if (OH_NativeWindow_NativeWindowHandleOpt(screen.target, SET_BUFFER_GEOMETRY, w, h)) return -2;
        uint8_t *next = realloc(screen.image, size);
        if (!next) return -3;
        screen.image = next;
        screen.w = w; screen.h = h;
    }
    int status = igmp_frame(w, h, scale, screen.image, size, changed);
    if (status < 0 || (!status && !screen.needs_present)) return status;
    screen.needs_present = 1;
    OHNativeWindowBuffer *slot = NULL;
    int fd = -1;
    int rc = OH_NativeWindow_NativeWindowRequestBuffer(screen.target, &slot, &fd);
    int ready = 1;
    if (fd >= 0) {
        struct pollfd fence = {.fd = fd, .events = POLLIN};
        ready = poll(&fence, 1, 0) == 1 && (fence.revents & POLLIN);
        close(fd);
    }
    if (rc || !slot) return 2;
    if (!ready || !copy_to_display(slot)) {
        OH_NativeWindow_NativeWindowAbortBuffer(screen.target, slot);
        return 2;
    }
    if (OH_NativeWindow_NativeWindowFlushBuffer(screen.target, slot, -1, (Region){0})) return 2;
    screen.needs_present = 0;
    return 1;
}
