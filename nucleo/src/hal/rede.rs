//! Placas de rede: virtio-net hoje; Wi-Fi e Ethernet nos aparelhos reais.
//! A pilha TCP/IP do núcleo (`crate::rede`) fala com a placa por aqui,
//! um quadro Ethernet de cada vez.

/// O maior quadro Ethernet sem o FCS: 14 bytes de cabeçalho e 1500 de
/// dados.
pub const MAIOR_QUADRO: usize = 1514;

pub trait Placa: Send {
    /// O endereço físico (MAC) da placa.
    fn mac(&self) -> [u8; 6];
    /// Pega um quadro que chegou, se houver, e devolve o tamanho.
    fn receber(&mut self, destino: &mut [u8; MAIOR_QUADRO]) -> Option<usize>;
    /// Diz se há lugar para mandar um quadro agora.
    fn pode_enviar(&mut self) -> bool;
    /// Manda um quadro. Devolve `false` se não havia lugar.
    fn enviar(&mut self, quadro: &[u8]) -> bool;
}
