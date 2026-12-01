use silli_ponto::PORTA_LAN;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;
use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
use windows::Win32::NetworkManagement::IpHelper::{
    GetIpAddrTable, MIB_IPADDRROW_XP, MIB_IPADDRTABLE, MIB_IPADDR_DISCONNECTED,
};

pub const REPETE: Duration = Duration::from_millis(250);
pub const ESPERA: Duration = Duration::from_millis(850);
pub const ABERTURA: Duration = Duration::from_millis(1600);
const MAX_DESTINOS: usize = 8;

pub struct SubRedes(Vec<(u32, u32)>);

impl SubRedes {
    pub fn locais() -> Self {
        let mut tamanho = 0;
        if unsafe { GetIpAddrTable(None, &mut tamanho, false) } != ERROR_INSUFFICIENT_BUFFER.0
            || tamanho < 4
        {
            return Self(Vec::new());
        }
        // A tabela tem tamanho variável e alinhamento de u32.
        let mut memoria = vec![0u32; (tamanho as usize).div_ceil(4)];
        let tabela = memoria.as_mut_ptr().cast::<MIB_IPADDRTABLE>();
        if unsafe { GetIpAddrTable(Some(tabela), &mut tamanho, false) } != 0 {
            return Self(Vec::new());
        }
        let inicio = std::mem::offset_of!(MIB_IPADDRTABLE, table);
        let max_linhas =
            (memoria.len() * 4).saturating_sub(inicio) / std::mem::size_of::<MIB_IPADDRROW_XP>();
        let quantidade = memoria[0] as usize;
        if quantidade == 0 || quantidade > max_linhas {
            return Self(Vec::new());
        }
        let primeira = unsafe { memoria.as_ptr().cast::<u8>().add(inicio).cast() };
        let linhas = unsafe { std::slice::from_raw_parts(primeira, quantidade) };
        let redes = linhas
            .iter()
            .filter_map(|linha: &MIB_IPADDRROW_XP| {
                let ip = Ipv4Addr::from(linha.dwAddr.to_ne_bytes());
                let mascara = u32::from_be(linha.dwMask);
                let prefixo = mascara.leading_ones();
                (u32::from(linha.wType) & MIB_IPADDR_DISCONNECTED == 0
                    && !ip.is_loopback()
                    && !ip.is_unspecified()
                    && (1..=30).contains(&prefixo)
                    && mascara == u32::MAX << (32 - prefixo))
                    .then_some((u32::from(ip), mascara))
            })
            .collect();
        Self(redes)
    }

    pub fn broadcasts(&self) -> Vec<SocketAddr> {
        let mut destinos = Vec::new();
        for &(ip, mascara) in &self.0 {
            let destino = SocketAddrV4::new(Ipv4Addr::from(ip | !mascara), PORTA_LAN).into();
            if !destinos.contains(&destino) {
                destinos.push(destino);
                if destinos.len() == MAX_DESTINOS {
                    break;
                }
            }
        }
        destinos
    }

    pub fn contem_par(&self, endereco: SocketAddr) -> bool {
        let SocketAddr::V4(endereco) = endereco else {
            return false;
        };
        let ip = u32::from(*endereco.ip());
        endereco.port() != 0
            && !self.0.iter().any(|&(local, _)| ip == local)
            && self.0.iter().any(|&(local, mascara)| {
                let rede = local & mascara;
                ip > rede && ip < (rede | !mascara)
            })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn broadcasts_unicos_e_pares_da_mesma_subrede() {
        let redes = SubRedes(vec![(0xc0a80102, 0xffffff00), (0xc0a80103, 0xffffff00)]);
        assert_eq!(
            redes.broadcasts(),
            vec![SocketAddr::from(([192, 168, 1, 255], PORTA_LAN))]
        );
        assert!(redes.contem_par(SocketAddr::from(([192, 168, 1, 4], 47800))));
        for ip in [
            [192, 168, 1, 2],
            [192, 168, 1, 0],
            [192, 168, 1, 255],
            [192, 168, 2, 4],
        ] {
            assert!(!redes.contem_par(SocketAddr::from((ip, 47800))));
        }
    }
}
