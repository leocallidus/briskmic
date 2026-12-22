// Keep the variadic property builder and the SPA POD macros on the C side.
#include <pipewire/pipewire.h>
#include <spa/param/audio/format-utils.h>
#include <pthread.h>
#include <stdlib.h>

extern void bm_pcm(const void *queue, int16_t *samples, size_t count, bool speakers);
extern void bm_connected(const void *queue, bool connected, bool speakers);
struct device {
    struct pw_thread_loop *loop;
    struct pw_stream *stream;
    const void *queue;
    bool speakers;
    enum pw_stream_state state;
};

static void process(void *data) {
    struct device *dev = data;
    struct pw_buffer *b = pw_stream_dequeue_buffer(dev->stream);
    if (!b) return;
    if (!b->buffer->n_datas) goto done;
    struct spa_data *d = &b->buffer->datas[0];
    struct spa_chunk *ch = d->chunk;
    if (!ch || !d->data) goto done;
    if (dev->speakers) {
        if (ch->offset <= d->maxsize && !(ch->offset & 1) &&
            ch->size <= d->maxsize - ch->offset) {
            bm_pcm(dev->queue, (int16_t *)((char*)d->data + ch->offset),
                   (ch->size / 4) * 2, true);
        }
    } else {
        uint32_t samples = d->maxsize / 2;
        if (b->requested && b->requested < samples) samples = b->requested;
        bm_pcm(dev->queue, d->data, samples, false);
        ch->offset = 0;
        ch->stride = 2;
        ch->size = samples * 2;
        ch->flags = 0;
        b->size = samples;
    }
done:
    pw_stream_queue_buffer(dev->stream,b);
}

static void changed(void *data, enum pw_stream_state old, enum pw_stream_state state, const char *error) {
    (void)old; (void)error;
    struct device *dev = data;
    dev->state = state;
    bm_connected(dev->queue, state==PW_STREAM_STATE_STREAMING, dev->speakers);
    pw_thread_loop_signal(dev->loop,false);
}
static const struct pw_stream_events events = {
    PW_VERSION_STREAM_EVENTS, .state_changed = changed, .process = process
};
static void init_pw(void) {pw_init(NULL,NULL);}
static pthread_once_t init_once = PTHREAD_ONCE_INIT;

void bm_close(struct device *d) {
    pw_thread_loop_stop(d->loop);
    if (d->stream) pw_stream_destroy(d->stream);
    pw_thread_loop_destroy(d->loop);
    free(d);
}

struct device *bm_open(const void *queue, bool speakers) {
    pthread_once(&init_once,init_pw);
    struct device *d = calloc(1,sizeof *d);
    if (!d) return NULL;
    d->queue = queue;
    d->speakers = speakers;
    d->loop = pw_thread_loop_new("bm-pipewire",NULL);
    if (!d->loop) {free(d); return NULL;}
    const char *description = speakers ? "briskmic Speakers" : "briskmic Microphone";
    d->stream = pw_stream_new_simple(pw_thread_loop_get_loop(d->loop),description,
        pw_properties_new(
            PW_KEY_MEDIA_TYPE,"Audio",
            PW_KEY_MEDIA_CLASS,speakers ? "Audio/Sink" : "Audio/Source",
            PW_KEY_NODE_NAME,speakers ? "briskmic.speakers" : "briskmic.microphone",
            PW_KEY_NODE_DESCRIPTION,description,
            PW_KEY_NODE_VIRTUAL,"true",
            PW_KEY_NODE_LATENCY,"128/48000",
            PW_KEY_PRIORITY_SESSION,"1",
            PW_KEY_NODE_AUTOCONNECT,"false",
            "audio.position",speakers ? "[ FL FR ]" : "[ MONO ]",
            NULL), &events,d);
    if (!d->stream || pw_thread_loop_start(d->loop)<0) {bm_close(d);return NULL;}
    uint8_t bytes[1024];
    struct spa_pod_builder builder = SPA_POD_BUILDER_INIT(bytes,sizeof bytes);
    struct spa_audio_info_raw info = SPA_AUDIO_INFO_RAW_INIT(
        .format=SPA_AUDIO_FORMAT_S16_LE, .rate=48000, .channels=speakers ? 2 : 1,
        .position={ speakers ? SPA_AUDIO_CHANNEL_FL : SPA_AUDIO_CHANNEL_MONO, SPA_AUDIO_CHANNEL_FR });
    const struct spa_pod *params[] = {spa_format_audio_raw_build(&builder, SPA_PARAM_EnumFormat, &info)};
    pw_thread_loop_lock(d->loop);
    int status = pw_stream_connect(d->stream,speakers ? PW_DIRECTION_INPUT : PW_DIRECTION_OUTPUT,
        PW_ID_ANY, PW_STREAM_FLAG_MAP_BUFFERS | PW_STREAM_FLAG_RT_PROCESS,params,1);
    while (status>=0 && d->state==PW_STREAM_STATE_CONNECTING)
        status=pw_thread_loop_timed_wait(d->loop,2);
    bool ok = status>=0 && d->state>=PW_STREAM_STATE_PAUSED;
    pw_thread_loop_unlock(d->loop);
    if (!ok) {bm_close(d);return NULL;}
    return d;
}
