/* Kleine C-Schicht um FFmpeg für SynqX (Linux).
 * Ein Bild (Annex B, H.264 oder H.265) rein, fertiges RGBA-Bild raus.
 * Die Rust-Seite (ffmpeg.rs) braucht so keine FFmpeg-Strukturen zu kennen.
 * Lizenz: GPL-3.0-or-later (wie SynqX). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>

#include <libavcodec/avcodec.h>
#include <libavutil/frame.h>
#include <libavutil/hwcontext.h>
#include <libavutil/imgutils.h>
#include <libavutil/pixdesc.h>
#include <libswscale/swscale.h>

typedef struct synqx_dec {
    AVCodecContext *ctx;
    AVPacket *pkt;
    AVFrame *frame;     /* vom Decoder */
    AVFrame *sw;        /* aus dem Grafikspeicher geholt */
    AVFrame *last;      /* neuestes fertiges Bild (Verweis) */
    int have_last;
    struct SwsContext *sws;
    int sws_w, sws_h, sws_fmt, sws_range, sws_space;
    uint8_t *rgba;
    size_t rgba_size;
    enum AVPixelFormat hw_fmt;
    int hw;
} synqx_dec;

static enum AVPixelFormat pick_format(AVCodecContext *ctx, const enum AVPixelFormat *fmts) {
    synqx_dec *d = ctx->opaque;
    for (const enum AVPixelFormat *p = fmts; *p != AV_PIX_FMT_NONE; p++) {
        if (d && d->hw && *p == d->hw_fmt) return *p;
    }
    /* Grafikkarte nicht möglich: erstes Software-Format nehmen */
    for (const enum AVPixelFormat *p = fmts; *p != AV_PIX_FMT_NONE; p++) {
        const AVPixFmtDescriptor *desc = av_pix_fmt_desc_get(*p);
        if (desc && !(desc->flags & AV_PIX_FMT_FLAG_HWACCEL)) {
            if (d) d->hw = 0;
            return *p;
        }
    }
    return AV_PIX_FMT_NONE;
}

static void set_err(char *err, int len, const char *msg, int code) {
    if (!err || len <= 0) return;
    char buf[128] = "";
    if (code) av_strerror(code, buf, sizeof(buf));
    snprintf(err, (size_t) len, "%s%s%s", msg, code ? ": " : "", buf);
}

void synqx_dec_close(synqx_dec *d) {
    if (!d) return;
    if (d->ctx) avcodec_free_context(&d->ctx);
    av_packet_free(&d->pkt);
    av_frame_free(&d->frame);
    av_frame_free(&d->sw);
    av_frame_free(&d->last);
    if (d->sws) sws_freeContext(d->sws);
    free(d->rgba);
    free(d);
}

/* hevc: 1 = H.265, 0 = H.264. use_hw: vorgesehen für Dekodierung auf der Grafikkarte, derzeit
 * ohne Wirkung (Software-Dekodierung). */
synqx_dec *synqx_dec_open(int hevc, int use_hw, char *err, int errlen) {
    const AVCodec *codec = avcodec_find_decoder(hevc ? AV_CODEC_ID_HEVC : AV_CODEC_ID_H264);
    if (!codec) {
        set_err(err, errlen, hevc ? "kein H.265-Decoder" : "kein H.264-Decoder", 0);
        return NULL;
    }
    synqx_dec *d = calloc(1, sizeof(*d));
    if (!d) return NULL;
    d->ctx = avcodec_alloc_context3(codec);
    d->pkt = av_packet_alloc();
    d->frame = av_frame_alloc();
    d->sw = av_frame_alloc();
    d->last = av_frame_alloc();
    if (!d->ctx || !d->pkt || !d->frame || !d->sw || !d->last) {
        set_err(err, errlen, "kein Speicher", 0);
        synqx_dec_close(d);
        return NULL;
    }
    d->ctx->opaque = d;
    /* geringe Verzögerung: jedes Bild sofort ausgeben, nur Slice-Threads (Frame-Threads puffern Bilder) */
    d->ctx->flags |= AV_CODEC_FLAG_LOW_DELAY;
    d->ctx->flags2 |= AV_CODEC_FLAG2_FAST;
    d->ctx->thread_type = FF_THREAD_SLICE;
    d->ctx->thread_count = 0;
    d->hw_fmt = AV_PIX_FMT_NONE;
    (void) use_hw;
    d->ctx->get_format = pick_format;
    int r = avcodec_open2(d->ctx, codec, NULL);
    if (r < 0) {
        set_err(err, errlen, "Decoder startet nicht", r);
        synqx_dec_close(d);
        return NULL;
    }
    return d;
}

int synqx_dec_hw(const synqx_dec *d) { return d && d->hw; }

/* Ein Paket dekodieren. Rückgabe: 1 = neues Bild fertig, 0 = noch keins, < 0 = Fehler */
int synqx_dec_decode(synqx_dec *d, const uint8_t *data, int len, char *err, int errlen) {
    if (!d || !data || len <= 0) return 0;
    if (av_new_packet(d->pkt, len) < 0) return -1;
    memcpy(d->pkt->data, data, (size_t) len);
    int r = avcodec_send_packet(d->ctx, d->pkt);
    av_packet_unref(d->pkt);
    if (r < 0 && r != AVERROR(EAGAIN)) {
        set_err(err, errlen, "Paket abgelehnt", r);
        return r;
    }
    int got = 0;
    for (;;) {
        r = avcodec_receive_frame(d->ctx, d->frame);
        if (r == AVERROR(EAGAIN) || r == AVERROR_EOF) break;
        if (r < 0) {
            set_err(err, errlen, "Dekodierfehler", r);
            return got ? 1 : r;
        }
        av_frame_unref(d->last);
        av_frame_move_ref(d->last, d->frame);
        d->have_last = 1;
        got = 1;
    }
    return got;
}

/* Neuestes Bild als RGBA (Zeilenabstand = Breite * 4). Gültig bis zum nächsten Aufruf. */
int synqx_dec_rgba(synqx_dec *d, const uint8_t **out, int *w, int *h, char *err, int errlen) {
    if (!d || !d->have_last) return 0;
    AVFrame *src = d->last;
    if (src->hw_frames_ctx) {
        av_frame_unref(d->sw);
        int r = av_hwframe_transfer_data(d->sw, src, 0);
        if (r < 0) {
            set_err(err, errlen, "Bild aus der Grafikkarte holen", r);
            return r;
        }
        av_frame_copy_props(d->sw, src);
        src = d->sw;
    }
    int fw = src->width, fh = src->height;
    /* sichtbarer Bereich (Crop aus dem SPS ist schon angewendet) */
    int range = src->color_range == AVCOL_RANGE_MPEG ? 0 : 1; /* iPhone: Vollbereich */
    int space = src->colorspace == AVCOL_SPC_BT470BG || src->colorspace == AVCOL_SPC_SMPTE170M ? SWS_CS_ITU601 : SWS_CS_ITU709;
    if (!d->sws || d->sws_w != fw || d->sws_h != fh || d->sws_fmt != src->format || d->sws_range != range || d->sws_space != space) {
        if (d->sws) sws_freeContext(d->sws);
        d->sws = sws_getContext(fw, fh, (enum AVPixelFormat) src->format, fw, fh, AV_PIX_FMT_RGBA, SWS_POINT, NULL, NULL, NULL);
        if (!d->sws) {
            set_err(err, errlen, "Farbumrechnung nicht möglich", 0);
            return -1;
        }
        const int *coefs = sws_getCoefficients(space);
        sws_setColorspaceDetails(d->sws, coefs, range, sws_getCoefficients(SWS_CS_DEFAULT), 1, 0, 1 << 16, 1 << 16);
        d->sws_w = fw;
        d->sws_h = fh;
        d->sws_fmt = src->format;
        d->sws_range = range;
        d->sws_space = space;
    }
    size_t need = (size_t) fw * (size_t) fh * 4;
    if (need > d->rgba_size) {
        free(d->rgba);
        d->rgba = malloc(need);
        if (!d->rgba) {
            d->rgba_size = 0;
            return -1;
        }
        d->rgba_size = need;
    }
    uint8_t *dst[4] = { d->rgba, NULL, NULL, NULL };
    int dst_stride[4] = { fw * 4, 0, 0, 0 };
    sws_scale(d->sws, (const uint8_t *const *) src->data, src->linesize, 0, fh, dst, dst_stride);
    *out = d->rgba;
    *w = fw;
    *h = fh;
    return 1;
}

/* Kann diese FFmpeg-Version H.265? (fest eingebaut, also immer ja) */
int synqx_dec_hevc_available(void) { return avcodec_find_decoder(AV_CODEC_ID_HEVC) != NULL; }
