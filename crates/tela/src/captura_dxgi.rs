//! Desktop Duplication com cópia BGRA para memória do processo.

use std::io;
use std::sync::OnceLock;
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};
use windows::Win32::System::Performance::QueryPerformanceFrequency;

pub fn qpc_100us() -> i64 {
    static FREQ: OnceLock<u64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| unsafe {
        let mut v = 0i64;
        let _ = QueryPerformanceFrequency(&mut v);
        v.max(1) as u64
    });
    let mut c = 0i64;
    unsafe {
        let _ = windows::Win32::System::Performance::QueryPerformanceCounter(&mut c);
    }
    ((c.max(0) as u128 * 10_000) / freq as u128) as i64
}

pub struct QuadroCapturado {
    pub bgra: Vec<u8>,
    /// QPC convertido para unidades de 0,1 ms, para casar com o time_base do encoder.
    pub pts: i64,
}

pub struct Capturador {
    device: ID3D11Device,
    contexto: ID3D11DeviceContext,
    duplicacao: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    largura: usize,
    altura: usize,
    formato: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
    frequencia: u64,
}

impl Capturador {
    pub fn novo(monitor: u32) -> io::Result<Self> {
        crate::servico::segue_desktop()?;
        unsafe {
            let fabrica: IDXGIFactory1 = CreateDXGIFactory1().map_err(io::Error::other)?;
            let adaptador = fabrica.EnumAdapters1(0).map_err(io::Error::other)?;
            let saida = adaptador.EnumOutputs(monitor).map_err(io::Error::other)?;
            let saida1: IDXGIOutput1 = saida.cast().map_err(io::Error::other)?;
            let mut device = None;
            let mut contexto = None;
            D3D11CreateDevice(
                &adaptador,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[
                    D3D_FEATURE_LEVEL_11_0,
                    D3D_FEATURE_LEVEL_10_1,
                    D3D_FEATURE_LEVEL_10_0,
                ]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut contexto),
            )
            .map_err(io::Error::other)?;
            let device = device.ok_or_else(|| io::Error::other("D3D11 não retornou device"))?;
            let contexto =
                contexto.ok_or_else(|| io::Error::other("D3D11 não retornou contexto"))?;
            let duplicacao = saida1.DuplicateOutput(&device).map_err(io::Error::other)?;
            let mut frequencia = 0i64;
            QueryPerformanceFrequency(&mut frequencia).map_err(io::Error::other)?;
            Ok(Self {
                device,
                contexto,
                duplicacao,
                staging: None,
                largura: 0,
                altura: 0,
                formato: DXGI_FORMAT_B8G8R8A8_UNORM,
                frequencia: frequencia.max(1) as u64,
            })
        }
    }

    fn staging_para(&mut self, desc: &D3D11_TEXTURE2D_DESC) -> io::Result<()> {
        if self.staging.is_some()
            && self.largura == desc.Width as usize
            && self.altura == desc.Height as usize
            && self.formato == desc.Format
        {
            return Ok(());
        }
        let mut novo = *desc;
        novo.Usage = D3D11_USAGE_STAGING;
        novo.BindFlags = 0;
        novo.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        novo.MiscFlags = 0;
        let mut staging = None;
        unsafe {
            self.device
                .CreateTexture2D(&novo, None, Some(&mut staging))
                .map_err(io::Error::other)?;
        }
        self.staging =
            Some(staging.ok_or_else(|| io::Error::other("D3D11 não criou textura staging"))?);
        self.largura = desc.Width as usize;
        self.altura = desc.Height as usize;
        self.formato = desc.Format;
        Ok(())
    }

    /// Aguarda até `timeout_ms` por uma apresentação nova; não usa uma cadência fixa.
    /// Executa `usar` antes de liberar o quadro DXGI. Isso permite copiar para uma textura
    /// pertencente ao pool do encoder sem fazer leitura de volta para a CPU.
    pub fn proximo_com<T>(
        &mut self,
        timeout_ms: u32,
        usar: impl FnOnce(&ID3D11Texture2D, i64) -> io::Result<T>,
    ) -> io::Result<Option<T>> {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            if let Err(e) = self
                .duplicacao
                .AcquireNextFrame(timeout_ms, &mut info, &mut resource)
            {
                if e.code() == DXGI_ERROR_WAIT_TIMEOUT {
                    return Ok(None);
                }
                return Err(io::Error::other(e));
            }
            let resultado = (|| {
                if info.LastPresentTime == 0 {
                    return Ok(None);
                }
                let resource =
                    resource.ok_or_else(|| io::Error::other("DXGI não retornou o quadro"))?;
                let textura: ID3D11Texture2D = resource.cast().map_err(io::Error::other)?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                textura.GetDesc(&mut desc);
                if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                    return Err(io::Error::other(format!(
                        "DXGI retornou formato {:?}, esperado BGRA",
                        desc.Format
                    )));
                }
                let pts =
                    ((info.LastPresentTime as u128 * 10_000) / self.frequencia as u128) as i64;
                usar(&textura, pts).map(Some)
            })();
            let liberou = self.duplicacao.ReleaseFrame();
            resultado.and_then(|v| liberou.map(|_| v).map_err(io::Error::other))
        }
    }

    pub fn device(&self) -> ID3D11Device {
        self.device.clone()
    }
    pub fn contexto(&self) -> ID3D11DeviceContext {
        self.contexto.clone()
    }

    pub fn proximo(&mut self, timeout_ms: u32) -> io::Result<Option<QuadroCapturado>> {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            if let Err(e) = self
                .duplicacao
                .AcquireNextFrame(timeout_ms, &mut info, &mut resource)
            {
                if e.code() == DXGI_ERROR_WAIT_TIMEOUT {
                    return Ok(None);
                }
                return Err(io::Error::other(e));
            }
            let resultado = (|| {
                if info.LastPresentTime == 0 {
                    return Ok(None);
                }
                let resource =
                    resource.ok_or_else(|| io::Error::other("DXGI não retornou o quadro"))?;
                let textura: ID3D11Texture2D = resource.cast().map_err(io::Error::other)?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                textura.GetDesc(&mut desc);
                if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                    return Err(io::Error::other(format!(
                        "DXGI retornou formato {:?}, esperado BGRA",
                        desc.Format
                    )));
                }
                self.staging_para(&desc)?;
                let staging = self.staging.as_ref().unwrap();
                self.contexto.CopyResource(staging, &textura);
                let mut mapeado = D3D11_MAPPED_SUBRESOURCE::default();
                self.contexto
                    .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapeado))
                    .map_err(io::Error::other)?;
                let copia = (|| {
                    if mapeado.pData.is_null() || mapeado.RowPitch < (self.largura * 4) as u32 {
                        return Err(io::Error::other("mapa de textura DXGI inválido"));
                    }
                    let mut bgra = vec![0u8; self.largura * self.altura * 4];
                    for y in 0..self.altura {
                        let src = (mapeado.pData as *const u8).add(y * mapeado.RowPitch as usize);
                        let dst = bgra.as_mut_ptr().add(y * self.largura * 4);
                        std::ptr::copy_nonoverlapping(src, dst, self.largura * 4);
                    }
                    let pts =
                        ((info.LastPresentTime as u128 * 10_000) / self.frequencia as u128) as i64;
                    Ok(Some(QuadroCapturado { bgra, pts }))
                })();
                self.contexto.Unmap(staging, 0);
                copia
            })();
            let liberou = self.duplicacao.ReleaseFrame();
            resultado.and_then(|v| liberou.map(|_| v).map_err(io::Error::other))
        }
    }
}

unsafe impl Send for Capturador {}
