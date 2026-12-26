//! `instalar`: instala o Upaon num disco vazio (Etapa 11, parte 4).
//!
//! Ligado pela imagem (o pendrive, a ISO no VirtualBox), o sistema tem em
//! `/info/instalacao` o `tar` que o gerenciador de boot trouxe da imagem:
//! `esp/` com a partição de boot e `repositorio/` com os pacotes. O
//! `instalar` divide o disco escolhido em três partições (GPT):
//!
//! 1. boot (256 MiB, FAT32): o gerenciador de boot, o núcleo, o initrd e
//!    as assinaturas, que o UEFI do computador acha sozinho;
//! 2. `upaon-pacotes` (128 MiB, ext2): o repositório local de pacotes;
//! 3. `upaon-dados` (o resto, ext2): usuários, configuração e o sistema.
//!
//! No primeiro boot pelo disco, o `farol` acha o disco de dados vazio e
//! instala os pacotes essenciais do repositório, como no QEMU.
//!
//! `instalar` sozinho lista os discos; `elevar instalar disco1` instala no
//! `disco1`, depois de pedir para digitar `apagar disco1`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libformatar::{Destino, ext2, fat32, gpt};
use libupaon::abi::modo;
use libupaon::arquivos::{self, Arquivo};
use libupaon::{argumentos, eimprimirln, imprimir, imprimirln};

libupaon::programa!(principal);

const INSTALACAO: &str = "/info/instalacao";
const PASTA_PACOTES: &str = "/instalacao";

fn principal() -> i32 {
    let args: Vec<&str> = argumentos().skip(1).collect();
    match args.as_slice() {
        [] => {
            listar();
            imprimirln!();
            imprimirln!("Uso: elevar instalar <disco>   (por exemplo, elevar instalar disco1)");
            0
        }
        [disco] => match instalar(disco) {
            Ok(true) => 0,
            Ok(false) => 1,
            Err(e) => {
                eimprimirln!("instalar: {e}");
                1
            }
        },
        _ => {
            eimprimirln!("Uso: instalar [disco]");
            1
        }
    }
}

/// Uma linha de `/info/discos`: nome, MiB e o resto (só leitura, rótulo).
struct Linha {
    nome: String,
    mib: u64,
    resto: String,
}

fn discos() -> Vec<Linha> {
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

fn inteiro(nome: &str) -> bool {
    nome.strip_prefix("disco")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn listar() {
    let lista = discos();
    if lista.is_empty() {
        imprimirln!("Nenhum disco achado.");
        return;
    }
    imprimirln!("Discos:");
    for d in lista.iter().filter(|d| inteiro(&d.nome)) {
        let mut nota = d.resto.clone();
        if d.mib < gpt::MIB_MINIMO {
            nota += " (pequeno demais para instalar)";
        }
        imprimirln!("  {}  {} MiB  {}", d.nome, d.mib, nota.trim());
        let prefixo = format!("{}p", d.nome);
        for p in lista.iter().filter(|p| p.nome.starts_with(&prefixo)) {
            imprimirln!("    {}  {} MiB  {}", p.nome, p.mib, p.resto);
        }
    }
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

fn instalar(nome: &str) -> Result<bool, String> {
    if !inteiro(nome) {
        return Err(format!(
            "{nome} não é um disco inteiro (por exemplo, disco1)"
        ));
    }
    if libupaon::usuario::quem_sou().uid_efetivo != 0 {
        return Err(format!("só a raiz instala (use elevar instalar {nome})"));
    }
    let info_tar = arquivos::info(INSTALACAO).map_err(|_| {
        String::from(
            "não achei o que instalar: o sistema não ligou pela imagem de instalação \
             (o pendrive ou a ISO)",
        )
    })?;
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
    let plano = gpt::planejar(total)?;

    // O que se perde.
    imprimirln!("O Upaon vai ser instalado no {nome} ({} MiB).", linha.mib);
    let prefixo = format!("{nome}p");
    let particoes: Vec<&Linha> = lista
        .iter()
        .filter(|p| p.nome.starts_with(&prefixo))
        .collect();
    if !particoes.is_empty() {
        imprimirln!("Ele tem estas partições, que vão ser apagadas:");
        for p in &particoes {
            imprimirln!("  {}  {} MiB  {}", p.nome, p.mib, p.resto);
        }
    } else if !linha.resto.is_empty() {
        imprimirln!("Ele tem dados ({}), que vão ser apagados.", linha.resto);
    } else {
        imprimirln!("Tudo o que estiver nele vai ser apagado.");
    }
    imprimir!(
        "Para apagar o {nome} e instalar, digite \"apagar {nome}\" (ou Enter para desistir): "
    );
    let mut pendente = Vec::new();
    let resposta = libupaon::ler_linha(&mut pendente).unwrap_or_default();
    if resposta.trim() != format!("apagar {nome}") {
        imprimirln!("Nada foi apagado.");
        return Ok(false);
    }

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
    imprimirln!("1/5 Gravando a tabela de partições...");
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
    imprimirln!("2/5 Copiando o gerenciador de boot e o núcleo...");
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
    imprimirln!("3/5 Preparando o disco de pacotes...");
    {
        let mut disco = abrir_disco(&format!("{nome}p2"))?;
        ext2::formatar(
            &mut disco,
            plano.pacotes.1 * 512,
            "upaon-pacotes",
            sorteio(),
        )?;
    }
    imprimirln!(
        "4/5 Preparando o disco de dados ({} MiB)...",
        plano.dados.1 / 2048
    );
    {
        let mut disco = abrir_disco(&format!("{nome}p3"))?;
        ext2::formatar(&mut disco, plano.dados.1 * 512, "upaon-dados", sorteio())?;
    }

    // 5. Os pacotes, pelo ext2 do núcleo.
    imprimirln!("5/5 Copiando {} arquivos de pacotes...", pacotes.len());
    copiar_pacotes(&format!("{nome}p2"), &tar, &pacotes)?;

    imprimirln!();
    imprimirln!("Pronto: o Upaon está instalado no {nome}.");
    imprimirln!(
        "Desligue (desligar), tire o pendrive ou a imagem e ligue de novo. No primeiro boot pelo disco, o sistema instala os pacotes e cria a geração 1."
    );
    Ok(true)
}

fn copiar_pacotes(particao: &str, tar: &Arquivo, pacotes: &[&NoTar]) -> Result<(), String> {
    if arquivos::info(PASTA_PACOTES).is_err() {
        arquivos::criar_pasta(PASTA_PACOTES)
            .map_err(|e| format!("criando {PASTA_PACOTES}: {e}"))?;
    }
    arquivos::montar(particao, PASTA_PACOTES)
        .map_err(|e| format!("montando o disco de pacotes: {e}"))?;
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
