#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <endpointvolume.h>
#include <wrl/client.h>
#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <stdexcept>
#include <string>
#include <vector>

using Microsoft::WRL::ComPtr;

namespace silli_audio {
constexpr UINT32 RATE = 48000;
constexpr UINT32 CHANNELS = 2;
const GUID MUTE_CONTEXT = {0x1f1f1e31, 0x410f, 0x4d28, {0x9f, 0xc9, 0x50, 0xd2, 0x68, 0x7b, 0xda, 0x78}};

void check(HRESULT hr, const char* step) {
    if (FAILED(hr)) {
        char code[16]{};
        std::snprintf(code, sizeof(code), "0x%08lX", static_cast<unsigned long>(hr));
        throw std::runtime_error(std::string(step) + " (" + code + ")");
    }
}

template<class F> int guard(F action, char* error, size_t length) noexcept {
    try { action(); return 0; }
    catch (const std::exception& e) {
        if (error && length) {
            const size_t n = (std::min)(length - 1, std::strlen(e.what()));
            std::memcpy(error, e.what(), n);
            error[n] = 0;
        }
        return 1;
    } catch (...) {
        if (error && length) error[0] = 0;
        return 1;
    }
}

struct ComScope {
    bool owns = false;
    ComScope() {
        HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        if (hr != RPC_E_CHANGED_MODE) { check(hr, "CoInitializeEx audio"); owns = true; }
    }
    ~ComScope() { if (owns) CoUninitialize(); }
};

WAVEFORMATEX format() {
    WAVEFORMATEX value{};
    value.wFormatTag = WAVE_FORMAT_IEEE_FLOAT;
    value.nChannels = CHANNELS;
    value.nSamplesPerSec = RATE;
    value.wBitsPerSample = 32;
    value.nBlockAlign = CHANNELS * sizeof(float);
    value.nAvgBytesPerSec = RATE * value.nBlockAlign;
    return value;
}

std::wstring device_id(IMMDevice* device) {
    LPWSTR raw = nullptr;
    check(device->GetId(&raw), "IMMDevice::GetId");
    std::wstring id(raw);
    CoTaskMemFree(raw);
    return id;
}

struct Endpoint {
    ComScope com;
    ComPtr<IMMDeviceEnumerator> enumerator;
    ComPtr<IMMDevice> device;
    ComPtr<IAudioClient> client;
    std::wstring id;

    Endpoint() {
        check(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                               IID_PPV_ARGS(enumerator.GetAddressOf())), "MMDeviceEnumerator");
        check(enumerator->GetDefaultAudioEndpoint(eRender, eMultimedia, device.GetAddressOf()), "default audio output");
        id = device_id(device.Get());
        check(device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                               reinterpret_cast<void**>(client.GetAddressOf())), "activate IAudioClient");
    }
    bool is_default() {
        ComPtr<IMMDevice> current;
        check(enumerator->GetDefaultAudioEndpoint(eRender, eMultimedia, current.GetAddressOf()), "check default audio output");
        return id == device_id(current.Get());
    }
};

struct Capture : Endpoint {
    ComPtr<IAudioCaptureClient> capture;
    ComPtr<IAudioEndpointVolume> volume;
    std::vector<float> samples;
    bool mute_applied = false;
    BOOL previous_mute = FALSE;

    Capture() {
        auto fmt = format();
        check(client->Initialize(AUDCLNT_SHAREMODE_SHARED,
              AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
              200000, 0, &fmt, nullptr), "initialize WASAPI loopback 48k stereo");
        check(client->GetService(IID_PPV_ARGS(capture.GetAddressOf())), "IAudioCaptureClient");
        check(device->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_ALL, nullptr,
                               reinterpret_cast<void**>(volume.GetAddressOf())), "IAudioEndpointVolume");
        check(client->Start(), "start WASAPI loopback");
    }
    ~Capture() {
        client->Stop();
        if (mute_applied) volume->SetMute(previous_mute, &MUTE_CONTEXT);
    }
    void silent(bool enabled) {
        if (enabled && !mute_applied) {
            check(volume->GetMute(&previous_mute), "read previous output mute");
            check(volume->SetMute(TRUE, &MUTE_CONTEXT), "mute remote audio output");
            mute_applied = true;
        } else if (!enabled && mute_applied) {
            check(volume->SetMute(previous_mute, &MUTE_CONTEXT), "restore previous output mute");
            mute_applied = false;
        }
    }
    bool muted() {
        BOOL value = FALSE;
        check(volume->GetMute(&value), "read output mute");
        return value != FALSE;
    }
    void read() {
        samples.clear();
        for (int i = 0; i < 128; ++i) {
            UINT32 next = 0;
            check(capture->GetNextPacketSize(&next), "loopback packet size");
            if (!next) break;
            BYTE* data = nullptr;
            UINT32 frames = 0;
            DWORD flags = 0;
            check(capture->GetBuffer(&data, &frames, &flags, nullptr, nullptr), "loopback GetBuffer");
            if (frames > RATE * 2) {
                capture->ReleaseBuffer(frames);
                throw std::runtime_error("oversized loopback audio buffer");
            }
            const size_t count = size_t(frames) * CHANNELS;
            const size_t start = samples.size();
            samples.resize(start + count, 0.0f);
            if (!(flags & AUDCLNT_BUFFERFLAGS_SILENT) && data)
                std::memcpy(samples.data() + start, data, count * sizeof(float));
            check(capture->ReleaseBuffer(frames), "loopback ReleaseBuffer");
        }
    }
};

struct Render : Endpoint {
    ComPtr<IAudioRenderClient> render;
    UINT32 capacity = 0;
    bool started = false;

    Render() {
        auto fmt = format();
        check(client->Initialize(AUDCLNT_SHAREMODE_SHARED,
              AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | AUDCLNT_STREAMFLAGS_NOPERSIST,
              200000, 0, &fmt, nullptr), "initialize WASAPI playback 48k stereo");
        check(client->GetService(IID_PPV_ARGS(render.GetAddressOf())), "IAudioRenderClient");
        check(client->GetBufferSize(&capacity), "audio playback buffer size");
    }
    ~Render() { client->Stop(); }
    UINT32 available() {
        UINT32 padding = 0;
        check(client->GetCurrentPadding(&padding), "audio playback padding");
        return capacity > padding ? capacity - padding : 0;
    }
    UINT32 write(const float* samples, UINT32 frames) {
        UINT32 n = (std::min)(available(), frames);
        if (!n) return 0;
        if (!samples) throw std::runtime_error("null audio playback samples");
        BYTE* target = nullptr;
        check(render->GetBuffer(n, &target), "playback GetBuffer");
        std::memcpy(target, samples, size_t(n) * CHANNELS * sizeof(float));
        check(render->ReleaseBuffer(n, 0), "playback ReleaseBuffer");
        if (!started) { check(client->Start(), "start WASAPI playback"); started = true; }
        return n;
    }
};
} // namespace silli_audio

extern "C" {
int silli_audio_capture_create(void** output, char* error, size_t length) noexcept {
    if (!output) return 1;
    *output = nullptr;
    return silli_audio::guard([&] { *output = new silli_audio::Capture(); }, error, length);
}
int silli_audio_capture_silent(void* context, int silent, char* error, size_t length) noexcept {
    return silli_audio::guard([&] { static_cast<silli_audio::Capture*>(context)->silent(silent != 0); }, error, length);
}
int silli_audio_capture_muted(void* context, int* muted, char* error, size_t length) noexcept {
    return silli_audio::guard([&] { *muted = static_cast<silli_audio::Capture*>(context)->muted() ? 1 : 0; }, error, length);
}
int silli_audio_capture_read(void* context, const float** data, uint32_t* frames, char* error, size_t length) noexcept {
    *data = nullptr;
    *frames = 0;
    return silli_audio::guard([&] {
        auto* capture = static_cast<silli_audio::Capture*>(context);
        capture->read();
        *data = capture->samples.data();
        *frames = static_cast<UINT32>(capture->samples.size() / silli_audio::CHANNELS);
    }, error, length);
}
int silli_audio_capture_default(void* context, int* same, char* error, size_t length) noexcept {
    return silli_audio::guard([&] { *same = static_cast<silli_audio::Capture*>(context)->is_default() ? 1 : 0; }, error, length);
}
void silli_audio_capture_destroy(void* context) noexcept { delete static_cast<silli_audio::Capture*>(context); }

int silli_audio_render_create(void** output, char* error, size_t length) noexcept {
    if (!output) return 1;
    *output = nullptr;
    return silli_audio::guard([&] { *output = new silli_audio::Render(); }, error, length);
}
int silli_audio_render_available(void* context, uint32_t* frames, char* error, size_t length) noexcept {
    return silli_audio::guard([&] { *frames = static_cast<silli_audio::Render*>(context)->available(); }, error, length);
}
int silli_audio_render_write(void* context, const float* data, uint32_t frames, uint32_t* accepted, char* error, size_t length) noexcept {
    *accepted = 0;
    return silli_audio::guard([&] { *accepted = static_cast<silli_audio::Render*>(context)->write(data, frames); }, error, length);
}
int silli_audio_render_default(void* context, int* same, char* error, size_t length) noexcept {
    return silli_audio::guard([&] { *same = static_cast<silli_audio::Render*>(context)->is_default() ? 1 : 0; }, error, length);
}
void silli_audio_render_destroy(void* context) noexcept { delete static_cast<silli_audio::Render*>(context); }
} // extern C
