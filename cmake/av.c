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
