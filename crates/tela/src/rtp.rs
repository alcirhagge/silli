//! Desempacota quadros H.264/H.265 em RTP de volta em quadros Annex B.
//! H.264 = RFC 6184 (único, STAP-A, FU-A) · HEVC = RFC 7798 (único, AP, FU).
//! O bit "marcador" do RTP diz que aquele pacote fecha o quadro: entregamos na hora, sem esperar o próximo.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264 = 1,
    Hevc = 2,
}

impl Codec {
    pub fn de(v: u8) -> Option<Self> {
        match v {
            1 => Some(Codec::H264),
            2 => Some(Codec::Hevc),
            _ => None,
        }
    }
    pub fn rotulo(self) -> &'static str {
        match self {
            Codec::H264 => "H.264",
            Codec::Hevc => "H.265/HEVC",
        }
    }

    pub fn formato_ffmpeg(self) -> &'static str {
        match self {
            Codec::H264 => "h264",
            Codec::Hevc => "hevc",
        }
    }
}

#[cfg(test)]
pub struct Rtp<'a> {
    pub marcador: bool,
    pub seq: u16,
    pub carga: &'a [u8],
}

#[cfg(test)]
pub fn le_rtp(b: &[u8]) -> Option<Rtp<'_>> {
    if b.len() < 12 || b[0] >> 6 != 2 {
        return None;
    }
    let cc = (b[0] & 0x0F) as usize;
    let mut ini = 12 + cc * 4;
    if b[0] & 0x10 != 0 {
        if b.len() < ini + 4 {
            return None;
        }
        let palavras = u16::from_be_bytes([b[ini + 2], b[ini + 3]]) as usize;
        ini += 4 + palavras * 4;
    }
    let mut fim = b.len();
    if b[0] & 0x20 != 0 {
        fim = fim.checked_sub(*b.last()? as usize)?;
    }
    if ini > fim {
        return None;
    }
    Some(Rtp {
        marcador: b[1] & 0x80 != 0,
        seq: u16::from_be_bytes([b[2], b[3]]),
        carga: &b[ini..fim],
    })
}

#[cfg(test)]
const INICIO: [u8; 4] = [0, 0, 0, 1];

#[cfg(test)]
pub struct Desempacotador {
    codec: Codec,
    quadro: Vec<u8>,
    chave: bool,
    ultimo_seq: Option<u16>,
    /// Pacotes RTP que faltaram no quadro que está sendo remontado.
    pub buracos: u64,
}

#[cfg(test)]
impl Desempacotador {
    pub fn new(codec: Codec) -> Self {
        Self {
            codec,
            quadro: Vec::with_capacity(1 << 20),
            chave: false,
            ultimo_seq: None,
            buracos: 0,
        }
    }

    fn nal(&mut self, nal: &[u8]) {
        if nal.is_empty() {
            return;
        }
        self.marca_chave(nal[0], nal.get(1).copied().unwrap_or(0));
        self.quadro.extend_from_slice(&INICIO);
        self.quadro.extend_from_slice(nal);
    }

    fn marca_chave(&mut self, b0: u8, _b1: u8) {
        match self.codec {
            Codec::H264 => {
                if b0 & 0x1F == 5 {
                    self.chave = true;
                }
            }
            Codec::Hevc => {
                if (16..=21).contains(&((b0 >> 1) & 0x3F)) {
                    self.chave = true;
                }
            }
        }
    }

    /// Recebe um pacote RTP cru. Devolve (quadro Annex B, é quadro-chave) quando o quadro fecha.
    pub fn empurra(&mut self, pacote: &[u8]) -> Option<(Vec<u8>, bool)> {
        let r = le_rtp(pacote)?;
        if let Some(u) = self.ultimo_seq {
            let pulo = r.seq.wrapping_sub(u);
            if pulo != 1 {
                self.buracos += pulo.wrapping_sub(1) as u64;
            }
        }
        self.ultimo_seq = Some(r.seq);
        let p = r.carga;
        match self.codec {
            Codec::H264 if !p.is_empty() => match p[0] & 0x1F {
                24 => self.agregado(&p[1..]),
                28 if p.len() > 2 => {
                    let fu = p[1];
                    if fu & 0x80 != 0 {
                        let cab = (p[0] & 0xE0) | (fu & 0x1F);
                        self.marca_chave(cab, 0);
                        self.quadro.extend_from_slice(&INICIO);
                        self.quadro.push(cab);
                    }
                    self.quadro.extend_from_slice(&p[2..]);
                }
                _ => self.nal(p),
            },
            Codec::Hevc if p.len() >= 2 => match (p[0] >> 1) & 0x3F {
                48 => self.agregado(&p[2..]),
                49 if p.len() > 3 => {
                    let fu = p[2];
                    if fu & 0x80 != 0 {
                        let b0 = (p[0] & 0x81) | ((fu & 0x3F) << 1);
                        self.marca_chave(b0, p[1]);
                        self.quadro.extend_from_slice(&INICIO);
                        self.quadro.push(b0);
                        self.quadro.push(p[1]);
                    }
                    self.quadro.extend_from_slice(&p[3..]);
                }
                _ => self.nal(p),
            },
            _ => {}
        }
        if r.marcador && !self.quadro.is_empty() {
            let q = std::mem::replace(&mut self.quadro, Vec::with_capacity(1 << 20));
            let chave = std::mem::replace(&mut self.chave, false);
            return Some((q, chave));
        }
        None
    }

    /// Pacote agregado (STAP-A / AP): vários NALs, cada um com 2 bytes de tamanho na frente.
    fn agregado(&mut self, mut b: &[u8]) {
        while b.len() >= 2 {
            let n = u16::from_be_bytes([b[0], b[1]]) as usize;
            if b.len() < 2 + n {
                break;
            }
            let nal = b[2..2 + n].to_vec();
            self.nal(&nal);
            b = &b[2 + n..];
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn rtp(seq: u16, marcador: bool, carga: &[u8]) -> Vec<u8> {
        let mut v = vec![0x80, if marcador { 0x80 | 96 } else { 96 }];
        v.extend_from_slice(&seq.to_be_bytes());
        v.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 2]);
        v.extend_from_slice(carga);
        v
    }

    #[test]
    fn hevc_fu_reconstroi_o_nal() {
        // NAL IDR_W_RADL (tipo 19): cabeçalho 0x26 0x01, corpo AA BB CC DD
        let mut d = Desempacotador::new(Codec::Hevc);
        let fu_tipo = 49u8 << 1;
        assert!(d
            .empurra(&rtp(1, false, &[fu_tipo, 0x01, 0x80 | 19, 0xAA, 0xBB]))
            .is_none());
        let (q, chave) = d
            .empurra(&rtp(2, true, &[fu_tipo, 0x01, 0x40 | 19, 0xCC, 0xDD]))
            .unwrap();
        assert_eq!(q, vec![0, 0, 0, 1, 0x26, 0x01, 0xAA, 0xBB, 0xCC, 0xDD]);
        assert!(chave);
        assert_eq!(d.buracos, 0);
    }

    #[test]
    fn hevc_ap_e_nal_unico() {
        let mut d = Desempacotador::new(Codec::Hevc);
        // AP com VPS (tipo 32 → 0x40 0x01) e SPS (33 → 0x42 0x01)
        let mut ap = vec![48 << 1, 0x01];
        ap.extend_from_slice(&[0, 3, 0x40, 0x01, 0x11]);
        ap.extend_from_slice(&[0, 3, 0x42, 0x01, 0x22]);
        assert!(d.empurra(&rtp(10, false, &ap)).is_none());
        // fatia comum (TRAIL_R tipo 1 → 0x02 0x01)
        let (q, chave) = d.empurra(&rtp(11, true, &[0x02, 0x01, 0x33])).unwrap();
        assert_eq!(
            q,
            vec![
                0, 0, 0, 1, 0x40, 0x01, 0x11, 0, 0, 0, 1, 0x42, 0x01, 0x22, 0, 0, 0, 1, 0x02, 0x01,
                0x33
            ]
        );
        assert!(!chave);
    }

    #[test]
    fn h264_fu_a_e_buraco_de_sequencia() {
        let mut d = Desempacotador::new(Codec::H264);
        // IDR (tipo 5, nri 3 → 0x65) fatiado em FU-A
        assert!(d
            .empurra(&rtp(100, false, &[0x7C, 0x80 | 5, 1, 2]))
            .is_none());
        let (q, chave) = d.empurra(&rtp(102, true, &[0x7C, 0x40 | 5, 3])).unwrap();
        assert_eq!(q, vec![0, 0, 0, 1, 0x65, 1, 2, 3]);
        assert!(chave);
        assert_eq!(d.buracos, 1);
    }
}
