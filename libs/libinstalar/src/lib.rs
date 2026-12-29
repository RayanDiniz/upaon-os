//! O trabalho de instalar o Upaon num disco (Etapa 11, parte 4, e Etapa
//! 12d), usado pelo `instalar` (no Terminal) e pelo `instalador` (com
//! telas).
//!
//! Ligado pela imagem (o pendrive, a ISO no VirtualBox), o sistema tem em
//! `/info/instalacao` o `tar` que o gerenciador de boot trouxe da imagem:
//! `esp/` com a partição de boot e `repositorio/` com os pacotes. A
//! instalação divide o disco escolhido em três partições (GPT):
//!
//! 1. boot (256 MiB, FAT32): o gerenciador de boot, o núcleo, o initrd e
//!    as assinaturas, que o UEFI do computador acha sozinho;
//! 2. `upaon-pacotes` (128 MiB, ext2): o repositório local de pacotes;
//! 3. `upaon-dados` (o resto, ext2): usuários, configuração e o sistema.
//!
//! Com uma [`Pessoa`] (o instalador com telas), o disco de dados já leva a
//! conta dela em `config/`, no lugar da conta de teste `upaon`. No primeiro
//! boot pelo disco, o `farol` acha o disco de dados sem sistema e instala
//! os pacotes essenciais do repositório, como no QEMU; a configuração do
//! initrd só entra no que faltar.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libcontas::{Conta, Contas, Grupo, PASTA_USUARIOS, PRIMEIRO_UID};
use libformatar::{Destino, ext2, fat32, gpt};
use libupaon::abi::modo;
use libupaon::arquivos::{self, Arquivo};

pub use libformatar::gpt::MIB_MINIMO;

const INSTALACAO: &str = "/info/instalacao";
const PASTA_PACOTES: &str = "/instalacao";
const PASTA_DADOS: &str = "/instalacao-dados";

/// Diz se o sistema ligou pela imagem de instalação (o pendrive ou a ISO).
pub fn ligado_pela_imagem() -> bool {
    arquivos::info(INSTALACAO).is_ok()
}

/// A conta da pessoa que o instalador com telas cria no disco.
pub struct Pessoa<'a> {
    /// O nome como a pessoa escreveu (para mostrar).
    pub nome: &'a str,
    /// O nome da conta (`libcontas::nome_valido`).
    pub usuario: &'a str,
    /// A senha já em hash (`libcontas::senhas::gerar`).
    pub hash_da_senha: &'a str,
}

/// O idioma, o teclado e o fuso horário escolhidos no instalador, gravados
/// em `config/regiao.toml`.
pub struct Regiao<'a> {
    pub idioma: &'a str,
    pub teclado: &'a str,
    pub fuso: &'a str,
}

/// Uma linha de `/info/discos`: nome, MiB e o resto (só leitura, rótulo).
pub struct Linha {
    pub nome: String,
    pub mib: u64,
    pub resto: String,
}

/// Os discos e as partições de `/info/discos`.
pub fn discos() -> Vec<Linha> {
    let texto = arquivos::ler_arquivo("/info/discos").unwrap_or_default();
    String::from_utf8_lossy(&texto)
        .lines()
        .filter_map(|l| {
            let mut partes = l.splitn(3, ' ');
            let nome = partes.next()?.into();
            let mib = partes.next()?.parse().ok()?;
            let resto = partes
                .next()
                .unwrap_or("")
                .trim_start_matches("MiB")
                .trim()
                .into();
            Some(Linha { nome, mib, resto })
        })
        .collect()
}

/// Diz se o nome é de um disco inteiro (`disco1`), e não de uma partição.
pub fn inteiro(nome: &str) -> bool {
    nome.strip_prefix("disco")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Um disco de `/disp` aberto para escrever.
struct Disco(Arquivo);

impl Destino for Disco {
    fn escrever(&mut self, posicao: u64, dados: &[u8]) -> Result<(), String> {
        self.0
            .posicionar(posicao as i64, 0)
            .and_then(|_| self.0.escrever(dados))
            .map_err(|e| format!("gravando no disco: {e}"))
    }
}

fn abrir_disco(nome: &str) -> Result<Disco, String> {
    Arquivo::abrir(&format!("/disp/{nome}"), modo::LER | modo::ESCREVER)
        .map(Disco)
        .map_err(|e| format!("não consegui abrir o {nome}: {e}"))
}

/// Um arquivo do `tar` de instalação.
struct NoTar {
    caminho: String,
    inicio: u64,
    tamanho: u64,
}

fn octal(campo: &[u8]) -> u64 {
    campo
        .iter()
        .take_while(|&&b| b != 0 && b != b' ')
        .fold(0, |v, &b| v * 8 + (b.wrapping_sub(b'0') & 7) as u64)
}

/// Lê os cabeçalhos do `tar` (sem ler os arquivos).
fn indice(tar: &Arquivo, tamanho: u64) -> Result<Vec<NoTar>, String> {
    let mut nos = Vec::new();
    let mut posicao = 0u64;
    let mut cabecalho = [0u8; 512];
    while posicao + 512 <= tamanho {
        ler_em(tar, posicao, &mut cabecalho)?;
        if cabecalho.iter().all(|&b| b == 0) {
            break;
        }
        let fim = cabecalho[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let caminho = String::from_utf8_lossy(&cabecalho[..fim]).into_owned();
        let bytes = octal(&cabecalho[124..136]);
        if matches!(cabecalho[156], b'0' | 0) {
            nos.push(NoTar {
                caminho,
                inicio: posicao + 512,
                tamanho: bytes,
            });
        }
        posicao += 512 + bytes.next_multiple_of(512);
    }
    Ok(nos)
}

/// Lê `espaco.len()` bytes a partir de `posicao`.
fn ler_em(arquivo: &Arquivo, posicao: u64, espaco: &mut [u8]) -> Result<(), String> {
    arquivo
        .posicionar(posicao as i64, 0)
        .map_err(|e| format!("lendo a instalação: {e}"))?;
    let mut feito = 0;
    while feito < espaco.len() {
        match arquivo.ler(&mut espaco[feito..]) {
            Ok(0) => return Err(String::from("a instalação terminou antes da hora")),
            Ok(n) => feito += n,
            Err(e) => return Err(format!("lendo a instalação: {e}")),
        }
    }
    Ok(())
}

fn sorteio<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    libupaon::usuario::aleatorio(&mut bytes);
    bytes
}

/// O que se perde num disco: as partições dele, ou o que o núcleo diz que
/// há nele (vazio se nada).
pub fn o_que_se_perde(nome: &str) -> Vec<Linha> {
    let lista = discos();
    let prefixo = format!("{nome}p");
    lista
        .into_iter()
        .filter(|p| p.nome.starts_with(&prefixo))
        .collect()
}

/// Confere se dá para instalar no disco `nome` e devolve o tamanho dele, em
/// setores.
pub fn conferir(nome: &str) -> Result<u64, String> {
    if !inteiro(nome) {
        return Err(format!(
            "{nome} não é um disco inteiro (por exemplo, disco1)"
        ));
    }
    if libupaon::usuario::quem_sou().uid_efetivo != 0 {
        return Err(format!("só a raiz instala (use elevar instalar {nome})"));
    }
    if !ligado_pela_imagem() {
        return Err(String::from(
            "não achei o que instalar: o sistema não ligou pela imagem de instalação \
             (o pendrive ou a ISO)",
        ));
    }
    let lista = discos();
    let Some(linha) = lista.iter().find(|d| d.nome == nome) else {
        return Err(format!("o {nome} não existe (veja a lista com instalar)"));
    };
    if linha.resto.contains("só-leitura") {
        return Err(format!("o {nome} é só de leitura"));
    }
    let total = arquivos::info(&format!("/disp/{nome}"))
        .map_err(|e| format!("não consegui ver o {nome}: {e}"))?
        .tamanho
        / libformatar::SETOR as u64;
    gpt::planejar(total)?;
    Ok(total)
}

/// Quantos passos a instalação tem (para o andamento).
pub fn passos(pessoa: Option<&Pessoa>) -> usize {
    if pessoa.is_some() { 6 } else { 5 }
}

/// Instala o Upaon no disco `nome`, apagando tudo o que houver nele. A
/// confirmação é de quem chama. `avisar` recebe o número de cada passo
/// (de 1 a [`passos`]) e o que ele faz.
pub fn instalar(
    nome: &str,
    pessoa: Option<&Pessoa>,
    regiao: Option<&Regiao>,
    avisar: &mut dyn FnMut(usize, &str),
) -> Result<(), String> {
    let total = conferir(nome)?;
    let plano = gpt::planejar(total)?;
    let info_tar = arquivos::info(INSTALACAO).map_err(|e| format!("lendo a instalação: {e}"))?;
    let tar = Arquivo::ler_de(INSTALACAO).map_err(|e| format!("lendo a instalação: {e}"))?;
    let nos = indice(&tar, info_tar.tamanho)?;
    let esp: Vec<&NoTar> = nos
        .iter()
        .filter(|n| n.caminho.starts_with("esp/"))
        .collect();
    let pacotes: Vec<&NoTar> = nos
        .iter()
        .filter(|n| n.caminho.starts_with("repositorio/"))
        .collect();
    if !esp.iter().any(|n| n.caminho.starts_with("esp/EFI/BOOT/")) || pacotes.is_empty() {
        return Err(String::from("a instalação da imagem está incompleta"));
    }

    // 1. A tabela de partições. Ao fechar o disco, o núcleo lê as
    // partições novas.
    avisar(1, "Gravando a tabela de partições");
    {
        let mut disco = abrir_disco(nome)?;
        let parte = |tipo, nome, (inicio, setores): (u64, u64)| gpt::Particao {
            tipo,
            guid: gpt::guid_sorteado(sorteio()),
            nome,
            inicio,
            setores,
        };
        gpt::gravar(
            &mut disco,
            total,
            gpt::guid_sorteado(sorteio()),
            &[
                parte(gpt::TIPO_EFI, "Upaon EFI", plano.boot),
                parte(gpt::TIPO_DADOS, "upaon-pacotes", plano.pacotes),
                parte(gpt::TIPO_DADOS, "upaon-dados", plano.dados),
            ],
        )?;
    }
    for n in 1..=3 {
        if arquivos::info(&format!("/disp/{nome}p{n}")).is_err() {
            return Err(format!(
                "o núcleo não achou a partição {nome}p{n} depois de gravar a tabela"
            ));
        }
    }

    // 2. A partição de boot.
    avisar(2, "Copiando o gerenciador de boot e o núcleo");
    {
        let mut boot = abrir_disco(&format!("{nome}p1"))?;
        let arquivos_fat: Vec<fat32::Arquivo> = esp
            .iter()
            .map(|n| fat32::Arquivo {
                caminho: &n.caminho["esp/".len()..],
                tamanho: n.tamanho,
            })
            .collect();
        fat32::formatar(
            &mut boot,
            plano.boot.1,
            plano.boot.0,
            b"UPAON EFI  ",
            u32::from_le_bytes(sorteio()),
            &arquivos_fat,
            &mut |i, posicao, espaco| ler_em(&tar, esp[i].inicio + posicao, espaco),
        )?;
    }

    // 3 e 4. Os discos de pacotes e de dados.
    avisar(3, "Preparando o disco de pacotes");
    {
        let mut disco = abrir_disco(&format!("{nome}p2"))?;
        ext2::formatar(
            &mut disco,
            plano.pacotes.1 * 512,
            "upaon-pacotes",
            sorteio(),
        )?;
    }
    avisar(
        4,
        &format!("Preparando o disco de dados ({} MiB)", plano.dados.1 / 2048),
    );
    {
        let mut disco = abrir_disco(&format!("{nome}p3"))?;
        ext2::formatar(&mut disco, plano.dados.1 * 512, "upaon-dados", sorteio())?;
    }

    // 5. Os pacotes, pelo ext2 do núcleo.
    avisar(
        5,
        &format!("Copiando {} arquivos de pacotes", pacotes.len()),
    );
    copiar_pacotes(&format!("{nome}p2"), &tar, &pacotes)?;

    // 6. A conta da pessoa e a região, no disco de dados.
    if let Some(pessoa) = pessoa {
        avisar(6, &format!("Criando a conta {}", pessoa.usuario));
        gravar_config(&format!("{nome}p3"), pessoa, regiao)?;
    }
    Ok(())
}

/// Grava em `config/` do disco de dados a conta da pessoa (no grupo
/// `admin`, que usa o `elevar`), a senha dela e a região. A conta de teste
/// `upaon` não vai para o disco: o `farol` só copia do initrd o que faltar.
fn gravar_config(particao: &str, pessoa: &Pessoa, regiao: Option<&Regiao>) -> Result<(), String> {
    if !libcontas::nome_valido(pessoa.usuario) || pessoa.usuario == "raiz" {
        return Err(format!("o nome de usuário {} não serve", pessoa.usuario));
    }
    montar(particao, PASTA_DADOS)?;
    let resultado = (|| -> Result<(), String> {
        let config = format!("{PASTA_DADOS}/config");
        criar_pasta(&config, 0o755)?;
        let contas = Contas {
            contas: vec![
                Conta {
                    nome: "raiz".into(),
                    uid: 0,
                    grupos: vec!["raiz".into()],
                    pasta: "/raiz".into(),
                },
                Conta {
                    nome: pessoa.usuario.into(),
                    uid: PRIMEIRO_UID,
                    grupos: vec![pessoa.usuario.into(), "admin".into()],
                    pasta: format!("{PASTA_USUARIOS}/{}", pessoa.usuario),
                },
            ],
            grupos: vec![
                Grupo {
                    nome: "raiz".into(),
                    gid: 0,
                },
                Grupo {
                    nome: "admin".into(),
                    gid: 10,
                },
                Grupo {
                    nome: pessoa.usuario.into(),
                    gid: PRIMEIRO_UID,
                },
            ],
        };
        gravar(&format!("{config}/contas.toml"), &contas.texto(), 0o644)?;
        let senhas = format!(
            "# Senhas do Upaon (hash Argon2id). Só a raiz lê. Mude com o comando senha.\n\
             # A raiz não entra pelo login (\"!\"): quem é do grupo admin usa o elevar.\n\
             raiz = \"!\"\n\
             {} = \"{}\"\n",
            pessoa.usuario, pessoa.hash_da_senha
        );
        gravar(&format!("{config}/senhas"), &senhas, 0o600)?;
        let nome = pessoa.nome.replace('"', "'");
        gravar(
            &format!("{config}/nomes.toml"),
            &format!(
                "# O nome de cada conta, como a pessoa escreveu.\n{} = \"{nome}\"\n",
                pessoa.usuario
            ),
            0o644,
        )?;
        if let Some(r) = regiao {
            gravar(
                &format!("{config}/regiao.toml"),
                &format!(
                    "# O idioma, o teclado e o fuso horário escolhidos no instalador.\n\
                     idioma = \"{}\"\nteclado = \"{}\"\nfuso = \"{}\"\n",
                    r.idioma, r.teclado, r.fuso
                ),
                0o644,
            )?;
        }
        Ok(())
    })();
    let desmontado = arquivos::desmontar(PASTA_DADOS);
    resultado?;
    desmontado.map_err(|e| format!("desmontando o disco de dados: {e}"))?;
    let _ = arquivos::remover(PASTA_DADOS);
    Ok(())
}

fn montar(particao: &str, pasta: &str) -> Result<(), String> {
    if arquivos::info(pasta).is_err() {
        arquivos::criar_pasta(pasta).map_err(|e| format!("criando {pasta}: {e}"))?;
    }
    arquivos::montar(particao, pasta).map_err(|e| format!("montando o {particao}: {e}"))
}

fn criar_pasta(pasta: &str, permissoes: u32) -> Result<(), String> {
    if arquivos::info(pasta).is_err() {
        arquivos::criar_pasta(pasta).map_err(|e| format!("criando {pasta}: {e}"))?;
    }
    arquivos::mudar_permissoes(pasta, permissoes).map_err(|e| format!("{pasta}: {e}"))
}

fn gravar(caminho: &str, texto: &str, permissoes: u32) -> Result<(), String> {
    Arquivo::criar(caminho)
        .and_then(|a| a.escrever(texto.as_bytes()))
        .map_err(|e| format!("gravando {caminho}: {e}"))?;
    arquivos::mudar_permissoes(caminho, permissoes).map_err(|e| format!("{caminho}: {e}"))
}

fn copiar_pacotes(particao: &str, tar: &Arquivo, pacotes: &[&NoTar]) -> Result<(), String> {
    montar(particao, PASTA_PACOTES)?;
    let resultado = (|| -> Result<(), String> {
        let mut espaco = vec![0u8; 64 * 1024];
        for no in pacotes {
            let relativo = &no.caminho["repositorio/".len()..];
            let mut pasta = String::from(PASTA_PACOTES);
            let partes: Vec<&str> = relativo.split('/').collect();
            for parte in &partes[..partes.len() - 1] {
                pasta.push('/');
                pasta.push_str(parte);
                if arquivos::info(&pasta).is_err() {
                    arquivos::criar_pasta(&pasta).map_err(|e| format!("criando {pasta}: {e}"))?;
                }
            }
            let destino = format!("{PASTA_PACOTES}/{relativo}");
            let arquivo =
                Arquivo::criar(&destino).map_err(|e| format!("criando {destino}: {e}"))?;
            let mut feito = 0u64;
            while feito < no.tamanho {
                let n = (no.tamanho - feito).min(espaco.len() as u64) as usize;
                ler_em(tar, no.inicio + feito, &mut espaco[..n])?;
                arquivo
                    .escrever(&espaco[..n])
                    .map_err(|e| format!("gravando {destino}: {e}"))?;
                feito += n as u64;
            }
        }
        Ok(())
    })();
    let desmontado = arquivos::desmontar(PASTA_PACOTES);
    resultado?;
    desmontado.map_err(|e| format!("desmontando o disco de pacotes: {e}"))?;
    let _ = arquivos::remover(PASTA_PACOTES);
    Ok(())
}
