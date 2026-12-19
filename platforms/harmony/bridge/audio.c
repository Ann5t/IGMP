// Keep the SDK's exact callback signatures and constants on the C side.
#define _POSIX_C_SOURCE 200809L
#include <time.h>
#include <ohaudio/native_audiostreambuilder.h>
#include <ohaudio/native_audiorenderer.h>
#include <hilog/log.h>
#include <stdint.h>
#include <string.h>

extern void igmp_fill(void *context, int16_t *out, size_t samples);
extern void igmp_lost(void *context);
extern void igmp_interrupt(void);

static OH_AudioData_Callback_Result write_audio(OH_AudioRenderer *renderer, void *context,
                                                 void *data, int32_t bytes) {
    (void)renderer;
    if (!context || !data || bytes <= 0 || bytes % 4 != 0) {
        if (data && bytes > 0) memset(data, 0, (size_t)bytes);
        return AUDIO_DATA_CALLBACK_RESULT_INVALID;
    }
    igmp_fill(context, data, (size_t)bytes / sizeof(int16_t));
    return AUDIO_DATA_CALLBACK_RESULT_VALID;
}

static void interrupted(OH_AudioRenderer *renderer, void *context,
                        OH_AudioInterrupt_ForceType type, OH_AudioInterrupt_Hint hint) {
    (void)renderer; (void)context; (void)type;
    if (hint == AUDIOSTREAM_INTERRUPT_HINT_PAUSE || hint == AUDIOSTREAM_INTERRUPT_HINT_STOP) {
        igmp_interrupt();
    }
}

static void route(OH_AudioRenderer *renderer, void *context, OH_AudioStream_DeviceChangeReason reason) {
    (void)renderer; (void)context;
    if (reason == REASON_OLD_DEVICE_UNAVAILABLE) igmp_interrupt();
}

static void failed(OH_AudioRenderer *renderer, void *context, OH_AudioStream_Result error) {
    (void)renderer; (void)error;
    igmp_lost(context);
}

int igmp_audio_open(void *context, OH_AudioRenderer **renderer, int32_t block) {
    OH_AudioStreamBuilder *builder = NULL;
    *renderer = NULL;
    if (OH_AudioStreamBuilder_Create(&builder, AUDIOSTREAM_TYPE_RENDERER)) return -1;
    // Normal music mode. AAudio, Android services and Java are never involved.
    int err = OH_AudioStreamBuilder_SetSamplingRate(builder, 48000) ||
              OH_AudioStreamBuilder_SetChannelCount(builder, 2) ||
              OH_AudioStreamBuilder_SetSampleFormat(builder, AUDIOSTREAM_SAMPLE_S16LE) ||
              OH_AudioStreamBuilder_SetEncodingType(builder, AUDIOSTREAM_ENCODING_TYPE_RAW) ||
              OH_AudioStreamBuilder_SetLatencyMode(builder, AUDIOSTREAM_LATENCY_MODE_NORMAL) ||
              OH_AudioStreamBuilder_SetRendererInfo(builder, AUDIOSTREAM_USAGE_MUSIC) ||
              OH_AudioStreamBuilder_SetRendererWriteDataCallback(builder, write_audio, context) ||
              OH_AudioStreamBuilder_SetRendererInterruptCallback(builder, interrupted, context) ||
              OH_AudioStreamBuilder_SetRendererOutputDeviceChangeCallback(builder, route, context) ||
              OH_AudioStreamBuilder_SetRendererErrorCallback(builder, failed, context);
    if (!err) {
        // Ask for one 50 ms mixer block per callback on the normal route.
        // A rejected hint leaves the system default usable. write_audio
        // always honours the byte count supplied by the system.
        if (OH_AudioStreamBuilder_SetFrameSizeInCallback(builder, block)) {
            OH_LOG_Print(LOG_APP, LOG_WARN, 0x1001, "IGMP", "OHAudio using default callback size");
        }
        err = OH_AudioStreamBuilder_GenerateRenderer(builder, renderer);
    }
    OH_AudioStreamBuilder_Destroy(builder);
    // The owner must release even a partially initialized renderer.
    if (err || !*renderer || OH_AudioRenderer_Start(*renderer)) return -1;
    int32_t actual = 0;
    if (!OH_AudioRenderer_GetFrameSizeInCallback(*renderer, &actual)) {
        OH_LOG_Print(LOG_APP, LOG_INFO, 0x1001, "IGMP",
                     "OHAudio requested=%{public}d callback_frames=%{public}d", block, actual);
    }
    return 0;
}

int64_t igmp_audio_underflows(OH_AudioRenderer *renderer) {
    uint32_t count = 0;
    if (OH_AudioRenderer_GetUnderflowCount(renderer, &count)) return -1;
    return (int64_t)count;
}

static void report(OH_AudioRenderer *renderer) {
    int64_t count = igmp_audio_underflows(renderer);
    int64_t frames = 0;
    if (count >= 0 && !OH_AudioRenderer_GetFramesWritten(renderer, &frames)) {
        OH_LOG_Print(LOG_APP, LOG_INFO, 0x1001, "IGMP",
                     "OHAudio frames=%{public}lld underruns=%{public}u", (long long)frames, (unsigned)count);
    }
}

int igmp_audio_pause(OH_AudioRenderer *renderer) {
    report(renderer);
    OH_AudioStream_State state;
    if (!OH_AudioRenderer_GetCurrentState(renderer, &state) &&
        (state == AUDIOSTREAM_STATE_PAUSED || state == AUDIOSTREAM_STATE_STOPPED)) return 0;
    return OH_AudioRenderer_Pause(renderer);
}

int igmp_audio_resume(OH_AudioRenderer *renderer) {
    return OH_AudioRenderer_Start(renderer);
}

int igmp_audio_close(OH_AudioRenderer *renderer) {
    report(renderer);
    OH_AudioRenderer_Stop(renderer);
    return OH_AudioRenderer_Release(renderer);
}
