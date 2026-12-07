//! Serviço supervisor e IPC local. Nenhuma credencial do Windows é armazenada.
use crate::{
    anfitriao::{self, CfgCaptura, EstadoAnfitriao, PedidoAceite},
    config::Config,
};
use std::{
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

static PARANDO: AtomicBool = AtomicBool::new(false);
static CONFIG_SISTEMA: AtomicBool = AtomicBool::new(false);
unsafe extern "C" {
    fn silli_service_run() -> u32;
    fn silli_is_system() -> i32;
    fn silli_service_present() -> u32;
    fn silli_data_path(dest: *mut u16, cap: u32) -> u32;
    fn silli_prepare_data() -> u32;
    fn silli_service_install() -> u32;
    fn silli_service_remove(remove: i32) -> u32;
    fn silli_service_start_existing() -> u32;
    fn silli_follow_desktop() -> i32;
    fn silli_desktop_changed() -> i32;
    fn silli_desktop_name(out: *mut u16, cap: u32) -> u32;
    fn silli_agent_stop_requested(timeout: u32) -> i32;
    fn silli_request_sas() -> u32;
    fn silli_pipe_serve(
        handler: extern "C" fn(*const u8, u32, *mut u8, u32, *mut std::ffi::c_void) -> u32,
        context: *mut std::ffi::c_void,
    ) -> u32;
    fn silli_pipe_query(request: *const u8, size: u32, response: *mut u8, cap: u32) -> u32;
}
fn checked(code: u32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}
pub fn instalado() -> bool {
    unsafe { silli_service_present() != 0 }
}
pub fn usa_config_sistema() -> bool {
    CONFIG_SISTEMA.load(Ordering::Relaxed)
}
pub fn seleciona_config_sistema() {
    CONFIG_SISTEMA.store(true, Ordering::Relaxed);
}
pub fn parando() -> bool {
    PARANDO.load(Ordering::Relaxed)
}
pub fn pasta() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = [0u16; 1024];
    checked(unsafe { silli_data_path(buf.as_mut_ptr(), buf.len() as u32) })
        .expect("ProgramData do Windows");
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]))
}
pub fn instala() -> io::Result<Option<String>> {
    // Preserve the existing machine identity/password when migrating an older install.
    let antiga = Config::carrega_ou_cria()?;
    checked(unsafe { silli_prepare_data() })?;
    let existe = pasta().join("config.txt").exists();
    seleciona_config_sistema();
    if !existe {
        antiga.salva()?;
    }
    checked(unsafe { silli_prepare_data() })?;
    checked(unsafe { silli_service_install() })?;

    // StartServiceW only confirms that the SCM accepted the request. Wait for
    // the session agent to bind its host socket and answer over the protected
    // local pipe before calling the installation ready.
    let limite = std::time::Instant::now() + Duration::from_secs(20);
    while std::time::Instant::now() < limite {
        if consulta().is_some_and(|estado| estado.anfitriao_ativo) {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(Some("O serviço foi registrado, mas o agente do Silli não confirmou que está pronto em 20 segundos. A instalação continuará; confira %ProgramData%\\Silli\\service.log e o estado mostrado na janela do Silli.".into()))
}
pub fn para(remove: bool) -> io::Result<()> {
    checked(unsafe { silli_service_remove(remove as i32) })
}
pub fn inicia() -> io::Result<()> {
    checked(unsafe { silli_service_start_existing() })
}
pub fn executa() -> io::Result<()> {
    checked(unsafe { silli_service_run() })
}
pub fn segue_desktop() -> io::Result<bool> {
    let result = unsafe { silli_follow_desktop() };
    if result < 0 {
        Err(io::Error::from_raw_os_error(-result))
    } else {
        Ok(result != 0)
    }
}
pub fn desktop_mudou() -> bool {
    unsafe { silli_desktop_changed() != 0 }
}
pub fn nome_desktop() -> String {
    let mut b = [0u16; 256];
    if unsafe { silli_desktop_name(b.as_mut_ptr(), 256) } != 0 {
        return "indisponível".into();
    }
    let n = b.iter().position(|&c| c == 0).unwrap_or(256);
    String::from_utf16_lossy(&b[..n])
}
pub fn ctrl_alt_del() -> io::Result<()> {
    checked(unsafe { silli_request_sas() })
}
pub fn mensagem(text: &str) -> Vec<u8> {
    let mut p = vec![b'S', b'I', silli_transporte::pacote::VERSAO, 13];
    let mut n = text.len().min(600);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    p.extend_from_slice(&text.as_bytes()[..n]);
    p
}
pub fn le_mensagem(p: &[u8]) -> Option<&str> {
    (p.len() >= 4 && p.len() <= 604 && p[..4] == [b'S', b'I', silli_transporte::pacote::VERSAO, 13])
        .then(|| std::str::from_utf8(&p[4..]).ok())
        .flatten()
}
pub fn agente() -> io::Result<()> {
    if unsafe { silli_is_system() } == 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "o agente só pode ser iniciado pelo serviço do Silli",
        ));
    }
    seleciona_config_sistema();
    let cfg = Config::carrega_ou_cria()?;
    let estado: Arc<Mutex<EstadoAnfitriao>> = Arc::default();
    let ipc = estado.clone();
    std::thread::spawn(move || {
        let result = unsafe { silli_pipe_serve(atende, Arc::as_ptr(&ipc) as *mut _) };
        if result != 0 {
            crate::registro::conexao(&format!("IPC do serviço indisponível: erro {result}"));
        }
    });
    let stop = estado.clone();
    std::thread::spawn(move || loop {
        if unsafe { silli_agent_stop_requested(250) } != 0 {
            PARANDO.store(true, Ordering::Relaxed);
            if let Ok(e) = stop.lock() {
                e.encerrar.store(true, Ordering::Relaxed);
            }
            break;
        }
    });
    anfitriao::roda(cfg, estado, CfgCaptura::default(), false);
    Ok(())
}

// Tiny bounded IPC protocol, local administrators only. No arbitrary file paths,
// executable names or input injection commands are accepted here.
fn string(out: &mut Vec<u8>, s: &str) {
    let mut end = s.len().min(1000);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    out.extend_from_slice(&(end as u16).to_le_bytes());
    out.extend_from_slice(&s.as_bytes()[..end]);
}
fn packet(out: &mut Vec<u8>, p: &[u8]) {
    let n = p.len().min(1024);
    out.extend_from_slice(&(n as u16).to_le_bytes());
    out.extend_from_slice(&p[..n]);
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn text(&mut self) -> Option<String> {
        let n = u16::from_le_bytes(self.take(2)?.try_into().ok()?) as usize;
        if n > 1000 {
            return None;
        }
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    fn packet(&mut self) -> Option<Vec<u8>> {
        let n = u16::from_le_bytes(self.take(2)?.try_into().ok()?) as usize;
        if n > 1024 {
            return None;
        }
        Some(self.take(n)?.to_vec())
    }
}
fn snapshot(e: &EstadoAnfitriao) -> Vec<u8> {
    let mut out = b"SIP7".to_vec();
    out.extend_from_slice(&e.codigo.to_le_bytes());
    out.push(e.senha_configurada as u8);
    string(&mut out, &e.situacao);
    string(&mut out, &e.audio_status);
    out.push(e.anfitriao_ativo as u8);
    if let Some((addr, nome)) = &e.em_sessao {
        out.push(1);
        string(&mut out, &addr.to_string());
        string(&mut out, nome);
    } else {
        out.push(0)
    }
    if let Some(p) = &e.pedido {
        out.push(1);
        out.extend_from_slice(&p.id.to_le_bytes());
        string(&mut out, &p.de.to_string());
        string(&mut out, &p.nome);
    } else {
        out.push(0)
    }
    // Reserve IPC space for file and clipboard packets while a transfer is active.
    let inicio = e
        .chat
        .len()
        .saturating_sub(if e.extensoes.is_empty() { 6 } else { 2 });
    out.push((e.chat.len() - inicio) as u8);
    for linha in e.chat.iter().skip(inicio) {
        out.push(linha.local as u8);
        out.extend_from_slice(&linha.quando.to_le_bytes());
        let texto: String = linha.texto.chars().filter(|c| !c.is_control()).collect();
        string(&mut out, &texto.chars().take(512).collect::<String>());
    }
    let extensoes: Vec<&Vec<u8>> = e
        .extensoes
        .iter()
        .filter(|p| crate::social::eh_extensao(p))
        .take(7)
        .collect();
    out.push(extensoes.len() as u8);
    for p in extensoes {
        packet(&mut out, p);
    }
    let tentativas = anfitriao::tentativas_recentes(&e.falhas).min(255) as u8;
    out.push(tentativas);
    string(&mut out, &e.ultima_falha.chars().take(128).collect::<String>());
    out
}
fn decode(bytes: &[u8]) -> Option<EstadoAnfitriao> {
    let mut r = Reader(bytes);
    let versao = r.take(4)?;
    if ![&b"SIP3"[..], b"SIP4", b"SIP5", b"SIP6", b"SIP7"].contains(&versao) {
        return None;
    }
    let codigo = u32::from_le_bytes(r.take(4)?.try_into().ok()?);
    let senha_configurada = match r.take(1)?[0] {
        0 => false,
        1 => true,
        _ => return None,
    };
    let situacao = r.text()?;
    let audio_status = r.text()?;
    let anfitriao_ativo = match r.take(1)?[0] {
        0 => false,
        1 => true,
        _ => return None,
    };
    let mut e = EstadoAnfitriao {
        codigo,
        senha_configurada,
        situacao,
        audio_status,
        anfitriao_ativo,
        ..Default::default()
    };
    if r.take(1)?[0] != 0 {
        e.em_sessao = Some((r.text()?.parse().ok()?, r.text()?));
    }
    if r.take(1)?[0] != 0 {
        e.pedido = Some(PedidoAceite {
            id: r.u64()?,
            de: r.text()?.parse().ok()?,
            nome: r.text()?,
        });
    }
    if versao != b"SIP3" {
        let n = r.take(1)?[0] as usize;
        if n > if versao == b"SIP5" { 6 } else { 8 } {
            return None;
        }
        for _ in 0..n {
            let local = match r.take(1)?[0] {
                0 => false,
                1 => true,
                _ => return None,
            };
            let quando = r.u64()?;
            let texto = r.text()?;
            if texto.len() > 512 || texto.chars().any(char::is_control) {
                return None;
            }
            e.chat.push_back(crate::social::LinhaChat {
                local,
                texto,
                quando,
            });
        }
    }
    if versao != b"SIP3" && versao != b"SIP4" {
        let n = r.take(1)?[0] as usize;
        if n > if versao == b"SIP5" { 4 } else { 7 } {
            return None;
        }
        for _ in 0..n {
            let p = r.packet()?;
            if if versao == b"SIP5" {
                crate::transferencia::le(&p).is_none()
            } else {
                !crate::social::eh_extensao(&p)
            } {
                return None;
            }
            e.extensoes.push_back(p);
        }
    }
    if versao == b"SIP7" {
        let n = r.take(1)?[0] as usize;
        let agora = std::time::Instant::now();
        *e.falhas.lock().ok()? = std::iter::repeat_n(agora, n).collect();
        e.ultima_falha = r.text()?;
        if e.ultima_falha.chars().count() > 128 || e.ultima_falha.chars().any(char::is_control) {
            return None;
        }
    }
    if !r.0.is_empty() {
        return None;
    }
    Some(e)
}
fn handle(bytes: &[u8], e: &mut EstadoAnfitriao) -> Option<Vec<u8>> {
    match bytes {
        [0] => {}
        [1] => {
            e.encerrar.store(true, Ordering::Relaxed);
        }
        [2, rest @ ..] if rest.len() == 9 && rest[8] <= 1 => {
            let id = u64::from_le_bytes(rest[..8].try_into().ok()?);
            if e.pedido.as_ref().is_some_and(|p| p.id == id) {
                e.decisao = Some((id, rest[8] != 0));
            }
        }
        [3, lo, hi, rest @ ..] => {
            let n = u16::from_le_bytes([*lo, *hi]) as usize;
            if n > 128 || rest.len() != n {
                return None;
            }
            let nova = String::from_utf8(rest.to_vec()).ok()?;
            if !nova.is_empty() && nova.trim().is_empty() {
                return None;
            }
            let mut cfg = Config::carrega_ou_cria().ok()?;
            cfg.senha = nova;
            cfg.salva().ok()?;
            e.senha_configurada = !cfg.senha.trim().is_empty();
            e.senha = cfg.senha;
        }
        [4, lo, hi, rest @ ..] => {
            let n = u16::from_le_bytes([*lo, *hi]) as usize;
            if n == 0
                || n > crate::social::MAX_CHAT
                || rest.len() != n
                || e.em_sessao.is_none()
                || e.chat_saida.len() >= 64
            {
                return None;
            }
            let texto = String::from_utf8(rest.to_vec()).ok()?;
            let texto: String = texto.chars().filter(|c| !c.is_control()).collect();
            if texto.is_empty() || texto.len() > crate::social::MAX_CHAT {
                return None;
            }
            crate::social::registra(&mut e.chat, true, texto.clone());
            e.chat_saida.push_back(texto);
        }
        [5, lo, hi, rest @ ..] => {
            let n = u16::from_le_bytes([*lo, *hi]) as usize;
            if n == 0
                || n > 1024
                || rest.len() != n
                || e.em_sessao.is_none()
                || e.extensoes_saida.len() >= 64
                || !crate::social::eh_extensao(rest)
            {
                return None;
            }
            e.extensoes_saida.push_back(rest.to_vec());
        }
        [8] => anfitriao::desbloqueia(e),
        [6, n] if *n <= 7 => {
            for _ in 0..*n {
                e.extensoes.pop_front();
            }
        }
        [7, n, rest @ ..] if (1..=7).contains(n) => {
            if e.em_sessao.is_none() || e.extensoes_saida.len().saturating_add(*n as usize) > 64 {
                return None;
            }
            let mut r = Reader(rest);
            let mut pacotes = Vec::with_capacity(*n as usize);
            for _ in 0..*n {
                let p = r.packet()?;
                if !crate::social::eh_extensao(&p) {
                    return None;
                }
                pacotes.push(p);
            }
            if !r.0.is_empty() {
                return None;
            }
            e.extensoes_saida.extend(pacotes);
        }
        _ => return None,
    }
    Some(snapshot(e))
}
extern "C" fn atende(
    data: *const u8,
    len: u32,
    out: *mut u8,
    cap: u32,
    context: *mut std::ffi::c_void,
) -> u32 {
    // Never unwind across the native callback boundary.
    std::panic::catch_unwind(|| unsafe {
        if len > 8192 {
            return 0;
        }
        let state = &*(context as *const Mutex<EstadoAnfitriao>);
        let Ok(mut e) = state.lock() else { return 0 };
        let Some(result) = handle(std::slice::from_raw_parts(data, len as usize), &mut e) else {
            return 0;
        };
        if result.len() > cap as usize {
            return 0;
        }
        std::ptr::copy_nonoverlapping(result.as_ptr(), out, result.len());
        result.len() as u32
    })
    .unwrap_or(0)
}
pub fn espelha(estado: Arc<Mutex<EstadoAnfitriao>>) {
    std::thread::spawn(move || {
        let mut missed = 0;
        let mut pending = std::collections::VecDeque::new();
        loop {
            let (stop, decision, mensagens, extensoes_saida, desbloquear) = {
                let mut e = estado.lock().unwrap();
                (
                    e.encerrar.swap(false, Ordering::Relaxed),
                    e.decisao.take(),
                    std::mem::take(&mut e.chat_saida),
                    std::mem::take(&mut e.extensoes_saida),
                    std::mem::take(&mut e.desbloquear),
                )
            };
            if desbloquear {
                pending.push_back(vec![8]);
            }
            if stop {
                pending.push_back(vec![1]);
            }
            if let Some((id, yes)) = decision {
                let mut request = vec![2];
                request.extend_from_slice(&id.to_le_bytes());
                request.push(yes as u8);
                pending.push_back(request);
            }
            for text in mensagens {
                let bytes = text.as_bytes();
                if bytes.is_empty() || bytes.len() > crate::social::MAX_CHAT {
                    continue;
                }
                let mut request = vec![4];
                request.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
                request.extend_from_slice(bytes);
                pending.push_back(request);
            }
            let mut pacotes_validos = Vec::new();
            for p in extensoes_saida {
                if !p.is_empty() && p.len() <= 1024 && crate::social::eh_extensao(&p) {
                    pacotes_validos.push(p);
                }
            }
            for lote in pacotes_validos.chunks(7) {
                let mut request = vec![7, lote.len() as u8];
                for p in lote {
                    request.extend_from_slice(&(p.len() as u16).to_le_bytes());
                    request.extend_from_slice(p);
                }
                pending.push_back(request);
            }
            let request = pending.front().map(Vec::as_slice).unwrap_or(&[0]);
            let mut response = [0u8; 8192];
            let n = unsafe {
                silli_pipe_query(
                    request.as_ptr(),
                    request.len() as u32,
                    response.as_mut_ptr(),
                    response.len() as u32,
                )
            };
            if let Some(fresh) = decode(&response[..n as usize]) {
                missed = 0;
                pending.pop_front();
                if !fresh.extensoes.is_empty() {
                    pending.push_back(vec![6, fresh.extensoes.len().min(7) as u8]);
                }
                let mut e = estado.lock().unwrap();
                e.codigo = fresh.codigo;
                e.senha_configurada = fresh.senha_configurada;
                e.situacao = fresh.situacao;
                e.audio_status = fresh.audio_status;
                e.anfitriao_ativo = fresh.anfitriao_ativo;
                e.em_sessao = fresh.em_sessao;
                e.pedido = fresh.pedido;
                e.chat = fresh.chat;
                e.ultima_falha = fresh.ultima_falha;
                if let (Ok(mut local), Ok(novas)) = (e.falhas.lock(), fresh.falhas.lock()) {
                    *local = novas.clone();
                }
                // Do not replace packets that the UI has not consumed yet. IPC snapshots may
                // repeat a packet until op 6 reaches the service; dedupe that small overlap.
                for p in fresh.extensoes {
                    if e.extensoes.len() < 64 && !e.extensoes.contains(&p) {
                        e.extensoes.push_back(p);
                    }
                }
            } else {
                missed += 1;
                if missed > 10 {
                    estado.lock().unwrap().situacao = "aguardando o serviço do silli…".into();
                }
            }
            let ativo = estado
                .lock()
                .map(|e| e.em_sessao.is_some())
                .unwrap_or(false);
            std::thread::sleep(Duration::from_millis(if ativo { 8 } else { 150 }));
        }
    });
}
pub fn consulta() -> Option<EstadoAnfitriao> {
    let mut response = [0u8; 8192];
    let request = [0];
    let n = unsafe {
        silli_pipe_query(
            request.as_ptr(),
            1,
            response.as_mut_ptr(),
            response.len() as u32,
        )
    };
    decode(&response[..n as usize])
}

/// Configura ou remove a senha de acesso sem devolvê-la pelo pipe. Vazio significa
/// exigir aceite explícito na janela do anfitrião para cada conexão.
pub fn define_senha(senha: &str) -> io::Result<()> {
    if senha.len() > 128 || (!senha.is_empty() && senha.trim().is_empty()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a senha deve ter até 128 bytes e não pode conter só espaços",
        ));
    }
    let mut pedido = vec![3];
    pedido.extend_from_slice(&(senha.len() as u16).to_le_bytes());
    pedido.extend_from_slice(senha.as_bytes());
    for _ in 0..30 {
        let mut resposta = [0u8; 8192];
        let n = unsafe {
            silli_pipe_query(
                pedido.as_ptr(),
                pedido.len() as u32,
                resposta.as_mut_ptr(),
                resposta.len() as u32,
            )
        } as usize;
        if n > 0 {
            if let Some(estado) = decode(&resposta[..n]) {
                if estado.senha_configurada == !senha.is_empty() {
                    return Ok(());
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "o serviço não confirmou a alteração da senha",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ipc_leva_senhas_erradas_e_desbloqueia_pelo_servico() {
        let mut e = EstadoAnfitriao {
            codigo: 123456789,
            senha: "segredo-que-nao-sai".into(),
            senha_configurada: true,
            ultima_falha: "fulano @ NOTE".into(),
            ..Default::default()
        };
        e.falhas
            .lock()
            .unwrap()
            .extend(std::iter::repeat_n(std::time::Instant::now(), 5));
        let foto = snapshot(&e);
        assert!(!foto.windows(19).any(|j| j == b"segredo-que-nao-sai"));
        let lido = decode(&foto).unwrap();
        assert_eq!(anfitriao::tentativas_recentes(&lido.falhas), 5);
        assert_eq!(lido.ultima_falha, "fulano @ NOTE");
        // a janela pede pra desbloquear (op 8): o agente zera e a resposta já mostra zero
        let resposta = handle(&[8], &mut e).unwrap();
        assert_eq!(anfitriao::tentativas_recentes(&e.falhas), 0);
        let lido = decode(&resposta).unwrap();
        assert_eq!(anfitriao::tentativas_recentes(&lido.falhas), 0);
        assert!(lido.ultima_falha.is_empty());
        // nome com controle vindo pelo pipe é recusado
        let mut torto = foto.clone();
        let fim = torto.len() - 1;
        torto[fim] = 10;
        assert!(decode(&torto).is_none());
    }

    #[test]
    fn ipc_valida_comandos_e_preserva_pedido_sem_aceite_automatico() {
        let mut e = EstadoAnfitriao {
            codigo: 123456789,
            senha: "teste".into(),
            senha_configurada: true,
            situacao: "pronto".into(),
            anfitriao_ativo: true,
            pedido: Some(PedidoAceite {
                id: 42,
                de: "127.0.0.1:456".parse().unwrap(),
                nome: "ação".into(),
            }),
            ..Default::default()
        };
        let resposta = handle(&[0], &mut e).unwrap();
        assert!(!resposta.windows(b"teste".len()).any(|w| w == b"teste"));
        let decoded = decode(&resposta).unwrap();
        assert_eq!(decoded.pedido.unwrap().nome, "ação");
        assert!(decoded.anfitriao_ativo);
        assert!(decoded.senha_configurada);
        assert!(decoded.senha.is_empty());
        assert!(e.decisao.is_none());
        let mut wrong = vec![2];
        wrong.extend_from_slice(&43u64.to_le_bytes());
        wrong.push(1);
        handle(&wrong, &mut e).unwrap();
        assert!(e.decisao.is_none());
        wrong[1..9].copy_from_slice(&42u64.to_le_bytes());
        handle(&wrong, &mut e).unwrap();
        assert_eq!(e.decisao, Some((42, true)));
        assert!(handle(&[2, 1], &mut e).is_none());
        assert!(decode(b"SIP2").is_none());
        assert!(handle(&[3], &mut e).is_none());
        e.em_sessao = Some(("127.0.0.1:999".parse().unwrap(), "PC remoto".into()));
        let texto = "olá do app".as_bytes();
        let mut chat = vec![4];
        chat.extend_from_slice(&(texto.len() as u16).to_le_bytes());
        chat.extend_from_slice(texto);
        let resposta = handle(&chat, &mut e).unwrap();
        assert_eq!(e.chat_saida.pop_front().as_deref(), Some("olá do app"));
        assert_eq!(
            decode(&resposta).unwrap().chat.back().unwrap().texto,
            "olá do app"
        );
        assert!(handle(&[4, 3, 0, b'a'], &mut e).is_none());
        handle(&[1], &mut e).unwrap();
        assert!(e.encerrar.load(Ordering::Relaxed));
    }

    #[test]
    fn ipc_sip6_entrega_areas_de_transferencia_e_lotes_saida() {
        let mut e = EstadoAnfitriao {
            em_sessao: Some(("127.0.0.1:456".parse().unwrap(), "remoto".into())),
            ..Default::default()
        };
        let p = crate::social::clipboard_configuracao(true);
        let mut lote = vec![7, 2];
        for _ in 0..2 {
            lote.extend_from_slice(&(p.len() as u16).to_le_bytes());
            lote.extend_from_slice(&p);
        }
        let resposta = handle(&lote, &mut e).unwrap();
        assert_eq!(e.extensoes_saida.len(), 2);
        let recebida = e.extensoes_saida.front().unwrap().clone();
        e.extensoes.push_back(recebida.clone());
        let snapshot = decode(&handle(&[0], &mut e).unwrap()).unwrap();
        assert_eq!(snapshot.extensoes.front(), Some(&recebida));
        assert!(handle(&[6, 1], &mut e).is_some());
        assert!(decode(&resposta).is_some());
        assert!(e.extensoes.is_empty());
    }
}
