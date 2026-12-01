#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <mfapi.h>
#include <mferror.h>
#include <mfidl.h>
#include <mfobjects.h>
#include <mftransform.h>
#include <codecapi.h>
#include <icodecapi.h>
#include <d3d11.h>
#include <dxgi.h>
#include <wrl/client.h>
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <exception>
#include <new>
#include <stdexcept>
#include <string>
#include <vector>

using Microsoft::WRL::ComPtr;

namespace {

void verifica(HRESULT hr, const char* etapa) {
    if (FAILED(hr)) {
        char codigo[16]{};
        std::snprintf(codigo, sizeof(codigo), "0x%08lX", static_cast<unsigned long>(hr));
        throw std::runtime_error(std::string(etapa) + " falhou (" + codigo + ")");
    }
}

void copia_erro(char* destino, size_t tamanho, const std::string& erro) noexcept {
    if (!destino || tamanho == 0) return;
    const size_t n = (std::min)(tamanho - 1, erro.size());
    std::memcpy(destino, erro.data(), n);
    destino[n] = '\0';
}

struct InicializacaoMf {
    bool com_inicializado = false;
    bool mf_inicializado = false;

    InicializacaoMf() {
        const HRESULT co = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        if (FAILED(co)) verifica(co, "CoInitializeEx");
        com_inicializado = true;
        try {
            verifica(MFStartup(MF_VERSION, MFSTARTUP_FULL), "MFStartup");
            mf_inicializado = true;
        } catch (...) {
            CoUninitialize();
            com_inicializado = false;
            throw;
        }
    }

    ~InicializacaoMf() {
        if (mf_inicializado) MFShutdown();
        if (com_inicializado) CoUninitialize();
    }
};

class EncoderMf {
    // Os ComPtrs são destruídos antes de InicializacaoMf, então o MF continua ativo durante Release.
    InicializacaoMf inicializacao_;
    ComPtr<IMFTransform> transform_;
    ComPtr<IMFMediaEventGenerator> eventos_;
    ComPtr<ICodecAPI> codec_api_;
    ComPtr<IMFDXGIDeviceManager> device_manager_;
    ComPtr<ID3D11Device> d3d_device_;
    ComPtr<ID3D11DeviceContext> d3d_context_;
    ComPtr<ID3D11Texture2D> textura_entrada_;
    MFT_OUTPUT_STREAM_INFO info_saida_{};
    UINT32 largura_;
    UINT32 altura_;
    UINT32 fps_;
    std::string nome_;
    std::vector<BYTE> pacote_;
    bool usa_d3d11_ = false;

    bool configura(IMFTransform* transform, UINT32 bitrate, std::string& falha) {
        ComPtr<IMFAttributes> atributos;
        HRESULT hr = transform->GetAttributes(atributos.GetAddressOf());
        if (SUCCEEDED(hr)) {
            UINT32 assincrono = FALSE;
            if (SUCCEEDED(atributos->GetUINT32(MF_TRANSFORM_ASYNC, &assincrono)) && assincrono) {
                hr = atributos->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK, TRUE);
                if (FAILED(hr)) { falha = "não desbloqueou o MFT assíncrono"; return false; }
                hr = transform->QueryInterface(IID_PPV_ARGS(eventos_.GetAddressOf()));
                if (FAILED(hr)) { falha = "MFT assíncrono sem IMFMediaEventGenerator"; return false; }
            }
            UINT32 d3d11_aware = FALSE;
            if (d3d_device_ && SUCCEEDED(atributos->GetUINT32(MF_SA_D3D11_AWARE, &d3d11_aware)) && d3d11_aware) {
                UINT token = 0;
                hr = MFCreateDXGIDeviceManager(&token, device_manager_.GetAddressOf());
                if (SUCCEEDED(hr)) hr = device_manager_->ResetDevice(d3d_device_.Get(), token);
                if (SUCCEEDED(hr)) hr = transform->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, reinterpret_cast<ULONG_PTR>(device_manager_.Get()));
                if (SUCCEEDED(hr)) usa_d3d11_ = true;
                else device_manager_.Reset();
            }
        }

        ComPtr<IMFMediaType> saida;
        hr = MFCreateMediaType(saida.GetAddressOf());
        if (FAILED(hr)) { falha = "não criou o tipo de mídia H.264"; return false; }
        saida->SetGUID(MF_MT_MAJOR_TYPE, MFMediaType_Video);
        saida->SetGUID(MF_MT_SUBTYPE, MFVideoFormat_H264);
        saida->SetUINT64(MF_MT_FRAME_SIZE, (UINT64(largura_) << 32) | altura_);
        saida->SetUINT64(MF_MT_FRAME_RATE, (UINT64(fps_) << 32) | 1);
        saida->SetUINT64(MF_MT_PIXEL_ASPECT_RATIO, (UINT64(1) << 32) | 1);
        saida->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
        saida->SetUINT32(MF_MT_AVG_BITRATE, bitrate);
        hr = transform->SetOutputType(0, saida.Get(), 0);
        if (FAILED(hr)) { falha = "MFT recusou a saída H.264"; return false; }

        bool tipo_entrada_ok = false;
        for (DWORD i = 0; i < 16; ++i) {
            ComPtr<IMFMediaType> entrada;
            hr = transform->GetInputAvailableType(0, i, entrada.GetAddressOf());
            if (FAILED(hr)) break;
            GUID subtipo{};
            if (FAILED(entrada->GetGUID(MF_MT_SUBTYPE, &subtipo))) continue;
            if (!IsEqualGUID(subtipo, MFVideoFormat_ARGB32) && !IsEqualGUID(subtipo, MFVideoFormat_RGB32)) continue;

            entrada->SetUINT64(MF_MT_FRAME_SIZE, (UINT64(largura_) << 32) | altura_);
            entrada->SetUINT64(MF_MT_FRAME_RATE, (UINT64(fps_) << 32) | 1);
            entrada->SetUINT64(MF_MT_PIXEL_ASPECT_RATIO, (UINT64(1) << 32) | 1);
            entrada->SetUINT32(MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
            // BGRA da captura DXGI está em ordem top-down; MF representa RGB com stride negativo.
            entrada->SetUINT32(MF_MT_DEFAULT_STRIDE, static_cast<UINT32>(-static_cast<LONG>(largura_ * 4)));
            entrada->SetUINT32(MF_MT_FIXED_SIZE_SAMPLES, TRUE);
            entrada->SetUINT32(MF_MT_SAMPLE_SIZE, largura_ * altura_ * 4);
            hr = transform->SetInputType(0, entrada.Get(), 0);
            if (SUCCEEDED(hr)) { tipo_entrada_ok = true; break; }
        }
        if (!tipo_entrada_ok) { falha = "MFT não aceita quadros BGRA/RGB32"; return false; }

        transform->QueryInterface(IID_PPV_ARGS(codec_api_.GetAddressOf()));
        if (codec_api_) {
            VARIANT valor;
            VariantInit(&valor);
            valor.vt = VT_BOOL;
            valor.boolVal = VARIANT_TRUE;
            codec_api_->SetValue(&CODECAPI_AVLowLatencyMode, &valor);
            VariantClear(&valor);

            VariantInit(&valor);
            valor.vt = VT_UI4;
            valor.ulVal = bitrate;
            codec_api_->SetValue(&CODECAPI_AVEncCommonMeanBitRate, &valor);
            VariantClear(&valor);
        }

        hr = transform->GetOutputStreamInfo(0, &info_saida_);
        if (FAILED(hr)) { falha = "não obteve as propriedades da saída do MFT"; return false; }
        hr = transform->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
        if (FAILED(hr)) { falha = "não iniciou o fluxo do MFT"; return false; }
        hr = transform->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
        if (FAILED(hr)) { falha = "não iniciou os quadros do MFT"; return false; }
        return true;
    }

    bool tenta_saida(IMFSample* amostra_fornecida, ComPtr<IMFSample>& amostra, std::string& falha) {
        MFT_OUTPUT_DATA_BUFFER saida{};
        saida.dwStreamID = 0;
        const bool mft_fornece = (info_saida_.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES) != 0;
        if (!mft_fornece) {
            amostra = amostra_fornecida;
            if (!amostra) {
                HRESULT hr = MFCreateSample(amostra.GetAddressOf());
                if (FAILED(hr)) { falha = "não criou amostra de saída"; return false; }
                ComPtr<IMFMediaBuffer> buffer;
                const DWORD tamanho = (std::max)(info_saida_.cbSize, DWORD(1 << 20));
                hr = MFCreateMemoryBuffer(tamanho, buffer.GetAddressOf());
                if (FAILED(hr)) { falha = "não criou buffer de saída"; return false; }
                hr = amostra->AddBuffer(buffer.Get());
                if (FAILED(hr)) { falha = "não anexou buffer de saída"; return false; }
            }
            saida.pSample = amostra.Get();
        }

        DWORD status = 0;
        HRESULT hr = transform_->ProcessOutput(0, 1, &saida, &status);
        if (saida.pEvents) saida.pEvents->Release();
        if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) return false;
        if (FAILED(hr)) {
            falha = "ProcessOutput retornou erro";
            verifica(hr, "ProcessOutput");
        }
        if (mft_fornece && saida.pSample) amostra.Attach(saida.pSample);
        if (!amostra) return false;

        ComPtr<IMFMediaBuffer> contiguo;
        hr = amostra->ConvertToContiguousBuffer(contiguo.GetAddressOf());
        if (FAILED(hr)) { falha = "não juntou o buffer H.264"; return false; }
        BYTE* dados = nullptr;
        DWORD tamanho = 0;
        hr = contiguo->Lock(&dados, nullptr, &tamanho);
        if (FAILED(hr)) { falha = "não leu o buffer H.264"; return false; }
        pacote_.assign(dados, dados + tamanho);
        contiguo->Unlock();
        return !pacote_.empty();
    }

    void prepara_amostra(IMFSample* amostra, LONGLONG pts) {
        verifica(amostra->SetSampleTime(pts * 1000), "SetSampleTime");
        verifica(amostra->SetSampleDuration(10'000'000LL / fps_), "SetSampleDuration");
    }

    void forca_quadro_chave(bool chave) {
        if (!chave || !codec_api_) return;
        VARIANT valor;
        VariantInit(&valor);
        valor.vt = VT_BOOL;
        valor.boolVal = VARIANT_TRUE;
        codec_api_->SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &valor);
        VariantClear(&valor);
    }

    const std::vector<BYTE>& processa_amostra(IMFSample* entrada, bool chave) {
        forca_quadro_chave(chave);
        const auto limite = std::chrono::steady_clock::now() + std::chrono::milliseconds(500);
        bool alimentou = false;
        pacote_.clear();
        while (std::chrono::steady_clock::now() < limite) {
            if (!eventos_) {
                if (!alimentou) {
                    verifica(transform_->ProcessInput(0, entrada, 0), "ProcessInput");
                    alimentou = true;
                }
                ComPtr<IMFSample> saida;
                std::string falha;
                if (tenta_saida(nullptr, saida, falha)) return pacote_;
                if (pacote_.empty()) throw std::runtime_error("MFT pediu mais entrada sem produzir um quadro");
                continue;
            }

            ComPtr<IMFMediaEvent> evento;
            HRESULT hr = eventos_->GetEvent(MF_EVENT_FLAG_NO_WAIT, evento.GetAddressOf());
            if (hr == MF_E_NO_EVENTS_AVAILABLE) { Sleep(1); continue; }
            verifica(hr, "GetEvent do MFT");
            MediaEventType tipo{};
            verifica(evento->GetType(&tipo), "GetType do evento MF");
            if (tipo == METransformNeedInput && !alimentou) {
                verifica(transform_->ProcessInput(0, entrada, 0), "ProcessInput");
                alimentou = true;
            } else if (tipo == METransformHaveOutput) {
                ComPtr<IMFSample> saida;
                std::string falha;
                if (tenta_saida(nullptr, saida, falha)) return pacote_;
            }
        }
        throw std::runtime_error("MFT H.264 não produziu o quadro no limite de 500 ms");
    }

public:
    EncoderMf(UINT32 largura, UINT32 altura, UINT32 fps, UINT32 bitrate, ID3D11Device* device, ID3D11DeviceContext* contexto)
        : largura_(largura), altura_(altura), fps_(fps) {
        d3d_device_ = device;
        d3d_context_ = contexto;
        MFT_REGISTER_TYPE_INFO tipo_saida{MFMediaType_Video, MFVideoFormat_H264};
        IMFActivate** ativacoes = nullptr;
        UINT32 quantidade = 0;
        HRESULT hr = MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER,
                               MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                               nullptr, &tipo_saida, &ativacoes, &quantidade);
        verifica(hr, "MFTEnumEx de encoders de hardware");
        std::string ultima_falha = "nenhum MFT H.264 de hardware disponível";
        nome_ = "Windows Media Foundation - encoder de hardware";
        for (UINT32 i = 0; i < quantidade; ++i) {
            ComPtr<IMFTransform> candidato;
            hr = ativacoes[i]->ActivateObject(IID_PPV_ARGS(candidato.GetAddressOf()));
            if (SUCCEEDED(hr)) {
                std::string motivo;
                if (configura(candidato.Get(), bitrate, motivo)) {
                    transform_ = candidato;
                    break;
                }
                ultima_falha = motivo;
                eventos_.Reset();
                codec_api_.Reset();
                device_manager_.Reset();
                usa_d3d11_ = false;
            } else {
                ultima_falha = "não ativou o MFT H.264 de hardware";
            }
            ativacoes[i]->ShutdownObject();
        }
        for (UINT32 i = 0; i < quantidade; ++i) ativacoes[i]->Release();
        CoTaskMemFree(ativacoes);
        if (!transform_) throw std::runtime_error(ultima_falha);
    }

    const char* nome() const noexcept { return nome_.c_str(); }
    bool usa_d3d11() const noexcept { return usa_d3d11_; }

    const std::vector<BYTE>& codifica(const BYTE* bgra, size_t tamanho, LONGLONG pts, bool chave) {
        const size_t esperado = static_cast<size_t>(largura_) * altura_ * 4;
        if (!bgra || tamanho < esperado) throw std::runtime_error("quadro BGRA menor que a resolução configurada");

        ComPtr<IMFSample> entrada;
        ComPtr<IMFMediaBuffer> buffer_entrada;
        HRESULT hr = MFCreateSample(entrada.GetAddressOf());
        verifica(hr, "MFCreateSample de entrada");
        hr = MFCreateMemoryBuffer(static_cast<DWORD>(esperado), buffer_entrada.GetAddressOf());
        verifica(hr, "MFCreateMemoryBuffer de entrada");
        BYTE* destino = nullptr;
        DWORD maximo = 0;
        hr = buffer_entrada->Lock(&destino, &maximo, nullptr);
        verifica(hr, "Lock do quadro de entrada");
        if (maximo < esperado) {
            buffer_entrada->Unlock();
            throw std::runtime_error("buffer de entrada menor que o quadro BGRA");
        }
        std::memcpy(destino, bgra, esperado);
        buffer_entrada->Unlock();
        verifica(buffer_entrada->SetCurrentLength(static_cast<DWORD>(esperado)), "SetCurrentLength de entrada");
        verifica(entrada->AddBuffer(buffer_entrada.Get()), "AddBuffer de entrada");
        prepara_amostra(entrada.Get(), pts);
        return processa_amostra(entrada.Get(), chave);
    }

    const std::vector<BYTE>& codifica_textura(ID3D11Texture2D* origem, LONGLONG pts, bool chave) {
        if (!usa_d3d11_ || !d3d_context_) throw std::runtime_error("MFT não aceitou o device manager D3D11");
        if (!origem) throw std::runtime_error("textura DXGI nula");
        D3D11_TEXTURE2D_DESC desc{};
        origem->GetDesc(&desc);
        if (desc.Width != largura_ || desc.Height != altura_ || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM || desc.ArraySize != 1 || desc.SampleDesc.Count != 1)
            throw std::runtime_error("a textura DXGI não corresponde à resolução/ARGB32 do encoder");
        if (!textura_entrada_) {
            desc.Usage = D3D11_USAGE_DEFAULT;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = 0;
            desc.MiscFlags = 0;
            verifica(d3d_device_->CreateTexture2D(&desc, nullptr, textura_entrada_.GetAddressOf()), "CreateTexture2D para o encoder");
        }
        d3d_context_->CopyResource(textura_entrada_.Get(), origem);
        ComPtr<IMFMediaBuffer> buffer;
        verifica(MFCreateDXGISurfaceBuffer(IID_ID3D11Texture2D, textura_entrada_.Get(), 0, FALSE, buffer.GetAddressOf()), "MFCreateDXGISurfaceBuffer");
        ComPtr<IMFSample> entrada;
        verifica(MFCreateSample(entrada.GetAddressOf()), "MFCreateSample de textura");
        verifica(entrada->AddBuffer(buffer.Get()), "AddBuffer de textura");
        prepara_amostra(entrada.Get(), pts);
        return processa_amostra(entrada.Get(), chave);
    }

    const std::vector<BYTE>& codifica_textura_repetida(LONGLONG pts, bool chave) {
        if (!textura_entrada_) throw std::runtime_error("ainda não existe textura DXGI para repetir");
        ComPtr<IMFMediaBuffer> buffer;
        verifica(MFCreateDXGISurfaceBuffer(IID_ID3D11Texture2D, textura_entrada_.Get(), 0, FALSE, buffer.GetAddressOf()), "MFCreateDXGISurfaceBuffer repetido");
        ComPtr<IMFSample> entrada;
        verifica(MFCreateSample(entrada.GetAddressOf()), "MFCreateSample repetido");
        verifica(entrada->AddBuffer(buffer.Get()), "AddBuffer repetido");
        prepara_amostra(entrada.Get(), pts);
        return processa_amostra(entrada.Get(), chave);
    }
};

} // namespace

extern "C" {

__declspec(dllexport) int silli_mf_encoder_create(uint32_t largura, uint32_t altura, uint32_t fps,
                                                   uint32_t bitrate, void* device, void* contexto_d3d,
                                                   void** saida,
                                                   char* erro, size_t erro_tamanho) noexcept {
    if (!saida) { copia_erro(erro, erro_tamanho, "ponteiro de saída nulo"); return 1; }
    *saida = nullptr;
    try {
        if (largura == 0 || altura == 0 || fps == 0 || (largura & 1) || (altura & 1))
            throw std::runtime_error("resolução ou FPS inválido para H.264");
        *saida = new EncoderMf(largura, altura, fps, bitrate,
                              static_cast<ID3D11Device*>(device),
                              static_cast<ID3D11DeviceContext*>(contexto_d3d));
        return 0;
    } catch (const std::exception& e) {
        copia_erro(erro, erro_tamanho, e.what());
        return 1;
    } catch (...) {
        copia_erro(erro, erro_tamanho, "erro desconhecido ao iniciar Media Foundation");
        return 1;
    }
}

__declspec(dllexport) int silli_mf_encoder_uses_d3d(void* contexto) noexcept {
    return contexto && static_cast<EncoderMf*>(contexto)->usa_d3d11() ? 1 : 0;
}

__declspec(dllexport) int silli_mf_encoder_encode(void* contexto, const uint8_t* bgra, size_t tamanho,
                                                   int64_t pts_100us, int forcar_chave,
                                                   const uint8_t** dados, size_t* dados_tamanho,
                                                   char* erro, size_t erro_tamanho) noexcept {
    if (!contexto || !dados || !dados_tamanho) {
        copia_erro(erro, erro_tamanho, "contexto ou saída nulos");
        return 1;
    }
    *dados = nullptr;
    *dados_tamanho = 0;
    try {
        auto* encoder = static_cast<EncoderMf*>(contexto);
        const auto& pacote = encoder->codifica(bgra, tamanho, pts_100us, forcar_chave != 0);
        *dados = pacote.data();
        *dados_tamanho = pacote.size();
        return 0;
    } catch (const std::exception& e) {
        copia_erro(erro, erro_tamanho, e.what());
        return 1;
    } catch (...) {
        copia_erro(erro, erro_tamanho, "erro desconhecido ao codificar H.264");
        return 1;
    }
}

__declspec(dllexport) int silli_mf_encoder_encode_texture(void* contexto, void* texture, int64_t pts_100us,
                                                           int forcar_chave, const uint8_t** dados,
                                                           size_t* dados_tamanho, char* erro,
                                                           size_t erro_tamanho) noexcept {
    if (!contexto || !dados || !dados_tamanho) {
        copia_erro(erro, erro_tamanho, "contexto ou saída nulos");
        return 1;
    }
    *dados = nullptr;
    *dados_tamanho = 0;
    try {
        auto* encoder = static_cast<EncoderMf*>(contexto);
        const auto& pacote = encoder->codifica_textura(static_cast<ID3D11Texture2D*>(texture), pts_100us, forcar_chave != 0);
        *dados = pacote.data();
        *dados_tamanho = pacote.size();
        return 0;
    } catch (const std::exception& e) {
        copia_erro(erro, erro_tamanho, e.what());
        return 1;
    } catch (...) {
        copia_erro(erro, erro_tamanho, "erro desconhecido ao codificar textura DXGI");
        return 1;
    }
}

__declspec(dllexport) int silli_mf_encoder_repeat_texture(void* contexto, int64_t pts_100us,
                                                          int forcar_chave, const uint8_t** dados,
                                                          size_t* dados_tamanho, char* erro,
                                                          size_t erro_tamanho) noexcept {
    if (!contexto || !dados || !dados_tamanho) {
        copia_erro(erro, erro_tamanho, "contexto ou saída nulos");
        return 1;
    }
    *dados = nullptr;
    *dados_tamanho = 0;
    try {
        auto* encoder = static_cast<EncoderMf*>(contexto);
        const auto& pacote = encoder->codifica_textura_repetida(pts_100us, forcar_chave != 0);
        *dados = pacote.data();
        *dados_tamanho = pacote.size();
        return 0;
    } catch (const std::exception& e) {
        copia_erro(erro, erro_tamanho, e.what());
        return 1;
    } catch (...) {
        copia_erro(erro, erro_tamanho, "erro desconhecido ao repetir textura DXGI");
        return 1;
    }
}

__declspec(dllexport) void silli_mf_encoder_destroy(void* contexto) noexcept {
    delete static_cast<EncoderMf*>(contexto);
}

} // extern "C"
