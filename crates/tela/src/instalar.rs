//! `silli instalar` (PowerShell como Administrador):
//!   1. copia silli.exe + ffmpeg.exe + DLLs pra C:\Program Files\Silli
//!   2. tarefa agendada "Silli": abre no logon, com privilégio alto (sem UAC) — assim o Silli consegue
//!      controlar janelas de administrador
//!   3. regra de firewall pro silli.exe (receber conexão quando este PC é quem vê)
//!   4. atalho no Menu Iniciar
//!   5. mostra o código e a senha e abre o Silli
//! `silli desinstalar` desfaz tudo (a configuração em %APPDATA%\Silli fica).

use crate::config::Config;
use crate::util::acha_arquivo;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

const ARQUIVOS: &[&str] = &["ffmpeg.exe", "avcodec-62.dll", "avutil-60.dll", "swresample-6.dll", "swscale-9.dll"];

fn destino() -> PathBuf {
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    pf.join("Silli")
}

fn roda(exe: &str, args: &[&str]) -> io::Result<String> {
    let s = Command::new(exe).args(args).output()?;
    let txt = String::from_utf8_lossy(&s.stdout).to_string() + &String::from_utf8_lossy(&s.stderr);
    if !s.status.success() {
        return Err(io::Error::other(format!("{exe} {}: {}", args.join(" "), txt.trim())));
    }
    Ok(txt)
}

fn eh_admin() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

fn atalho(lnk: &Path, alvo: &Path) -> io::Result<()> {
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath='{}'; $s.WorkingDirectory='{}'; $s.Description='Silli - acesso remoto'; $s.Save()",
        lnk.display(),
        alvo.display(),
        alvo.parent().unwrap().display()
    );
    roda("powershell", &["-NoProfile", "-NonInteractive", "-Command", &ps]).map(|_| ())
}

fn menu_iniciar() -> PathBuf {
    let pd = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    pd.join(r"Microsoft\Windows\Start Menu\Programs\Silli.lnk")
}

pub fn instalar() -> io::Result<()> {
    if !eh_admin() {
        return Err(io::Error::other("rode como Administrador (PowerShell → botão direito → Executar como administrador)"));
    }
    let dest = destino();
    let exe_atual = std::env::current_exe()?;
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
        std::fs::copy(&exe_atual, &alvo_exe).map_err(|e| io::Error::new(e.kind(), format!("copiando silli.exe: {e}")))?;
    }
    for a in ARQUIVOS {
        let origem = acha_arquivo(a).ok_or_else(|| io::Error::other(format!("não achei {a} ao lado do silli.exe")))?;
        let d = dest.join(a);
        if origem != d {
            std::fs::copy(&origem, &d).map_err(|e| io::Error::new(e.kind(), format!("copiando {a}: {e}")))?;
        }
    }
    println!("  arquivos copiados");

    let usuario = format!("{}\\{}", std::env::var("USERDOMAIN").unwrap_or_default(), std::env::var("USERNAME").unwrap_or_default());
    let tr = format!("\"{}\"", alvo_exe.display());
    roda("schtasks", &["/Create", "/TN", "Silli", "/TR", &tr, "/SC", "ONLOGON", "/RL", "HIGHEST", "/RU", &usuario, "/IT", "/F"])?;
    println!("  abre sozinho no logon de {usuario}, com privilégio de administrador");

    let _ = roda("netsh", &["advfirewall", "firewall", "delete", "rule", "name=Silli"]);
    roda("netsh", &["advfirewall", "firewall", "add", "rule", "name=Silli", "dir=in", "action=allow", &format!("program={}", alvo_exe.display()), "enable=yes"])?;
    println!("  regra de firewall criada");

    match atalho(&menu_iniciar(), &alvo_exe) {
        Ok(()) => println!("  atalho no Menu Iniciar"),
        Err(e) => println!("  (sem atalho no Menu Iniciar: {e})"),
    }

    let cfg = Config::carrega_ou_cria()?;
    println!("\n  ┌──────────────────────────────────────────┐");
    println!("  │  Código deste PC:  {:<22}│", silli_ponto::formata_codigo(cfg.codigo));
    println!("  │  Senha de acesso:  {:<22}│", cfg.senha);
    println!("  └──────────────────────────────────────────┘");
    println!("  (os dois também aparecem na janela do Silli)\n");

    roda("schtasks", &["/Run", "/TN", "Silli"])?;
    println!("Pronto: o Silli está aberto e vai abrir sozinho a cada logon.");
    Ok(())
}

pub fn desinstalar() -> io::Result<()> {
    if !eh_admin() {
        return Err(io::Error::other("rode como Administrador"));
    }
    let dest = destino();
    let _ = roda("schtasks", &["/End", "/TN", "Silli"]);
    let _ = roda("schtasks", &["/Delete", "/TN", "Silli", "/F"]);
    let _ = roda("netsh", &["advfirewall", "firewall", "delete", "rule", "name=Silli"]);
    let _ = std::fs::remove_file(menu_iniciar());
    let alvo = dest.join("silli.exe");
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("Get-Process silli -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{}' }} | Stop-Process -Force", alvo.display())])
        .output();
    std::thread::sleep(std::time::Duration::from_millis(800));
    match std::fs::remove_dir_all(&dest) {
        Ok(()) => println!("Silli removido de {}", dest.display()),
        Err(e) => println!("Tarefa, firewall e atalho removidos; a pasta {} ficou ({e}) — apague à mão.", dest.display()),
    }
    println!("(o código e a senha continuam em %APPDATA%\\Silli, se reinstalar volta o mesmo código)");
    Ok(())
}
