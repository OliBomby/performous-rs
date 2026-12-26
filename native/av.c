// Access fields using the installed FFmpeg headers. Do not duplicate
// version-dependent struct layouts in the Rust bindings.
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libswscale/swscale.h>

_Static_assert(AV_CODEC_ID_MPEG1VIDEO == 1 && AV_PIX_FMT_YUV420P == 0 &&
    AV_PIX_FMT_BGR24 == 3 && SWS_BICUBIC == 4 && AVIO_FLAG_WRITE == 2, "FFmpeg formats");
_Static_assert(AVERROR_EOF == -541478725 && AVERROR(EAGAIN) == -EAGAIN, "FFmpeg result codes");

AVCodecParameters *performous_av_parameters(AVStream *s) { return s->codecpar; }
AVRational performous_av_stream_time_base(const AVStream *s) { return s->time_base; }
void performous_av_set_stream_time_base(AVStream *s, AVRational time) { s->time_base = time; }
AVRational performous_av_encoder_time_base(const AVCodecContext *e) { return e->time_base; }
void performous_av_encoder_fields(AVCodecContext *e, int w, int h, int format, AVRational time, int gop) {
    e->width = w;
    e->height = h;
    e->pix_fmt = format;
    e->time_base = time;
    e->gop_size = gop;
}
void performous_av_frame_fields(AVFrame *f, int w, int h, int format) {
    f->width = w;
    f->height = h;
    f->format = format;
}
void performous_av_set_pts(AVFrame *f, int64_t pts) { f->pts = pts; }
uint8_t *const *performous_av_planes(AVFrame *f) { return f->data; }
const int *performous_av_strides(const AVFrame *f) { return f->linesize; }
AVIOContext **performous_av_io(AVFormatContext *f) { return &f->pb; }
AVStream *performous_av_stream(AVFormatContext *f, unsigned index) {
    return index < f->nb_streams ? f->streams[index] : NULL;
}
int performous_av_index(const AVStream *stream) { return stream->index; }
void performous_av_set_index(AVPacket *packet, int index) { packet->stream_index = index; }

#if defined(USE_AVDEVICE) && defined(_WIN32)
#include <libavdevice/avdevice.h>
_Static_assert(AVMEDIA_TYPE_VIDEO == 0, "FFmpeg video type");
static const AVDeviceInfo *device_at(const AVDeviceInfoList *list, int i) {
    return i >= 0 && i < list->nb_devices ? list->devices[i] : NULL;
}
const char *performous_av_device_name(const AVDeviceInfoList *list, int i) {
    const AVDeviceInfo *d = device_at(list, i);
    return d ? d->device_name : NULL;
}
int performous_av_media_type(const AVDeviceInfoList *list, int i, int j) {
    const AVDeviceInfo *d = device_at(list, i);
    return d && j >= 0 && j < d->nb_media_types ? d->media_types[j] : INT32_MIN;
}
#endif

#include <libswresample/swresample.h>
#include <libavutil/replaygain.h>
#include <libavutil/opt.h>
#include <libavutil/channel_layout.h>

_Static_assert(AVMEDIA_TYPE_VIDEO == 0 && AVMEDIA_TYPE_AUDIO == 1 && AV_CODEC_ID_H264 == 27, "stream types");
_Static_assert(AVERROR_INPUT_CHANGED == -0x636e6701 && AVERROR_DEMUXER_NOT_FOUND == -0x4d4544f8, "input errors");
_Static_assert(AV_ERROR_MAX_STRING_SIZE == 64 && AV_LOG_ERROR == 16 && AV_TIME_BASE == 1000000, "libavutil");
_Static_assert(AVFMT_FLAG_GENPTS == 1 && FF_BUG_AUTODETECT == 1 && AVSEEK_FLAG_BACKWARD == 1 && AV_PKT_FLAG_KEY == 1, "decoder flags");
_Static_assert(AV_PIX_FMT_RGB24 == 2 && SWS_POINT == 0x10 && AV_SAMPLE_FMT_S16 == 1, "conversion formats");
_Static_assert(offsetof(AVReplayGain, track_gain) == 0 && sizeof(((AVReplayGain*)0)->track_gain) == 4, "track gain");
_Static_assert(offsetof(AVReplayGain, track_peak) == 4 && sizeof(((AVReplayGain*)0)->track_peak) == 4, "track peak");

void performous_av_built(unsigned *versions) {
    versions[0] = LIBAVUTIL_VERSION_INT;
    versions[1] = LIBAVCODEC_VERSION_INT;
    versions[2] = LIBAVFORMAT_VERSION_INT;
    versions[3] = LIBSWRESAMPLE_VERSION_INT;
    versions[4] = LIBSWSCALE_VERSION_INT;
#if LIBAVFORMAT_VERSION_MAJOR < 58
    av_register_all();
#endif
}
void performous_av_interrupt(AVFormatContext *f, int (*callback)(void *), void *data) {
    f->interrupt_callback.callback = callback;
    f->interrupt_callback.opaque = data;
}
const char *performous_av_name(const AVFormatContext *f) { return f->iformat->name; }
int64_t performous_av_duration(const AVFormatContext *f) { return f->duration; }
void performous_av_format_flags(AVFormatContext *f, int mask) { f->flags |= mask; }
int performous_av_codec_id(const AVCodec *c) { return c->id; }
int performous_av_codec_type(const AVCodecContext *c) { return c->codec_type; }
void performous_av_workaround(AVCodecContext *c, int flags) { c->workaround_bugs = flags; }
int performous_av_codec_width(const AVCodecContext *c) { return c->width; }
int performous_av_codec_height(const AVCodecContext *c) { return c->height; }
int performous_av_record_camera(void) {
#ifdef SAVE_WEBCAM_VIDEO
    return 1;
#else
    return 0;
#endif
}
const AVDictionary *performous_av_file_metadata(const AVFormatContext *f) { return f->metadata; }
const AVDictionary *performous_av_metadata(const AVStream *s) { return s->metadata; }
const char *performous_av_value(const AVDictionaryEntry *e) { return e->value; }
struct Bytes { const uint8_t *ptr; size_t len; };
struct Bytes performous_av_replay(const AVStream *stream) {
    static const uint8_t empty = 0;
    struct Bytes bytes = {&empty, 0};
#if LIBAVFORMAT_VERSION_MAJOR < 61
#if LIBAVFORMAT_VERSION_MAJOR <= 58
    int size = 0;
#else
    size_t size = 0;
#endif
    const uint8_t *data = av_stream_get_side_data(stream, AV_PKT_DATA_REPLAYGAIN, &size);
    if (data && size > 0) { bytes.ptr = data; bytes.len = (size_t)size; }
#else
    const AVCodecParameters *p = stream->codecpar;
    const AVPacketSideData *data = av_packet_side_data_get(p->coded_side_data, p->nb_coded_side_data, AV_PKT_DATA_REPLAYGAIN);
    if (data && data->data) { bytes.ptr = data->data; bytes.len = data->size; }
#endif
    return bytes;
}
int64_t performous_av_dts(const AVPacket *p) { return p->dts; }
int performous_av_packet_index(const AVPacket *p) { return p->stream_index; }
int performous_av_packet_flags(const AVPacket *p) { return p->flags; }
int64_t performous_av_start(const AVStream *s) { return s->start_time; }
int64_t performous_av_pts(const AVFrame *f) { return f->pts; }
int performous_av_width(const AVFrame *f) { return f->width; }
int performous_av_height(const AVFrame *f) { return f->height; }
int performous_av_format(const AVFrame *f) { return f->format; }
int performous_av_has_pixels(const AVFrame *f) { return f->data[0] != NULL; }
int performous_av_samples(const AVFrame *f) { return f->nb_samples; }
int performous_av_rate(const AVFrame *f) { return f->sample_rate; }
int performous_av_audio_rate(const AVCodecContext *c) { return c->sample_rate; }
int performous_av_audio_format(const AVCodecContext *c) { return c->sample_fmt; }
void performous_av_set_audio(AVFrame *f, int format, int rate) {
    f->format = format;
    f->sample_rate = rate;
}
void performous_av_sample_buffer(AVFrame *f, uint8_t *data, int bytes, int count) {
    f->data[0] = data;
    f->linesize[0] = bytes;
    f->nb_samples = count;
}
int performous_av_has_data(const AVFrame *f) { return f->extended_data != NULL; }
int performous_av_has_plane(const AVFrame *f, int index) { return f->extended_data[index] != NULL; }
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57,28,100)
const AVChannelLayout *performous_av_input_layout(const AVCodecContext *c) { return &c->ch_layout; }
AVChannelLayout *performous_av_frame_layout(AVFrame *f) { return &f->ch_layout; }
int performous_av_channels(const AVChannelLayout *l) { return l->nb_channels; }
int performous_av_unspecified(const AVChannelLayout *l) { return l->order == AV_CHANNEL_ORDER_UNSPEC; }
#else
int performous_av_frame_channels(const AVFrame *f) { return f->channels; }
int64_t performous_av_frame_mask(const AVFrame *f) { return f->channel_layout; }
void performous_av_set_mask(AVFrame *f, int channels, int64_t mask) {
    f->channels = channels;
    f->channel_layout = mask;
}
int64_t performous_av_input_mask(const AVCodecContext *c) { return c->channel_layout; }
int performous_av_input_channels(const AVCodecContext *c) { return c->channels; }
#endif
