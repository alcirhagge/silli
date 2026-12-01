//! `silli instalar` (PowerShell como Administrador):
//!   1. copia silli.exe + DLLs pra C:\Program Files\Silli
//!   2. tarefa agendada "Silli": abre no logon, com privilégio alto (sem UAC) — assim o Silli consegue
//!      controlar janelas de administrador
//!   3. regra de firewall pro silli.exe (receber conexão quando este PC é quem vê)
//!   4. atalho no Menu Iniciar
//!   5. mostra o código e a senha e abre o Silli
//! `silli desinstalar` desfaz tudo (a configuração em %APPDATA%\Silli fica).

use crate::config::Config;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const ARQUIVOS: &[&str] = &["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"];

fn destino() -> PathBuf {
    let pf = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    pf.join("Silli")
}

fn roda(exe: &str, args: &[&str]) -> io::Result<String> {
    let s = Command::new(exe).args(args).output()?;
    let txt = String::from_utf8_lossy(&s.stdout).to_string() + &String::from_utf8_lossy(&s.stderr);
    if !s.status.success() {
        return Err(io::Error::other(format!(
            "{exe} {}: {}",
            args.join(" "),
            txt.trim()
        )));
    }
    Ok(txt)
}

fn eh_admin() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

pub fn configura_firewall(alvo: Option<&str>) -> io::Result<()> {
    if !eh_admin() {
        return Err(io::Error::other(
            "execute como Administrador para liberar o Silli no Firewall",
        ));
    }
    let alvo = match alvo {
        Some(caminho) => PathBuf::from(caminho),
        None => std::env::current_exe()?,
    };
    let resultado = crate::firewall::libera_programa(&alvo).map_err(io::Error::other);
    if let Some(temp) = std::env::var_os("TEMP").map(PathBuf::from) {
        let texto = match &resultado {
            Ok(()) => format!("Regra do Firewall confirmada para {}\r\n", alvo.display()),
            Err(e) => format!("{e}\r\n"),
        };
        let _ = std::fs::write(temp.join("Silli-firewall-repair.txt"), texto);
    }
    resultado
}

pub fn remove_firewall() -> io::Result<()> {
    crate::firewall::remove_regra().map_err(io::Error::other)
}

fn atalho(lnk: &Path, alvo: &Path) -> io::Result<()> {
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath='{}'; $s.WorkingDirectory='{}'; $s.Description='Silli - acesso remoto'; $s.Save()",
        lnk.display(),
        alvo.display(),
        alvo.parent().unwrap().display()
    );
    roda(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", &ps],
    )
    .map(|_| ())
}

fn menu_iniciar() -> PathBuf {
    let pd = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    pd.join(r"Microsoft\Windows\Start Menu\Programs\Silli.lnk")
}

fn instalar_inner() -> io::Result<Option<String>> {
    if !eh_admin() {
        return Err(io::Error::other(
            "rode como Administrador (PowerShell → botão direito → Executar como administrador)",
        ));
    }
    let dest = destino();
    let exe_atual = std::env::current_exe()?;
    crate::servico::para(false)?;
    println!("Instalando o Silli em {}", dest.display());

    // Se já está instalado e rodando, para antes de copiar por cima.
    let _ = roda("schtasks", &["/End", "/TN", "Silli"]);
    let alvo_exe = dest.join("silli.exe");
    if exe_atual != alvo_exe {
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &format!("Get-Process silli -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{}' }} | Stop-Process -Force", alvo_exe.display())])
            .output();
        std::thread::sleep(std::time::Duration::from_millis(800));
    }

    std::fs::create_dir_all(&dest)?;
    if exe_atual != alvo_exe {
        std::fs::copy(&exe_atual, &alvo_exe)
            .map_err(|e| io::Error::new(e.kind(), format!("copiando silli.exe: {e}")))?;
    }
    for a in ARQUIVOS {
        let origem = exe_atual.parent().unwrap_or_else(|| Path::new(".")).join(a);
        if !origem.exists() {
            return Err(io::Error::other(format!(
                "não achei {a} ao lado do silli.exe"
            )));
        }
        let d = dest.join(a);
        if origem != d {
            std::fs::copy(&origem, &d)
                .map_err(|e| io::Error::new(e.kind(), format!("copiando {a}: {e}")))?;
        }
    }
    println!("  arquivos copiados");
    let mut avisos = Vec::new();
    if let Some(aviso) = crate::servico::instala()? {
        eprintln!("  aviso: {aviso}");
        avisos.push(aviso);
    } else {
        println!("  serviço do Silli instalado; agente ativo e respondendo pelo canal local");
    }

    let tr = format!("\"{}\"", alvo_exe.display());
    // Sem /RU, o Agendador usa a identidade autenticada que executou esta instalação.
    // Montar DOMAIN\\USERNAME manualmente quebra em contas Microsoft/AzureAD e em mudanças de domínio.
    roda(
        "schtasks",
        &[
            "/Create", "/TN", "Silli", "/TR", &tr, "/SC", "ONLOGON", "/RL", "HIGHEST", "/IT", "/F",
        ],
    )?;
    println!("  abre sozinho no logon do usuário atual, com privilégio de administrador");

    match crate::firewall::libera_programa(&alvo_exe) {
        Ok(()) => {
            println!("  regra de firewall criada");
        }
        Err(e) => {
            eprintln!("  aviso: a instalação seguirá sem a regra do Firewall: {e}");
            avisos.push(format!("A regra do Firewall não foi criada: {e}"));
        }
    };

    match atalho(&menu_iniciar(), &alvo_exe) {
        Ok(()) => println!("  atalho no Menu Iniciar"),
        Err(e) => println!("  (sem atalho no Menu Iniciar: {e})"),
    }

    let cfg = Config::carrega_ou_cria()?;
    println!("\n  ┌──────────────────────────────────────────┐");
    println!(
        "  │  Código deste PC:  {:<22}│",
        silli_ponto::formata_codigo(cfg.codigo)
    );
    println!("  │  A senha aparece na janela do Silli.     │");
    println!("  └──────────────────────────────────────────┘");
    println!("  (os dois também aparecem na janela do Silli)\n");

    roda("schtasks", &["/Run", "/TN", "Silli"])?;
    println!("Pronto: o Silli está aberto e vai abrir sozinho a cada logon.");
    Ok((!avisos.is_empty()).then(|| avisos.join("\r\n")))
}

pub fn instalar() -> io::Result<()> {
    let resultado = instalar_inner();
    let Some(temp) = std::env::var_os("TEMP").map(PathBuf::from) else {
        return resultado.map(|_| ());
    };
    let log_erro = temp.join("Silli-install-error.txt");
    let log_aviso = temp.join("Silli-install-warning.txt");
    match resultado {
        Ok(aviso) => {
            let _ = std::fs::remove_file(&log_erro);
            if let Some(aviso) = aviso {
                let _ = std::fs::write(&log_aviso, aviso);
            } else {
                let _ = std::fs::remove_file(&log_aviso);
            }
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&log_aviso);
            let _ = std::fs::write(&log_erro, format!("{e}\r\n"));
            Err(e)
        }
    }
}

pub fn desinstalar() -> io::Result<()> {
    if !eh_admin() {
        return Err(io::Error::other("rode como Administrador"));
    }
    let dest = destino();
    crate::servico::para(true)?;
    let _ = roda("schtasks", &["/End", "/TN", "Silli"]);
    let _ = roda("schtasks", &["/Delete", "/TN", "Silli", "/F"]);
    let _ = roda(
        "netsh",
        &["advfirewall", "firewall", "delete", "rule", "name=Silli"],
    );
    let _ = remove_firewall();
    let _ = std::fs::remove_file(menu_iniciar());
    let alvo = dest.join("silli.exe");
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("Get-Process silli -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{}' }} | Stop-Process -Force", alvo.display())])
        .output();
    std::thread::sleep(std::time::Duration::from_millis(800));
    match std::fs::remove_dir_all(&dest) {
        Ok(()) => println!("Silli removido de {}", dest.display()),
        Err(e) => println!(
            "Tarefa, firewall e atalho removidos; a pasta {} ficou ({e}) — apague à mão.",
            dest.display()
        ),
    }
    println!(
        "(o código e a senha continuam em %APPDATA%\\Silli, se reinstalar volta o mesmo código)"
    );
    Ok(())
}
