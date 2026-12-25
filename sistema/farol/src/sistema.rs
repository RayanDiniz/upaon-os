//! O sistema instalado no disco (Etapa 8).
//!
//! O disco de dados (`upaon-dados`) é montado em `/disco` e tem:
//!
//! ```text
//! /disco
//! ├── usuarios/      → ligada em /usuarios
//! ├── config/        → ligada em /config (as contas e senhas ficam aqui)
//! ├── pacotes/       → ligada em /pacotes: <nome>/<versão>/ de cada pacote
//! └── sistema/       → ligada em /sistema
//!     ├── geracao    → o número da geração em uso
//!     ├── geracoes/  → <n>/bin/... com ligações para /pacotes
//!     ├── atual/     → onde a geração em uso é ligada
//!     ├── inicial/   → onde aparecem os programas do initrd
//!     └── upa/       → estado do upa (o último índice visto)
//! ```
//!
//! Sem geração instalada, o farol pede ao `upa` do initrd para instalar os
//! pacotes essenciais do repositório local (`/repositorio`). Sem disco ou sem
//! repositório, o sistema continua com os programas do initrd.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libupaon::abi::tipo;
use libupaon::arquivos::{self, Arquivo};
use libupaon::eimprimirln;
use libupaon::processo::{self, HERDAR};

use crate::anotar;

pub const PASTA_DISCO: &str = "/disco";

/// Pastas do disco, com as permissões.
const PASTAS: &[(&str, u32)] = &[
    ("usuarios", 0o755),
    ("pacotes", 0o755),
    ("sistema", 0o755),
    ("sistema/geracoes", 0o755),
    ("sistema/atual", 0o755),
    ("sistema/inicial", 0o755),
    ("sistema/upa", 0o700),
];

/// O que fica ligado onde, depois de preparar o disco.
const LIGACOES: &[(&str, &str)] = &[
    ("usuarios", "/usuarios"),
    ("config", "/config"),
    ("pacotes", "/pacotes"),
    ("sistema", "/sistema"),
];

/// Prepara o disco montado em `/disco` e liga as pastas dele. Devolve se
/// o disco está em uso.
pub fn preparar() -> bool {
    if !disco_montado() {
        return false;
    }
    let tinha_usuarios = arquivos::info(&format!("{PASTA_DISCO}/usuarios")).is_ok();
    for (pasta, modo) in PASTAS {
        let caminho = format!("{PASTA_DISCO}/{pasta}");
        if arquivos::info(&caminho).is_err() {
            let _ = arquivos::criar_pasta(&caminho);
            let _ = arquivos::mudar_permissoes(&caminho, *modo);
        }
    }
    if !tinha_usuarios {
        migrar_disco_antigo();
    }
    // A configuração do initrd vai para o disco uma vez; depois, só o que
    // for novo (um serviço que uma versão nova trouxe, por exemplo). O que
    // já está no disco não muda.
    copiar_o_que_falta("/config", &format!("{PASTA_DISCO}/config"));
    for (origem, pasta) in LIGACOES {
        let origem = format!("{PASTA_DISCO}/{origem}");
        if let Err(e) = arquivos::montar(&origem, pasta) {
            anotar(&format!("não liguei {origem} em {pasta}: {e}"));
            eimprimirln!("farol: não liguei {origem} em {pasta} ({e})");
        }
    }
    true
}

/// Liga a geração em uso em `/sistema/atual`. Sem geração, pede ao `upa`
/// do initrd para instalar o sistema do repositório local.
pub fn ligar_geracao() {
    if let Some(n) = geracao_atual() {
        match arquivos::montar(&format!("/sistema/geracoes/{n}"), "/sistema/atual") {
            Ok(()) => anotar(&format!("sistema: geração {n}")),
            Err(e) => {
                anotar(&format!("sistema: a geração {n} não ligou: {e}"));
                eimprimirln!(
                    "farol: a geração {n} do sistema não ligou ({e}); usando os programas do initrd"
                );
            }
        }
        return;
    }
    if !tem_repositorio() {
        anotar("sistema: nada instalado e sem repositório; usando os programas do initrd");
        return;
    }
    anotar("sistema: nada instalado; instalando os pacotes essenciais");
    let upa = "/sistema/inicial/bin/upa";
    match processo::criar(
        upa,
        &["upa", "instalar", "--essenciais", "--sim"],
        [HERDAR; 3],
    ) {
        Ok(pid) => {
            let resultado = loop {
                match processo::esperar(pid, false) {
                    Ok(Some((p, codigo))) if p == pid => break codigo,
                    Ok(_) => continue,
                    Err(_) => break -1,
                }
            };
            match geracao_atual() {
                Some(n) if resultado == 0 => anotar(&format!("sistema: geração {n} instalada")),
                _ => {
                    anotar(&format!(
                        "sistema: a instalação falhou (código {resultado})"
                    ));
                    eimprimirln!(
                        "farol: não consegui instalar o sistema; usando os programas do initrd"
                    );
                }
            }
        }
        Err(e) => anotar(&format!("sistema: não rodei o upa: {e}")),
    }
}

/// Se um disco foi montado em `/disco` (o `/info/montagens` mostra os
/// discos e as ligações).
fn disco_montado() -> bool {
    arquivos::ler_arquivo("/info/montagens").is_ok_and(|texto| {
        String::from_utf8_lossy(&texto).lines().any(|l| {
            let mut campos = l.split(' ');
            campos.nth(1) == Some(PASTA_DISCO) && campos.next() == Some("ext2")
        })
    })
}

fn tem_repositorio() -> bool {
    arquivos::listar("/repositorio").is_ok_and(|l| {
        l.iter()
            .any(|e| arquivos::info(&format!("/repositorio/{}/indice.toml", e.nome)).is_ok())
    })
}

/// O número em `/sistema/geracao`, se a pasta da geração existe.
pub fn geracao_atual() -> Option<u32> {
    let texto = arquivos::ler_arquivo("/sistema/geracao").ok()?;
    let n: u32 = core::str::from_utf8(&texto).ok()?.trim().parse().ok()?;
    arquivos::info(&format!("/sistema/geracoes/{n}/bin")).ok()?;
    Some(n)
}

/// Um disco das etapas 5 a 7 tinha as pastas pessoais na raiz. Elas vão
/// para `usuarios/`.
fn migrar_disco_antigo() {
    let Ok(entradas) = arquivos::listar(PASTA_DISCO) else {
        return;
    };
    let nossas: Vec<&str> = PASTAS
        .iter()
        .map(|(p, _)| *p)
        .chain(["config", "lost+found"])
        .collect();
    for e in entradas {
        if nossas.contains(&e.nome.as_str()) {
            continue;
        }
        let de = format!("{PASTA_DISCO}/{}", e.nome);
        let para = format!("{PASTA_DISCO}/usuarios/{}", e.nome);
        match arquivos::renomear(&de, &para) {
            Ok(()) => anotar(&format!("disco antigo: {} foi para /usuarios", e.nome)),
            Err(err) => anotar(&format!("disco antigo: não movi {}: {err}", e.nome)),
        }
    }
}

/// Copia de `de` para `para` o que ainda não existe lá, com as permissões e
/// o dono.
fn copiar_o_que_falta(de: &str, para: &str) {
    let Ok(origem) = arquivos::info(de) else {
        return;
    };
    if arquivos::info(para).is_err() {
        let criado = if origem.tipo == tipo::PASTA as u64 {
            arquivos::criar_pasta(para)
        } else {
            copiar_arquivo(de, para)
        };
        if let Err(e) = criado {
            anotar(&format!("não copiei {de} para {para}: {e}"));
            return;
        }
        let _ = arquivos::mudar_dono(para, Some(origem.dono), Some(origem.grupo));
        let _ = arquivos::mudar_permissoes(para, origem.modo);
    }
    if origem.tipo == tipo::PASTA as u64
        && let Ok(entradas) = arquivos::listar(de)
    {
        for e in entradas {
            copiar_o_que_falta(&format!("{de}/{}", e.nome), &format!("{para}/{}", e.nome));
        }
    }
}

fn copiar_arquivo(de: &str, para: &str) -> Result<(), libupaon::Erro> {
    let dados = arquivos::ler_arquivo(de)?;
    Arquivo::criar(para)?.escrever(&dados)
}
