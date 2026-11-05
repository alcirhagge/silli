#define COBJMACROS
#include <libavcodec/avcodec.h>
#include <libavutil/frame.h>
#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_d3d11va.h>

void silli_avctx_config(AVCodecContext *ctx, int width, int height, int pix_fmt,
                        int slices, int64_t bitrate, int64_t max_rate,
                        int buffer_size, int framerate) {
    ctx->width = width;
    ctx->height = height;
    ctx->pix_fmt = (enum AVPixelFormat)pix_fmt;
    ctx->time_base = (AVRational){1, 10000};
    ctx->framerate = (AVRational){framerate, 1};
    ctx->color_range = AVCOL_RANGE_MPEG;
    ctx->colorspace = AVCOL_SPC_BT709;
    ctx->color_primaries = AVCOL_PRI_BT709;
    ctx->color_trc = AVCOL_TRC_BT709;
    ctx->max_b_frames = 0;
    ctx->gop_size = framerate * 2;
    ctx->slices = slices;
    if (pix_fmt != AV_PIX_FMT_D3D11)
        ctx->qmax = 24;
    ctx->bit_rate = bitrate;
    ctx->rc_max_rate = max_rate;
    ctx->rc_buffer_size = buffer_size;
    ctx->flags |= AV_CODEC_FLAG_LOW_DELAY;
}

void silli_frame_config(AVFrame *frame, int width, int height, int pix_fmt,
                        int64_t pts, int picture_type) {
    frame->width = width;
    frame->height = height;
    frame->format = pix_fmt;
    frame->pts = pts;
    frame->pict_type = (enum AVPictureType)picture_type;
    frame->color_range = AVCOL_RANGE_MPEG;
    frame->colorspace = AVCOL_SPC_BT709;
    frame->color_primaries = AVCOL_PRI_BT709;
    frame->color_trc = AVCOL_TRC_BT709;
}

void silli_frame_planes(const AVFrame *frame, uint8_t **data, int *linesize) {
    for (int i = 0; i < AV_NUM_DATA_POINTERS; ++i) {
        data[i] = frame->data[i];
        linesize[i] = frame->linesize[i];
    }
}

void silli_packet_data(const AVPacket *packet, const uint8_t **data, int *size) {
    *data = packet->data;
    *size = packet->size;
}

int silli_packet_is_key(const AVPacket *packet) {
    return (packet->flags & AV_PKT_FLAG_KEY) != 0;
}

void silli_avctx_hw_device_ctx(AVCodecContext *ctx, AVBufferRef *device) {
    ctx->hw_device_ctx = device;
}

void silli_d3d11_device_config(AVBufferRef *ref, void *device, void *device_context) {
    AVHWDeviceContext *ctx = (AVHWDeviceContext *)ref->data;
    AVD3D11VADeviceContext *d3d = (AVD3D11VADeviceContext *)ctx->hwctx;
    d3d->device = (ID3D11Device *)device;
    d3d->device_context = (ID3D11DeviceContext *)device_context;
}

void silli_d3d11_frames_config(AVBufferRef *ref, int format, int sw_format,
                               int width, int height, int pool_size) {
    AVHWFramesContext *ctx = (AVHWFramesContext *)ref->data;
    AVD3D11VAFramesContext *d3d = (AVD3D11VAFramesContext *)ctx->hwctx;
    ctx->format = (enum AVPixelFormat)format;
    ctx->sw_format = (enum AVPixelFormat)sw_format;
    ctx->width = width;
    ctx->height = height;
    ctx->initial_pool_size = pool_size;
    /* A BGRA texture cannot be created with D3D11_BIND_VIDEO_ENCODER. The
       NVENC/AMF D3D11 path registers this texture directly and reads BGRA. */
    d3d->BindFlags = 0;
}

void silli_frame_d3d11_texture(const AVFrame *frame, void **texture, unsigned *index) {
    *texture = frame->data[0];
    *index = (unsigned)(uintptr_t)frame->data[1];
}

int silli_d3d11_copy_frame(void *context, AVFrame *frame, void *source,
                           int width, int height) {
    ID3D11Texture2D *destination = (ID3D11Texture2D *)frame->data[0];
    UINT index = (UINT)(uintptr_t)frame->data[1];
    D3D11_TEXTURE2D_DESC src_desc, dst_desc;
    ID3D11Texture2D_GetDesc((ID3D11Texture2D *)source, &src_desc);
    ID3D11Texture2D_GetDesc(destination, &dst_desc);
    if ((int)src_desc.Width != width || (int)src_desc.Height != height ||
        src_desc.Format != dst_desc.Format || dst_desc.Width != src_desc.Width ||
        dst_desc.Height != src_desc.Height)
        return -1;
    ID3D11DeviceContext_CopySubresourceRegion((ID3D11DeviceContext *)context,
        destination, index, 0, 0, 0, (ID3D11Resource *)source, 0, NULL);
    return 0;
}

void silli_avctx_hw_frames_ctx(AVCodecContext *ctx, AVBufferRef *frames) {
    ctx->hw_frames_ctx = frames;
}

static enum AVPixelFormat silli_d3d11_get_format(AVCodecContext *ctx,
                                                  const enum AVPixelFormat *formats) {
    (void)ctx;
    for (const enum AVPixelFormat *p = formats; *p != AV_PIX_FMT_NONE; ++p)
        if (*p == AV_PIX_FMT_D3D11)
            return *p;
    return formats[0];
}

void silli_avctx_use_d3d11_decoder(AVCodecContext *ctx, AVBufferRef *device) {
    ctx->hw_device_ctx = device;
    ctx->get_format = silli_d3d11_get_format;
}

void silli_d3d11_device_handles(AVBufferRef *ref, void **device, void **context) {
    AVHWDeviceContext *ctx = (AVHWDeviceContext *)ref->data;
    AVD3D11VADeviceContext *d3d = (AVD3D11VADeviceContext *)ctx->hwctx;
    *device = d3d->device;
    *context = d3d->device_context;
    if (*device) ID3D11Device_AddRef((ID3D11Device *)*device);
    if (*context) ID3D11DeviceContext_AddRef((ID3D11DeviceContext *)*context);
}

int silli_d3d11_frame_copy_to_staging(void *context, const AVFrame *frame,
                                      void *staging, int source_x, int source_y,
                                      int width, int height) {
    ID3D11Texture2D *source = (ID3D11Texture2D *)frame->data[0];
    D3D11_TEXTURE2D_DESC src_desc, dst_desc;
    ID3D11Texture2D_GetDesc(source, &src_desc);
    ID3D11Texture2D_GetDesc((ID3D11Texture2D *)staging, &dst_desc);
    if (source_x < 0 || source_y < 0 || (int)src_desc.Width < source_x + width ||
        (int)src_desc.Height < source_y + height ||
        (int)dst_desc.Width != width || (int)dst_desc.Height != height ||
        src_desc.Format != dst_desc.Format)
        return -1;
    UINT index = (UINT)(uintptr_t)frame->data[1];
    D3D11_BOX visible = { (UINT)source_x, (UINT)source_y, 0,
                          (UINT)(source_x + width), (UINT)(source_y + height), 1 };
    ID3D11DeviceContext_CopySubresourceRegion((ID3D11DeviceContext *)context,
        (ID3D11Resource *)staging, 0, 0, 0, 0, (ID3D11Resource *)source,
        index, &visible);
    return 0;
}
