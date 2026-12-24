//! O combinado entre o núcleo do Upaon e os programas: números das
//! chamadas de sistema, códigos de erro e o mapa da memória de um processo.
//!
//! O núcleo e a `libupaon` usam este mesmo pacote, então os dois lados
//! nunca discordam de um número. A descrição de cada chamada está em
//! `docs/09-processos.md`.

#![no_std]

/// Números das chamadas de sistema.
///
/// Como chamar: no ARM, `svc #0` com o número em `x8` e os argumentos em
/// `x0` a `x5`; no x86_64, `syscall` com o número em `rax` e os argumentos
/// em `rdi`, `rsi`, `rdx`, `r10`, `r8` e `r9`. A resposta volta em `x0` ou
/// `rax`: zero ou mais é sucesso, negativo é um dos códigos de `erro`.
pub mod chamada {
    /// `sair(codigo)`: termina o processo. Não volta.
    pub const SAIR: usize = 0;
    /// `escrever(descritor, endereco, tamanho)`: escreve bytes. Devolve
    /// quantos escreveu.
    pub const ESCREVER: usize = 1;
    /// `meu_pid()`: número do processo.
    pub const MEU_PID: usize = 2;
    /// `dormir(milissegundos)`: para o processo por pelo menos esse tempo.
    pub const DORMIR: usize = 3;
    /// `tempo()`: milissegundos desde que o aparelho ligou.
    pub const TEMPO: usize = 4;
    /// `info_sistema(endereco, tamanho)`: escreve "Upaon <versão>
    /// (<arquitetura>)" no espaço indicado. Devolve quantos bytes escreveu.
    pub const INFO_SISTEMA: usize = 5;
    /// `ceder()`: passa a vez para o próximo processo.
    pub const CEDER: usize = 6;
}

/// Códigos de erro das chamadas (sempre negativos).
pub mod erro {
    /// O número da chamada não existe.
    pub const CHAMADA_DESCONHECIDA: isize = -1;
    /// O endereço passado não é do processo ou não permite o acesso pedido.
    pub const ENDERECO_INVALIDO: isize = -2;
    /// O descritor não existe.
    pub const DESCRITOR_INVALIDO: isize = -3;
}

/// Descritores que todo processo já tem ao nascer.
pub mod descritor {
    pub const SAIDA: usize = 1;
    pub const ERROS: usize = 2;
}

/// Mapa da metade baixa do espaço de endereços, que é de cada processo.
pub mod memoria {
    /// A primeira página fica sempre vazia, para pegar ponteiros nulos.
    pub const MENOR_ENDERECO: u64 = 0x1000;
    /// Onde os programas são carregados (o mesmo dos scripts do linker
    /// em `libs/libupaon`).
    pub const INICIO_PROGRAMA: u64 = 0x40_0000;
    /// Topo da pilha do processo; ela cresce para baixo.
    pub const TOPO_PILHA: u64 = 0x0000_7fff_ffff_0000;
    pub const TAMANHO_PILHA: u64 = 64 * 1024;
    /// Primeiro endereço que já não é do processo (início da metade alta).
    pub const FIM_USUARIO: u64 = 0x0000_8000_0000_0000;
}
