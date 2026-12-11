// Silent macOS default-output probe. Only the AudioUnit client format changes.
#include <AudioToolbox/AudioToolbox.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

typedef struct Run Run;
extern Run *probe_new(double rate, uint32_t maximum);
extern bool probe_render(Run *, uint32_t frames, float *left, float *right);
extern void probe_finish(Run *);

#define CHECK(call) do { OSStatus err = (call); if (err) { \
    fprintf(stderr, "%s: %d\n", #call, (int)err); exit(1); } } while (0)

enum { ready, rendering, done, failed };
typedef struct {
    Run *run;
    _Atomic int phase;
    UInt32 maximum, smallest, largest, calls, gaps, overruns, stop_at;
    bool first;
    double rate, next_sample, worst_us;
} Stream;

static OSStatus render(void *context, AudioUnitRenderActionFlags *flags,
                       const AudioTimeStamp *time, UInt32 bus, UInt32 frames,
                       AudioBufferList *audio) {
    Stream *s = context;
    *flags |= kAudioUnitRenderAction_OutputIsSilence;
    if (bus || !frames || frames > s->maximum || !audio || audio->mNumberBuffers != 2 ||
        !(time->mFlags & kAudioTimeStampSampleTimeValid)) goto error;
    for (int i = 0; i < 2; ++i) {
        AudioBuffer *b = &audio->mBuffers[i];
        if (!b->mData || b->mNumberChannels != 1 ||
            b->mDataByteSize != frames * sizeof(float)) goto error;
        memset(b->mData, 0, b->mDataByteSize);
    }
    // Core Audio supplies disjoint Float32 planes. Never lend the run twice,
    // including during a stop or unexpected concurrent callback.
    int expected = ready;
    if (!atomic_compare_exchange_strong(&s->phase, &expected, rendering)) {
        if (expected == done) return noErr;
        goto error;
    }
    uint64_t start = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    if (!s->first && time->mSampleTime != s->next_sample) ++s->gaps;
    s->first = false;
    s->next_sample = time->mSampleTime + frames;
    if (frames < s->smallest) s->smallest = frames;
    if (frames > s->largest) s->largest = frames;
    bool ok = probe_render(s->run, frames, audio->mBuffers[0].mData, audio->mBuffers[1].mData);
    for (int i = 0; i < 2; ++i)
        memset(audio->mBuffers[i].mData, 0, frames * sizeof(float));
    if (!ok) goto error;
    double us = (clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - start) / 1000.0;
    if (us > s->worst_us) s->worst_us = us;
    if (us > frames * 1e6 / s->rate) ++s->overruns;
    expected = rendering;
    int next = ++s->calls == s->stop_at ? done : ready;
    if (atomic_compare_exchange_strong(&s->phase, &expected, next))
        return noErr;
error:
    atomic_store(&s->phase, failed);
    return kAudio_ParamError;
}

static void play(AudioUnit unit, Stream *s, UInt32 stop_at) {
    s->stop_at = stop_at;
    s->first = true; // a restarted unit may have a new sample-time origin
    atomic_store(&s->phase, ready);
    CHECK(AudioOutputUnitStart(unit));
    for (int i = 0; i < 500 && atomic_load(&s->phase) < done; ++i) usleep(10000);
    bool completed = atomic_load(&s->phase) == done;
    CHECK(AudioOutputUnitStop(unit));
    if (!completed || atomic_load(&s->phase) != done) {
        fprintf(stderr, "callback failed or timed out\n");
        exit(1);
    }
}

static void cycle(bool interrupt) {
    AudioComponentDescription desc = {
        kAudioUnitType_Output, kAudioUnitSubType_DefaultOutput, kAudioUnitManufacturer_Apple, 0, 0
    };
    AudioComponent component = AudioComponentFindNext(NULL, &desc);
    if (!component) exit(1);
    AudioUnit unit;
    CHECK(AudioComponentInstanceNew(component, &unit));
    Stream s = {.smallest = UINT32_MAX};
    UInt32 size = sizeof(s.rate);
    CHECK(AudioUnitGetProperty(unit, kAudioUnitProperty_SampleRate, kAudioUnitScope_Output,
                               0, &s.rate, &size));
    AudioStreamBasicDescription format = {
        .mSampleRate = s.rate, .mFormatID = kAudioFormatLinearPCM,
        .mFormatFlags = kAudioFormatFlagsNativeFloatPacked | kAudioFormatFlagIsNonInterleaved,
        .mBytesPerPacket = sizeof(float), .mFramesPerPacket = 1,
        .mBytesPerFrame = sizeof(float), .mChannelsPerFrame = 2, .mBitsPerChannel = 32
    };
    CHECK(AudioUnitSetProperty(unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input,
                               0, &format, sizeof(format)));
    AURenderCallbackStruct callback = {render, &s};
    CHECK(AudioUnitSetProperty(unit, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input,
                               0, &callback, sizeof(callback)));
    CHECK(AudioUnitInitialize(unit));
    size = sizeof(s.maximum);
    CHECK(AudioUnitGetProperty(unit, kAudioUnitProperty_MaximumFramesPerSlice,
                               kAudioUnitScope_Global, 0, &s.maximum, &size));
    if (!s.maximum || s.maximum > 65536 || !(s.rate > 0)) exit(1);
    s.run = probe_new(s.rate, s.maximum);
    if (interrupt) play(unit, &s, 1); // stop mid-ramp, keep the active processor
    play(unit, &s, 32);
    CHECK(AudioUnitUninitialize(unit));
    CHECK(AudioComponentInstanceDispose(unit));
    probe_finish(s.run);
    printf("%s: %.0f Hz, max %u, %u blocks of %u..%u frames, %u clock gaps, "
           "worst render %.1f us, %u over period; trim and CHSS matched\n",
           interrupt ? "resumed" : "continuous", s.rate, s.maximum, s.calls,
           s.smallest, s.largest, s.gaps, s.worst_us, s.overruns);
}

int main(void) {
    cycle(false);
    cycle(true); // close and reopen from a new unit, activation and recalled preset
}
