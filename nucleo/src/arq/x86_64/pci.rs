//! Acesso ao espaço de configuração PCI pelas portas 0xCF8 e 0xCFC, o
//! jeito que todo PC aceita. Dá os primeiros 256 bytes de cada função, o
//! que basta para achar e ligar os dispositivos virtio.

use super::porta;

const ENDERECO: u16 = 0xcf8;
const DADOS: u16 = 0xcfc;

fn selecionar(barramento: u8, dispositivo: u8, funcao: u8, deslocamento: u16) {
    let endereco = 1 << 31
        | (barramento as u32) << 16
        | (dispositivo as u32 & 0x1f) << 11
        | (funcao as u32 & 0x7) << 8
        | (deslocamento as u32 & 0xfc);
    // SEGURANÇA: a porta de endereço do PCI só escolhe o registro que a
    // porta de dados vai ler ou escrever.
    unsafe { porta::escrever_u32(ENDERECO, endereco) };
}

/// Se o aparelho tem PCI.
pub fn tem_pci() -> bool {
    true
}

pub fn ler32(barramento: u8, dispositivo: u8, funcao: u8, deslocamento: u16) -> u32 {
    let interrupcoes = super::desligar_interrupcoes_salvando();
    selecionar(barramento, dispositivo, funcao, deslocamento);
    // SEGURANÇA: lê o registro escolhido acima.
    let valor = unsafe { porta::ler_u32(DADOS) };
    super::restaurar_interrupcoes(interrupcoes);
    valor
}

pub fn escrever32(barramento: u8, dispositivo: u8, funcao: u8, deslocamento: u16, valor: u32) {
    let interrupcoes = super::desligar_interrupcoes_salvando();
    selecionar(barramento, dispositivo, funcao, deslocamento);
    // SEGURANÇA: escreve no registro escolhido acima; quem chama sabe o que
    // o registro faz.
    unsafe { porta::escrever_u32(DADOS, valor) };
    super::restaurar_interrupcoes(interrupcoes);
}
