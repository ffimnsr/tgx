/* GStreamer webrtcbin C shim for tgx desktop calls (TD-405).
 *
 * GStreamer 1.28 exposes webrtcbin actions through action signals and
 * boxed SDP types that do not have Rust bindings in the workspace's
 * gstreamer crate. This shim keeps the varargs/signal plumbing in C and
 * exposes a small synchronous C ABI to Rust.
 */

#define GST_USE_UNSTABLE_API
#include <gst/gst.h>
#include <gst/sdp/sdp.h>
#include <gst/webrtc/webrtc.h>
#include <stdio.h>
#include <string.h>

typedef void (*TgxLocalSdpCallback)(int type, const char *sdp, void *user_data);
typedef void (*TgxLocalCandidateCallback)(guint mline, const char *candidate,
                                          void *user_data);
typedef void (*TgxStateCallback)(int state, void *user_data);
typedef void (*TgxErrorCallback)(const char *message, void *user_data);

typedef struct {
    TgxLocalSdpCallback local_sdp;
    TgxLocalCandidateCallback local_candidate;
    TgxStateCallback state_changed;
    TgxErrorCallback error;
} TgxRtcCallbacks;

#define TGX_MAX_BRANCH_ELEMENTS 12

typedef struct {
    GstElement *elements[TGX_MAX_BRANCH_ELEMENTS];
    guint count;
    GstPad *webrtc_sink;
    GstElement *valve;
    GstElement *source;
    gboolean attached;
} TgxRtcBranch;

typedef struct {
    GstElement *pipeline;
    GstElement *webrtc;
    GstElement *audio_valve;
    TgxRtcBranch audio;
    TgxRtcBranch video;
    TgxRtcBranch screen;
    TgxRtcCallbacks callbacks;
    void *user_data;
    gboolean offerer;
    gboolean pipeline_started;
    gboolean offer_requested;
    gboolean answer_requested;
    gboolean last_connection_state;
    int last_state;
    gboolean failed;
} TgxRtc;

static void emit_error(TgxRtc *rtc, const char *message) {
    if (!rtc || rtc->failed) {
        return;
    }
    rtc->failed = TRUE;
    if (rtc->callbacks.error) {
        rtc->callbacks.error(message, rtc->user_data);
    }
}

static GstElement *make_element(TgxRtc *rtc, const char *factory, const char *fallback) {
    GstElement *element = gst_element_factory_make(factory, NULL);
    if (!element && fallback) {
        element = gst_element_factory_make(fallback, NULL);
    }
    if (!element) {
        char message[256];
        g_snprintf(message, sizeof(message), "missing GStreamer element: %s", factory);
        emit_error(rtc, message);
    }
    return element;
}

static GstElement *make_capsfilter(TgxRtc *rtc, const char *caps_text) {
    GstElement *filter = make_element(rtc, "capsfilter", NULL);
    if (!filter) {
        return NULL;
    }
    GstCaps *caps = gst_caps_from_string(caps_text);
    if (!caps) {
        char message[256];
        g_snprintf(message, sizeof(message), "invalid caps: %s", caps_text);
        emit_error(rtc, message);
        gst_object_unref(filter);
        return NULL;
    }
    g_object_set(filter, "caps", caps, NULL);
    gst_caps_unref(caps);
    return filter;
}

static gboolean branch_push(TgxRtcBranch *branch, GstElement *element) {
    if (!element || branch->count >= TGX_MAX_BRANCH_ELEMENTS) {
        return FALSE;
    }
    branch->elements[branch->count++] = element;
    return TRUE;
}

static GstElement *receive_sink(TgxRtc *rtc, const char *media) {
    const char *override = g_getenv("TGX_WEBRTC_RECV_SINK");
    if (override && strcmp(override, "fakesink") == 0) {
        return make_element(rtc, "fakesink", NULL);
    }
    if (strcmp(media, "audio") == 0) {
        return make_element(rtc, "autoaudiosink", "fakesink");
    }
    return make_element(rtc, "autovideosink", "fakesink");
}

static void on_rx_pad_added(GstElement *element, GstPad *pad, gpointer user_data) {
    TgxRtc *rtc = user_data;
    GstCaps *caps = gst_pad_get_current_caps(pad);
    if (!caps) {
        caps = gst_pad_query_caps(pad, NULL);
    }
    if (!caps || gst_caps_is_empty(caps)) {
        if (caps) {
            gst_caps_unref(caps);
        }
        return;
    }
    const GstStructure *structure = gst_caps_get_structure(caps, 0);
    const gchar *media = gst_structure_get_string(structure, "media");
    const gchar *encoding = gst_structure_get_string(structure, "encoding-name");
    gchar *media_copy = g_strdup(media ? media : "");
    gchar *encoding_copy = g_strdup(encoding ? encoding : "");
    gst_caps_unref(caps);

    const char *depay_factory = NULL;
    const char *decoder_factory = NULL;
    if (strcmp(media_copy, "audio") == 0) {
        if (strcmp(encoding_copy, "OPUS") == 0) {
            depay_factory = "rtpopusdepay";
            decoder_factory = "opusdec";
        }
    } else if (strcmp(media_copy, "video") == 0) {
        if (strcmp(encoding_copy, "VP8") == 0) {
            depay_factory = "rtpvp8depay";
            decoder_factory = "vp8dec";
        } else if (strcmp(encoding_copy, "H264") == 0) {
            depay_factory = "rtph264depay";
            decoder_factory = "avdec_h264";
        }
    }
    if (!depay_factory) {
        g_free(media_copy);
        g_free(encoding_copy);
        return;
    }
    GstElement *depay = make_element(rtc, depay_factory, NULL);
    GstElement *decoder = make_element(rtc, decoder_factory, NULL);
    if (!depay || !decoder) {
        g_free(media_copy);
        g_free(encoding_copy);
        return;
    }
    GstElement *chain[6] = { depay, decoder, NULL, NULL, NULL, NULL };
    guint chain_len = 2;
    if (strcmp(media_copy, "audio") == 0) {
        chain[chain_len++] = make_element(rtc, "audioconvert", NULL);
        chain[chain_len++] = make_element(rtc, "audioresample", NULL);
    } else {
        chain[chain_len++] = make_element(rtc, "videoconvert", NULL);
    }
    chain[chain_len++] = receive_sink(rtc, media_copy);
    gboolean chain_ok = TRUE;
    for (guint i = 0; i < chain_len; i++) {
        if (!chain[i]) {
            chain_ok = FALSE;
            break;
        }
    }
    if (!chain_ok) {
        g_free(media_copy);
        g_free(encoding_copy);
        return;
    }
    for (guint i = 0; i < chain_len; i++) {
        gst_bin_add(GST_BIN(rtc->pipeline), chain[i]);
    }
    for (guint i = 0; i + 1 < chain_len; i++) {
        if (!gst_element_link(chain[i], chain[i + 1])) {
            emit_error(rtc, "failed to link incoming media branch");
            g_free(media_copy);
            g_free(encoding_copy);
            return;
        }
    }
    for (guint i = 0; i < chain_len; i++) {
        gst_element_sync_state_with_parent(chain[i]);
    }
    GstPad *sink_pad = gst_element_get_static_pad(depay, "sink");
    if (sink_pad) {
        gst_pad_link(pad, sink_pad);
        gst_object_unref(sink_pad);
    }
    g_free(media_copy);
    g_free(encoding_copy);
}

static void on_ice_candidate(GstElement *webrtc, guint mline, gchar *candidate,
                             gpointer user_data) {
    TgxRtc *rtc = user_data;
    if (rtc->callbacks.local_candidate && candidate) {
        rtc->callbacks.local_candidate(mline, candidate, rtc->user_data);
    }
}

static void on_local_description_set(GstPromise *promise, gpointer user_data) {
    TgxRtc *rtc = user_data;
    if (gst_promise_wait(promise) != GST_PROMISE_RESULT_REPLIED) {
        emit_error(rtc, "failed to apply local description");
    }
    gst_promise_unref(promise);
}

static void create_offer_internal(TgxRtc *rtc);

static void on_offer_created(GstPromise *promise, gpointer user_data) {
    TgxRtc *rtc = user_data;
    rtc->offer_requested = FALSE;
    if (gst_promise_wait(promise) != GST_PROMISE_RESULT_REPLIED) {
        emit_error(rtc, "failed to create call offer");
        gst_promise_unref(promise);
        return;
    }
    const GstStructure *reply = gst_promise_get_reply(promise);
    GstWebRTCSessionDescription *offer = NULL;
    if (reply) {
        gst_structure_get(reply, "offer", GST_TYPE_WEBRTC_SESSION_DESCRIPTION,
                          &offer, NULL);
    }
    if (!offer) {
        emit_error(rtc, "call offer reply was empty");
        gst_promise_unref(promise);
        return;
    }
    gchar *text = gst_sdp_message_as_text(offer->sdp);
    if (text && rtc->callbacks.local_sdp) {
        rtc->callbacks.local_sdp((int)offer->type, text, rtc->user_data);
    }
    g_free(text);
    GstPromise *local = gst_promise_new_with_change_func(
        on_local_description_set, rtc, NULL);
    g_signal_emit_by_name(rtc->webrtc, "set-local-description", offer, local);
    gst_webrtc_session_description_free(offer);
    gst_promise_unref(promise);
}

static void create_answer_internal(TgxRtc *rtc);

static void on_answer_created(GstPromise *promise, gpointer user_data) {
    TgxRtc *rtc = user_data;
    rtc->answer_requested = FALSE;
    if (gst_promise_wait(promise) != GST_PROMISE_RESULT_REPLIED) {
        emit_error(rtc, "failed to create call answer");
        gst_promise_unref(promise);
        return;
    }
    const GstStructure *reply = gst_promise_get_reply(promise);
    GstWebRTCSessionDescription *answer = NULL;
    if (reply) {
        gst_structure_get(reply, "answer", GST_TYPE_WEBRTC_SESSION_DESCRIPTION,
                          &answer, NULL);
    }
    if (!answer) {
        emit_error(rtc, "call answer reply was empty");
        gst_promise_unref(promise);
        return;
    }
    gchar *text = gst_sdp_message_as_text(answer->sdp);
    if (text && rtc->callbacks.local_sdp) {
        rtc->callbacks.local_sdp((int)answer->type, text, rtc->user_data);
    }
    g_free(text);
    GstPromise *local = gst_promise_new_with_change_func(
        on_local_description_set, rtc, NULL);
    g_signal_emit_by_name(rtc->webrtc, "set-local-description", answer, local);
    gst_webrtc_session_description_free(answer);
    gst_promise_unref(promise);
}

static void on_remote_description_set(GstPromise *promise, gpointer user_data) {
    TgxRtc *rtc = user_data;
    gboolean remote_was_offer = GPOINTER_TO_INT(g_object_get_data(
        G_OBJECT(rtc->webrtc), "tgx-remote-was-offer"));
    if (gst_promise_wait(promise) != GST_PROMISE_RESULT_REPLIED) {
        emit_error(rtc, "failed to apply remote description");
        gst_promise_unref(promise);
        return;
    }
    gst_promise_unref(promise);
    if (remote_was_offer) {
        create_answer_internal(rtc);
    }
}

static void create_offer_internal(TgxRtc *rtc) {
    if (!rtc || rtc->offer_requested) {
        return;
    }
    rtc->offer_requested = TRUE;
    GstPromise *promise = gst_promise_new_with_change_func(
        on_offer_created, rtc, NULL);
    g_signal_emit_by_name(rtc->webrtc, "create-offer", NULL, promise);
}

static void create_answer_internal(TgxRtc *rtc) {
    if (!rtc || rtc->answer_requested) {
        return;
    }
    rtc->answer_requested = TRUE;
    GstPromise *promise = gst_promise_new_with_change_func(
        on_answer_created, rtc, NULL);
    g_signal_emit_by_name(rtc->webrtc, "create-answer", NULL, promise);
}

static void on_negotiation_needed(GstElement *webrtc, gpointer user_data) {
    TgxRtc *rtc = user_data;
    if (rtc->offerer && rtc->pipeline_started) {
        create_offer_internal(rtc);
    }
}

void tgx_rtc_free(TgxRtc *rtc);

static gboolean build_audio_branch(TgxRtc *rtc) {
    TgxRtcBranch *branch = &rtc->audio;
    if (branch->attached) {
        return TRUE;
    }
    GstElement *source = make_element(rtc, "autoaudiosrc", "audiotestsrc");
    GstElement *convert = make_element(rtc, "audioconvert", NULL);
    GstElement *resample = make_element(rtc, "audioresample", NULL);
    GstElement *raw_caps = make_capsfilter(
        rtc, "audio/x-raw,format=S16LE,rate=48000,channels=1");
    GstElement *encoder = make_element(rtc, "opusenc", NULL);
    GstElement *payloader = make_element(rtc, "rtpopuspay", NULL);
    GstElement *rtp_caps = make_capsfilter(
        rtc, "application/x-rtp,media=audio,encoding-name=OPUS,payload=111,clock-rate=48000");
    GstElement *valve = make_element(rtc, "valve", NULL);
    GstElement *queue = make_element(rtc, "queue", NULL);
    if (!source || !convert || !resample || !raw_caps || !encoder ||
        !payloader || !rtp_caps || !valve || !queue) {
        return FALSE;
    }
    branch->source = source;
    branch->valve = valve;
    rtc->audio_valve = valve;
    branch_push(branch, source);
    branch_push(branch, convert);
    branch_push(branch, resample);
    branch_push(branch, raw_caps);
    branch_push(branch, encoder);
    branch_push(branch, payloader);
    branch_push(branch, rtp_caps);
    branch_push(branch, valve);
    branch_push(branch, queue);
    for (guint i = 0; i < branch->count; i++) {
        gst_bin_add(GST_BIN(rtc->pipeline), branch->elements[i]);
    }
    for (guint i = 0; i + 1 < branch->count; i++) {
        if (!gst_element_link(branch->elements[i], branch->elements[i + 1])) {
            emit_error(rtc, "failed to link audio source");
            return FALSE;
        }
    }
    GstPad *src_pad = gst_element_get_static_pad(queue, "src");
    branch->webrtc_sink = gst_element_request_pad_simple(rtc->webrtc, "sink_%u");
    if (!src_pad || !branch->webrtc_sink ||
        gst_pad_link(src_pad, branch->webrtc_sink) != GST_PAD_LINK_OK) {
        emit_error(rtc, "failed to link audio to webrtcbin");
        if (src_pad) {
            gst_object_unref(src_pad);
        }
        return FALSE;
    }
    gst_object_unref(src_pad);
    branch->attached = TRUE;
    return TRUE;
}

static gboolean build_video_branch(TgxRtc *rtc, TgxRtcBranch *branch) {
    if (branch->attached) {
        return TRUE;
    }
    GstElement *source = NULL;
    GstElement *convert = make_element(rtc, "videoconvert", NULL);
    GstElement *scale = make_element(rtc, "videoscale", NULL);
    GstElement *rate = make_element(rtc, "videorate", NULL);
    GstElement *raw_caps = NULL;
    GstElement *encoder = make_element(rtc, "vp8enc", NULL);
    GstElement *payloader = make_element(rtc, "rtpvp8pay", NULL);
    GstElement *rtp_caps = NULL;
    GstElement *valve = make_element(rtc, "valve", NULL);
    GstElement *queue = make_element(rtc, "queue", NULL);
    if (branch == &rtc->video) {
        source = make_element(rtc, "autovideosrc", "videotestsrc");
        raw_caps = make_capsfilter(
            rtc, "video/x-raw,width=640,height=480,framerate=30/1");
        rtp_caps = make_capsfilter(
            rtc, "application/x-rtp,media=video,encoding-name=VP8,payload=96,clock-rate=90000");
    } else {
        source = make_element(rtc, "ximagesrc", NULL);
        if (source) {
            g_object_set(source, "use-damage", FALSE, NULL);
            g_object_set(source, "show-cursor", TRUE, NULL);
        }
        raw_caps = make_capsfilter(
            rtc, "video/x-raw,width=1280,height=720,framerate=10/1");
        rtp_caps = make_capsfilter(
            rtc, "application/x-rtp,media=video,encoding-name=VP8,payload=97,clock-rate=90000");
    }
    if (!source || !convert || !scale || !rate || !raw_caps || !encoder ||
        !payloader || !rtp_caps || !valve || !queue) {
        return FALSE;
    }
    if (encoder) {
        g_object_set(encoder, "deadline", 1, NULL);
    }
    branch->source = source;
    branch->valve = valve;
    branch_push(branch, source);
    branch_push(branch, convert);
    branch_push(branch, scale);
    branch_push(branch, rate);
    branch_push(branch, raw_caps);
    branch_push(branch, encoder);
    branch_push(branch, payloader);
    branch_push(branch, rtp_caps);
    branch_push(branch, valve);
    branch_push(branch, queue);
    for (guint i = 0; i < branch->count; i++) {
        gst_bin_add(GST_BIN(rtc->pipeline), branch->elements[i]);
    }
    for (guint i = 0; i + 1 < branch->count; i++) {
        if (!gst_element_link(branch->elements[i], branch->elements[i + 1])) {
            emit_error(rtc, "failed to link video source");
            return FALSE;
        }
    }
    GstPad *src_pad = gst_element_get_static_pad(queue, "src");
    branch->webrtc_sink = gst_element_request_pad_simple(rtc->webrtc, "sink_%u");
    if (!src_pad || !branch->webrtc_sink ||
        gst_pad_link(src_pad, branch->webrtc_sink) != GST_PAD_LINK_OK) {
        emit_error(rtc, "failed to link video to webrtcbin");
        if (src_pad) {
            gst_object_unref(src_pad);
        }
        return FALSE;
    }
    gst_object_unref(src_pad);
    branch->attached = TRUE;
    if (rtc->pipeline_started) {
        for (guint i = 0; i < branch->count; i++) {
            gst_element_sync_state_with_parent(branch->elements[i]);
        }
    }
    return TRUE;
}

static void set_branch_enabled(GstElement *branch_source, GstElement *valve, gboolean enabled) {
    if (valve) {
        g_object_set(valve, "drop", enabled ? FALSE : TRUE, NULL);
    }
    if (branch_source) {
        gst_element_set_state(branch_source, enabled ? GST_STATE_PLAYING : GST_STATE_PAUSED);
    }
}

TgxRtc *tgx_rtc_new(const char *stun, const char *turn, int audio, int video, int screen,
                    const TgxRtcCallbacks *callbacks, void *user_data) {
    TgxRtc *rtc = g_new0(TgxRtc, 1);
    rtc->callbacks = *callbacks;
    rtc->user_data = user_data;
    rtc->last_state = -1;
    rtc->offerer = FALSE;
    rtc->pipeline = gst_pipeline_new("tgx-call");
    rtc->webrtc = gst_element_factory_make("webrtcbin", "webrtc");
    if (!rtc->pipeline || !rtc->webrtc) {
        emit_error(rtc, "GStreamer webrtcbin is unavailable");
        if (rtc->pipeline) {
            gst_object_unref(rtc->pipeline);
        }
        if (rtc->webrtc) {
            gst_object_unref(rtc->webrtc);
        }
        g_free(rtc);
        return NULL;
    }
    if (stun && stun[0] != '\0') {
        g_object_set(rtc->webrtc, "stun-server", stun, NULL);
    }
    if (turn && turn[0] != '\0') {
        g_object_set(rtc->webrtc, "turn-server", turn, NULL);
    }
    gst_bin_add(GST_BIN(rtc->pipeline), rtc->webrtc);
    g_signal_connect(rtc->webrtc, "pad-added", G_CALLBACK(on_rx_pad_added), rtc);
    g_signal_connect(rtc->webrtc, "on-ice-candidate", G_CALLBACK(on_ice_candidate), rtc);
    g_signal_connect(rtc->webrtc, "on-negotiation-needed", G_CALLBACK(on_negotiation_needed), rtc);
    if (audio && !build_audio_branch(rtc)) {
        tgx_rtc_free(rtc);
        return NULL;
    }
    if (video && !build_video_branch(rtc, &rtc->video)) {
        tgx_rtc_free(rtc);
        return NULL;
    }
    if (screen && !build_video_branch(rtc, &rtc->screen)) {
        tgx_rtc_free(rtc);
        return NULL;
    }
    rtc->pipeline_started = TRUE;
    if (gst_element_set_state(rtc->pipeline, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE) {
        rtc->pipeline_started = FALSE;
        emit_error(rtc, "failed to start WebRTC pipeline");
        tgx_rtc_free(rtc);
        return NULL;
    }
    return rtc;
}

void tgx_rtc_free(TgxRtc *rtc) {
    if (!rtc) {
        return;
    }
    if (rtc->pipeline) {
        gst_element_set_state(rtc->pipeline, GST_STATE_NULL);
    }
    if (rtc->webrtc) {
        g_signal_handlers_disconnect_by_data(rtc->webrtc, rtc);
    }
    if (rtc->audio.webrtc_sink && rtc->webrtc) {
        gst_element_release_request_pad(rtc->webrtc, rtc->audio.webrtc_sink);
    }
    if (rtc->video.webrtc_sink && rtc->webrtc) {
        gst_element_release_request_pad(rtc->webrtc, rtc->video.webrtc_sink);
    }
    if (rtc->screen.webrtc_sink && rtc->webrtc) {
        gst_element_release_request_pad(rtc->webrtc, rtc->screen.webrtc_sink);
    }
    if (rtc->pipeline) {
        gst_object_unref(rtc->pipeline);
    }
    g_free(rtc);
}

void tgx_rtc_set_offerer(TgxRtc *rtc, int offerer) {
    if (rtc) {
        rtc->offerer = offerer != 0;
    }
}

void tgx_rtc_create_offer(TgxRtc *rtc) {
    if (rtc && rtc->pipeline_started) {
        create_offer_internal(rtc);
    }
}

int tgx_rtc_set_remote_description(TgxRtc *rtc, int type, const char *sdp_text) {
    if (!rtc || !sdp_text) {
        return -1;
    }
    GstWebRTCSDPType sdp_type = (GstWebRTCSDPType)type;
    GstSDPMessage *sdp = NULL;
    if (gst_sdp_message_new(&sdp) != GST_SDP_OK) {
        emit_error(rtc, "failed to allocate remote SDP");
        return -1;
    }
    GstSDPResult parsed = gst_sdp_message_parse_buffer(
        (const guint8 *)sdp_text, (guint)strlen(sdp_text), sdp);
    if (parsed != GST_SDP_OK) {
        gst_sdp_message_free(sdp);
        emit_error(rtc, "failed to parse remote SDP");
        return -1;
    }
    GstWebRTCSessionDescription *description =
        gst_webrtc_session_description_new(sdp_type, sdp);
    if (!description) {
        gst_sdp_message_free(sdp);
        emit_error(rtc, "failed to create remote description");
        return -1;
    }
    g_object_set_data(G_OBJECT(rtc->webrtc), "tgx-remote-was-offer",
                      GINT_TO_POINTER(sdp_type == GST_WEBRTC_SDP_TYPE_OFFER));
    GstPromise *promise = gst_promise_new_with_change_func(
        on_remote_description_set, rtc, NULL);
    g_signal_emit_by_name(rtc->webrtc, "set-remote-description", description, promise);
    gst_webrtc_session_description_free(description);
    return 0;
}

int tgx_rtc_add_remote_candidate(TgxRtc *rtc, unsigned int mline, const char *candidate) {
    if (!rtc || !candidate) {
        return -1;
    }
    g_signal_emit_by_name(rtc->webrtc, "add-ice-candidate", mline, candidate);
    return 0;
}

void tgx_rtc_set_muted(TgxRtc *rtc, int muted) {
    if (rtc && rtc->audio_valve) {
        g_object_set(rtc->audio_valve, "drop", muted ? TRUE : FALSE, NULL);
    }
}

void tgx_rtc_set_video_enabled(TgxRtc *rtc, int enabled) {
    if (!rtc) {
        return;
    }
    if (enabled && !rtc->video.attached) {
        if (!build_video_branch(rtc, &rtc->video)) {
            return;
        }
        create_offer_internal(rtc);
    }
    if (rtc->video.attached) {
        set_branch_enabled(rtc->video.source, rtc->video.valve, enabled != 0);
    }
}

void tgx_rtc_set_screen_share(TgxRtc *rtc, int enabled) {
    if (!rtc) {
        return;
    }
    if (enabled && !rtc->screen.attached) {
        if (!build_video_branch(rtc, &rtc->screen)) {
            return;
        }
        create_offer_internal(rtc);
    }
    if (rtc->screen.attached) {
        set_branch_enabled(rtc->screen.source, rtc->screen.valve, enabled != 0);
    }
}

void tgx_rtc_poll(TgxRtc *rtc) {
    if (!rtc || !rtc->pipeline) {
        return;
    }
    GstBus *bus = gst_element_get_bus(rtc->pipeline);
    if (bus) {
        GstMessage *message = NULL;
        while ((message = gst_bus_pop_filtered(bus, GST_MESSAGE_ERROR)) != NULL) {
            GError *error = NULL;
            gchar *debug = NULL;
            gst_message_parse_error(message, &error, &debug);
            if (error) {
                emit_error(rtc, error->message);
                g_error_free(error);
            }
            g_free(debug);
            gst_message_unref(message);
        }
        gst_object_unref(bus);
    }
    gint state = 0;
    g_object_get(rtc->webrtc, "connection-state", &state, NULL);
    if (state != rtc->last_state) {
        rtc->last_state = state;
        if (rtc->callbacks.state_changed) {
            rtc->callbacks.state_changed(state, rtc->user_data);
        }
    }
}
