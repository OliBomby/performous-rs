// Adapt PortAudio's untyped, possibly null buffers to the C layout of
// safer_ffi::slice. A duplex device may reuse the capture memory for output.
#include <portaudio.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>

_Static_assert(paFloat32 == 1 && paFramesPerBufferUnspecified == 0 &&
    paPrimeOutputBuffersUsingStreamCallback == 8 && paNoFlag == 0, "PortAudio stream flags");
_Static_assert(paAudioScienceHPI == 14 && paHostApiNotFound == -9979, "PortAudio host API");
_Static_assert(offsetof(PaHostApiInfo, name) == 8 && offsetof(PaHostApiInfo, deviceCount) == 8 + sizeof(void*), "host layout");
_Static_assert(offsetof(PaDeviceInfo, name) == sizeof(void*) && offsetof(PaDeviceInfo, maxInputChannels) == 2 * sizeof(void*) + 4, "device layout");

struct InputSamples { const float *data; size_t len; };
struct OutputSamples { float *data; size_t len; };
struct AudioBuffers {
    size_t inputs, outputs;
    int (*capture)(const void *, struct InputSamples);
    int (*play)(const void *, struct OutputSamples);
};

int performous_audio_buffers(const void *in, void *out, unsigned long frames,
    const PaStreamCallbackTimeInfo *time, PaStreamCallbackFlags flags, void *user) {
    (void)time;
    (void)flags;
    const struct AudioBuffers *buffers = user;
    if (!frames) return paContinue;
    const size_t max_channels = PTRDIFF_MAX / sizeof(float) / frames;
    if (buffers->inputs > max_channels || buffers->outputs > max_channels) return paAbort;
    if (in) {
        struct InputSamples samples = { in, frames * buffers->inputs };
        if (!buffers->capture(user, samples)) return paAbort;
    }
    if (out) {
        struct OutputSamples samples = { out, frames * buffers->outputs };
        // PortAudio does not guarantee initialized output. Only lend valid floats.
        memset(out, 0, samples.len * sizeof(float));
        if (!buffers->play(user, samples)) return paAbort;
    }
    return paContinue;
}
