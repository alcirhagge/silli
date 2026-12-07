//! Ponte JNI. Só existe uma sessão por vez; cada uma tem um número, e chamada com número antigo
//! (ex.: tela que está fechando) não mexe na sessão nova.

use crate::entrada::{Ev, CMD_CTRL_ALT_DEL, CMD_MONITOR, CMD_QUALIDADE};
use crate::motor::{Motor, Pedido};
use crate::redes::SubRedes;
use jni::objects::{JByteBuffer, JClass, JIntArray, JShortArray, JString};
use jni::sys::{jboolean, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use std::sync::{Arc, Mutex};
use std::time::Duration;

static ATUAL: Mutex<(i64, Option<Arc<Motor>>)> = Mutex::new((0, None));

fn motor(id: jlong) -> Option<Arc<Motor>> {
    let a = ATUAL.lock().unwrap_or_else(|e| e.into_inner());
    (a.0 == id).then(|| a.1.clone()).flatten()
}

fn texto(env: &mut JNIEnv, s: &JString) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(s).map(Into::into).unwrap_or_default()
}

/// Devolve o número da sessão, ou 0 se não deu para abrir o socket.
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_conecta(
    mut env: JNIEnv,
    _c: JClass,
    codigo: jint,
    senha: JString,
    nome: JString,
    pontos: JString,
    redes: JString,
) -> jlong {
    let pedido = Pedido {
        codigo: codigo as u32,
        senha: texto(&mut env, &senha),
        nome: texto(&mut env, &nome),
        pontos: texto(&mut env, &pontos)
            .split(',')
            .map(|s| s.trim().to_owned())
            .collect(),
        redes: SubRedes::le(&texto(&mut env, &redes)),
    };
    let Ok(novo) = Motor::conecta(pedido) else {
        return 0;
    };
    let mut a = ATUAL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(velho) = a.1.take() {
        velho.encerra();
    }
    a.0 += 1;
    a.1 = Some(Arc::new(novo));
    a.0
}

#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_encerra(
    _e: JNIEnv,
    _c: JClass,
    id: jlong,
) {
    if let Some(m) = motor(id) {
        m.encerra();
    }
}

#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_recomecaVideo(
    _e: JNIEnv,
    _c: JClass,
    id: jlong,
) {
    if let Some(m) = motor(id) {
        m.recomeca_video();
    }
}

/// Campos separados por U+001F (o texto que vem do PC já chega sem caracteres de controle).
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_estado(
    env: JNIEnv,
    _c: JClass,
    id: jlong,
) -> jstring {
    let s = match motor(id) {
        Some(m) => {
            let e = m.estado();
            [
                (e.fase as u8).to_string(),
                e.aviso,
                e.nome_pc,
                e.caminho,
                e.recado_n.to_string(),
                e.recado,
                e.qps.to_string(),
                format!("{:.1}", e.mbps),
                format!("{:.0}", e.atraso_ms),
                e.perdidos.to_string(),
                e.qualidade.map_or("-1".into(), |q| q.to_string()),
                (e.motivo as u8).to_string(),
                e.som,
                e.texto,
                e.som_tocados.to_string(),
                e.som_preenchidos.to_string(),
                e.controle.to_string(),
                e.controle_erro,
            ]
            .join("\u{1f}")
        }
        None => String::new(),
    };
    env.new_string(s)
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

/// Tamanho do quadro copiado para `buf`; 0 = nada ainda; -1 = a sessão acabou.
/// `meta` = [codec, quadro-chave, largura, altura, monitor, monitores].
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_quadro(
    env: JNIEnv,
    _c: JClass,
    id: jlong,
    buf: JByteBuffer,
    meta: JIntArray,
    espera_ms: jint,
) -> jint {
    let Some(m) = motor(id) else { return -1 };
    let q = match m.quadro(Duration::from_millis(espera_ms.clamp(0, 1000) as u64)) {
        Ok(Some(q)) => q,
        Ok(None) => return 0,
        Err(()) => return -1,
    };
    let (Ok(destino), Ok(cap)) = (
        env.get_direct_buffer_address(&buf),
        env.get_direct_buffer_capacity(&buf),
    ) else {
        return -1;
    };
    if q.dados.is_empty() || q.dados.len() > cap {
        m.recomeca_video();
        return 0;
    }
    let c = &q.cab;
    let valores = [
        c.codec as i32,
        c.chave as i32,
        c.largura as i32,
        c.altura as i32,
        c.monitor as i32,
        c.monitores as i32,
    ];
    if env.set_int_array_region(&meta, 0, &valores).is_err() {
        return -1;
    }
    // SAFETY: buffer direto vivo durante a chamada, com `cap` bytes conferidos acima.
    unsafe { std::ptr::copy_nonoverlapping(q.dados.as_ptr(), destino, q.dados.len()) };
    q.dados.len() as jint
}

/// Tipos: 1 mover(x,y) · 2 botão(n,desce) · 3 roda(dy,dx) · 4 tecla(scan|0x100 estendida,desce)
/// · 5 texto(utf16,desce) · 6 monitor(n) · 7 Ctrl+Alt+Del · 8 qualidade(n).
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_evento(
    _e: JNIEnv,
    _c: JClass,
    id: jlong,
    tipo: jint,
    a: jint,
    b: jint,
) {
    let u = |v: jint| v.clamp(0, u16::MAX as jint) as u16;
    let i = |v: jint| v.clamp(i16::MIN as jint, i16::MAX as jint) as i16;
    let ev = match tipo {
        1 => Ev::Move { x: u(a), y: u(b) },
        2 if (0..=2).contains(&a) => Ev::Botao {
            botao: a as u8,
            desce: b != 0,
        },
        3 => Ev::Roda { dy: i(a), dx: i(b) },
        4 => Ev::Tecla {
            scan: u(a) & 0xFF,
            estendida: a & 0x100 != 0,
            desce: b != 0,
        },
        5 => Ev::Texto {
            utf16: u(a),
            desce: b != 0,
        },
        6 => Ev::Controle {
            cmd: CMD_MONITOR,
            arg: u(a),
        },
        7 => Ev::Controle {
            cmd: CMD_CTRL_ALT_DEL,
            arg: 0,
        },
        8 => Ev::Controle {
            cmd: CMD_QUALIDADE,
            arg: u(a),
        },
        _ => return,
    };
    if let Some(m) = motor(id) {
        m.entrada(ev);
    }
}

/// Liga ou desliga o som do PC.
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_ouvir(
    _e: JNIEnv,
    _c: JClass,
    id: jlong,
    sim: jboolean,
) {
    if let Some(m) = motor(id) {
        m.ouvir(sim != JNI_FALSE);
    }
}

/// Modo gamer: pede (ou tira) o controle de Xbox no PC.
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_controle(
    _e: JNIEnv,
    _c: JClass,
    id: jlong,
    liga: jboolean,
) {
    if let Some(m) = motor(id) {
        m.controle(liga != JNI_FALSE);
    }
}

/// Estado do controle: botões do XInput, gatilhos 0–15 (esquerdo no nibble baixo) e eixos ±127.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_manete(
    _e: JNIEnv,
    _c: JClass,
    id: jlong,
    botoes: jint,
    gatilhos: jint,
    lx: jint,
    ly: jint,
    rx: jint,
    ry: jint,
) {
    let eixo = |v: jint| v.clamp(-127, 127) as i8;
    if let Some(m) = motor(id) {
        m.manete(
            botoes as u16,
            gatilhos.clamp(0, 255) as u8,
            [eixo(lx), eixo(ly), eixo(rx), eixo(ry)],
        );
    }
}

/// Copia 10 ms de som (960 amostras i16, estéreo intercalado, 48 kHz) para `saida`.
/// false = nada agora (o app toca silêncio).
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_som(
    env: JNIEnv,
    _c: JClass,
    id: jlong,
    saida: JShortArray,
) -> jboolean {
    let Some(m) = motor(id) else {
        return JNI_FALSE;
    };
    let mut buf = [0i16; crate::som::AMOSTRAS];
    if !m.som(&mut buf) {
        return JNI_FALSE;
    }
    match env.get_array_length(&saida) {
        Ok(n) if n as usize >= buf.len() => {}
        _ => return JNI_FALSE,
    }
    if env.set_short_array_region(&saida, 0, &buf).is_err() {
        return JNI_FALSE;
    }
    JNI_TRUE
}

/// Liga ou desliga o texto copiado (só passa quando o PC também permite).
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_texto(
    _e: JNIEnv,
    _c: JClass,
    id: jlong,
    sim: jboolean,
) {
    if let Some(m) = motor(id) {
        m.texto(sim != JNI_FALSE);
    }
}

/// O app viu a área de transferência do celular mudar.
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_copiou(
    mut env: JNIEnv,
    _c: JClass,
    id: jlong,
    t: JString,
) {
    let t = texto(&mut env, &t);
    if let Some(m) = motor(id) {
        m.copiou(t);
    }
}

/// Texto que veio do PC (uma vez); null = nada novo.
#[no_mangle]
pub extern "system" fn Java_cloud_darkrevove_silli_Nativo_textoRecebido(
    env: JNIEnv,
    _c: JClass,
    id: jlong,
) -> jstring {
    match motor(id).and_then(|m| m.texto_recebido()) {
        Some(s) => env
            .new_string(s)
            .map_or(std::ptr::null_mut(), |s| s.into_raw()),
        None => std::ptr::null_mut(),
    }
}
