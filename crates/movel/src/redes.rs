//! Sub-redes IPv4 do celular, para procurar o PC primeiro na rede local (mesma regra do PC).
//! No Android quem conhece as interfaces é o app, que manda "192.168.0.10/24,10.0.0.2/16".

use silli_ponto::PORTA_LAN;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};

const MAX_DESTINOS: usize = 8;

#[derive(Clone, Debug, Default)]
pub struct SubRedes(Vec<(u32, u32)>);

impl SubRedes {
    pub fn le(txt: &str) -> Self {
        Self(
            txt.split(',')
                .filter_map(|r| {
                    let (ip, prefixo) = r.trim().split_once('/')?;
                    let ip: Ipv4Addr = ip.parse().ok()?;
                    let prefixo: u32 = prefixo.parse().ok()?;
                    (!ip.is_loopback() && !ip.is_unspecified() && (1..=30).contains(&prefixo))
                        .then(|| (u32::from(ip), u32::MAX << (32 - prefixo)))
                })
                .collect(),
        )
    }

    pub fn broadcasts(&self) -> Vec<SocketAddr> {
        let mut destinos = Vec::new();
        for &(ip, mascara) in &self.0 {
            let d = SocketAddrV4::new(Ipv4Addr::from(ip | !mascara), PORTA_LAN).into();
            if !destinos.contains(&d) && destinos.len() < MAX_DESTINOS {
                destinos.push(d);
            }
        }
        destinos
    }

    pub fn contem_par(&self, endereco: SocketAddr) -> bool {
        let SocketAddr::V4(e) = endereco else {
            return false;
        };
        let ip = u32::from(*e.ip());
        e.port() != 0
            && !self.0.iter().any(|&(local, _)| ip == local)
            && self.0.iter().any(|&(local, m)| {
                let rede = local & m;
                ip > rede && ip < (rede | !m)
            })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_redes_e_ignora_lixo() {
        let r =
            SubRedes::le("192.168.1.2/24, 192.168.1.3/24,127.0.0.1/8,10.0.0.1/32,abc,,1.2.3.4/x");
        assert_eq!(
            r.broadcasts(),
            vec![SocketAddr::from(([192, 168, 1, 255], PORTA_LAN))]
        );
        assert!(r.contem_par(SocketAddr::from(([192, 168, 1, 4], 47801))));
        for ip in [
            [192, 168, 1, 2],
            [192, 168, 1, 0],
            [192, 168, 1, 255],
            [10, 0, 0, 2],
        ] {
            assert!(!r.contem_par(SocketAddr::from((ip, 47801))));
        }
        assert!(SubRedes::le("").broadcasts().is_empty());
    }
}
