//! Regra por aplicativo via API nativa, sem serializar caminhos em comandos de shell.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{BSTR, HRESULT};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, RPC_E_CHANGED_MODE, VARIANT_TRUE};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwRule, NetFwPolicy2, NetFwRule, NET_FW_ACTION_ALLOW,
    NET_FW_IP_PROTOCOL_UDP, NET_FW_PROFILE2_ALL, NET_FW_RULE_DIR_IN,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

const NOME_REGRA: &str = "Silli - entrada UDP";

fn contexto<T>(etapa: &str, resultado: windows::core::Result<T>) -> Result<T, String> {
    resultado.map_err(|e| format!("{etapa}: {} (0x{:08X})", e.message(), e.code().0 as u32))
}

struct ApartamentoCom(bool);

impl ApartamentoCom {
    fn inicia() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == RPC_E_CHANGED_MODE {
            // A thread já tem um apartamento COM; não somos responsáveis por encerrá-lo.
            return Ok(Self(false));
        }
        contexto("iniciando a API do Windows", hr.ok())?;
        Ok(Self(true))
    }
}

impl Drop for ApartamentoCom {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn caminho_bstr(alvo: &Path) -> Result<BSTR, String> {
    if !alvo.is_absolute() {
        return Err("o caminho do aplicativo para o Firewall precisa ser absoluto".into());
    }
    let utf16: Vec<u16> = alvo.as_os_str().encode_wide().collect();
    Ok(BSTR::from_wide(&utf16))
}

fn configura_regra(regra: &INetFwRule, caminho: &BSTR) -> Result<(), String> {
    unsafe {
        contexto(
            "definindo o nome da regra",
            regra.SetName(&BSTR::from(NOME_REGRA)),
        )?;
        contexto(
            "definindo o aplicativo da regra",
            regra.SetApplicationName(caminho),
        )?;
        contexto(
            "definindo o protocolo UDP",
            regra.SetProtocol(NET_FW_IP_PROTOCOL_UDP.0),
        )?;
        contexto(
            "definindo a direção de entrada",
            regra.SetDirection(NET_FW_RULE_DIR_IN),
        )?;
        contexto(
            "definindo os perfis de rede",
            regra.SetProfiles(NET_FW_PROFILE2_ALL.0),
        )?;
        contexto(
            "permitindo o acesso de rede",
            regra.SetAction(NET_FW_ACTION_ALLOW),
        )?;
        contexto("habilitando a regra", regra.SetEnabled(VARIANT_TRUE))?;
    }
    Ok(())
}

pub fn libera_programa(alvo: &Path) -> Result<(), String> {
    let _apartamento = ApartamentoCom::inicia()?;
    let caminho = caminho_bstr(alvo)?;
    let nome = BSTR::from(NOME_REGRA);
    unsafe {
        let politica: INetFwPolicy2 = contexto(
            "abrindo o Firewall do Windows",
            CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER),
        )?;
        let regras = contexto("abrindo as regras do Firewall", politica.Rules())?;
        let (regra, nova) = match regras.Item(&nome) {
            Ok(regra) => (regra, false),
            Err(e) if e.code() == HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0) => {
                let regra: INetFwRule = contexto(
                    "criando a regra do Silli",
                    CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER),
                )?;
                (regra, true)
            }
            Err(e) => return contexto("procurando a regra do Silli", Err(e)),
        };
        // Regras existentes são atualizadas em seu próprio objeto. Não apagamos regras antes de criar.
        configura_regra(&regra, &caminho)?;
        if nova {
            contexto("salvando a regra do Silli", regras.Add(&regra))?;
        }
        let salva = contexto("confirmando a regra do Silli", regras.Item(&nome))?;
        let aplicativo = contexto("confirmando o aplicativo da regra", salva.ApplicationName())?;
        let habilitada = contexto("confirmando a liberação de rede", salva.Enabled())?;
        if !aplicativo
            .to_string()
            .eq_ignore_ascii_case(&alvo.to_string_lossy())
            || habilitada != VARIANT_TRUE
        {
            return Err("o Firewall não confirmou a regra habilitada para este executável".into());
        }
    }
    Ok(())
}

pub fn remove_regra() -> Result<(), String> {
    let _apartamento = ApartamentoCom::inicia()?;
    unsafe {
        let politica: INetFwPolicy2 = contexto(
            "abrindo o Firewall do Windows",
            CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER),
        )?;
        let regras = contexto("abrindo as regras do Firewall", politica.Rules())?;
        match regras.Remove(&BSTR::from(NOME_REGRA)) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0) => Ok(()),
            Err(e) => contexto("removendo a regra do Silli", Err(e)),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn regra_ausente_retorna_o_codigo_tratado_na_primeira_instalacao() {
        let _apartamento = ApartamentoCom::inicia().unwrap();
        unsafe {
            let politica: INetFwPolicy2 =
                CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER).unwrap();
            let regras = politica.Rules().unwrap();
            let nome = format!("Silli - teste somente leitura - {}", std::process::id());
            let erro = regras
                .Item(&BSTR::from(nome.as_str()))
                .err()
                .expect("regra de teste ausente");
            assert_eq!(erro.code(), HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0));
        }
    }

    #[test]
    fn api_nativa_aceita_caminhos_com_espacos_e_unicode() {
        let _apartamento = ApartamentoCom::inicia().unwrap();
        for caminho in [
            r"C:\Program Files\Silli\silli.exe",
            r"C:\Usuários\João Silva\Silli\silli.exe",
        ] {
            // Exercita os setters reais do Windows sem adicionar regras à política da máquina.
            let regra: INetFwRule =
                unsafe { CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER).unwrap() };
            configura_regra(&regra, &caminho_bstr(Path::new(caminho)).unwrap()).unwrap();
            unsafe {
                assert_eq!(regra.ApplicationName().unwrap().to_string(), caminho);
                assert_eq!(regra.Protocol().unwrap(), NET_FW_IP_PROTOCOL_UDP.0);
                assert_eq!(regra.Direction().unwrap(), NET_FW_RULE_DIR_IN);
                assert_eq!(regra.Profiles().unwrap(), NET_FW_PROFILE2_ALL.0);
                assert_eq!(regra.Action().unwrap(), NET_FW_ACTION_ALLOW);
                assert_eq!(regra.Enabled().unwrap(), VARIANT_TRUE);
            }
        }
    }
}
