//! O que o núcleo precisa saber do aparelho ARM, lido da árvore de
//! dispositivos: onde ficam a serial e o controlador de interrupções, que
//! interrupções eles usam e como pedir ao firmware para desligar.

use crate::dt::{Arvore, No};
use crate::texto::Rotulo;

/// Como chamar o firmware PSCI (energia): `hvc` com hipervisor, `smc` sem.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MetodoPsci {
    Hvc,
    Smc,
}

#[derive(Clone, Copy)]
pub struct Regiao {
    pub endereco: u64,
    pub tamanho: u64,
}

pub struct Aparelho {
    pub maquina: Rotulo,
    pub processadores: usize,
    pub gic_distribuidor: Regiao,
    pub gic_cpu: Regiao,
    pub serial: Regiao,
    pub interrupcao_serial: u32,
    pub interrupcao_temporizador: u32,
    pub psci: Option<MetodoPsci>,
    /// Registros de configuração PCI (ECAM), se o aparelho tem PCI. O
    /// Upaon supõe, como no QEMU `virt`, que os endereços PCI das janelas
    /// de memória são os mesmos do processador.
    pub pci_ecam: Option<Regiao>,
    /// O relógio PL031 (que guarda a data com o aparelho desligado), se há.
    pub relogio: Option<Regiao>,
    /// O botão de energia (Etapa 13): o controlador de pinos PL061 e o
    /// número do pino, do nó `gpio-keys` com o código 116 (`KEY_POWER`).
    /// É assim no QEMU `virt` sem ACPI.
    pub botao_de_energia: Option<(Regiao, u32)>,
}

/// O código do botão de energia nos nós `gpio-keys` (`KEY_POWER`).
const CODIGO_ENERGIA: u32 = 116;

/// O pino do botão de energia: o nó com `linux,code = 116` e `gpios =
/// <&controlador pino flags>`, num controlador PL061.
fn botao_de_energia(arvore: &Arvore) -> Option<(Regiao, u32)> {
    let botao = arvore.achar(|no, _| no.u32("linux,code") == Some(CODIGO_ENERGIA))?;
    let mut gpios = botao.celulas("gpios");
    let (controlador, pino) = (gpios.next()?, gpios.next()?);
    let pl061 = arvore
        .achar(|no, _| no.compativel_com("arm,pl061") && no.u32("phandle") == Some(controlador))?;
    Some((regiao(&pl061, 0)?, pino))
}

/// Controladores GIC v2 que o Upaon conhece.
const GIC_V2: [&str; 3] = ["arm,cortex-a15-gic", "arm,gic-400", "arm,cortex-a7-gic"];

fn regiao(no: &No, i: usize) -> Option<Regiao> {
    no.reg(i)
        .map(|(endereco, tamanho)| Regiao { endereco, tamanho })
}

/// Converte o item `i` de `interrupts` (3 células no GIC) no número que o
/// GIC usa: SPI começa em 32 e PPI em 16.
fn interrupcao(no: &No, i: usize) -> Option<u32> {
    let mut celulas = no.celulas("interrupts").skip(i * 3);
    let (tipo, numero) = (celulas.next()?, celulas.next()?);
    Some(if tipo == 0 { 32 + numero } else { 16 + numero })
}

pub fn ler(arvore: &Arvore) -> Result<Aparelho, &'static str> {
    let raiz = arvore
        .raiz()
        .ok_or("a árvore de dispositivos não tem raiz")?;
    let maquina = raiz
        .texto("model")
        .or_else(|| raiz.texto("compatible"))
        .unwrap_or("desconhecida");

    let gic = GIC_V2.iter().find_map(|c| arvore.compativel(c));
    let gic = match gic {
        Some(gic) => gic,
        None if arvore.compativel("arm,gic-v3").is_some() => {
            return Err("o aparelho usa GIC v3, que o Upaon ainda não suporta (só GIC v2)");
        }
        None => return Err("não achei o controlador de interrupções (GIC)"),
    };

    let serial = arvore
        .saida_padrao()
        .filter(|no| no.compativel_com("arm,pl011"))
        .or_else(|| arvore.compativel("arm,pl011"))
        .ok_or("não achei uma serial PL011")?;

    let temporizador = arvore
        .compativel("arm,armv8-timer")
        .ok_or("não achei o temporizador do ARM")?;

    let psci = ["arm,psci-1.0", "arm,psci-0.2"]
        .iter()
        .find_map(|c| arvore.compativel(c))
        .and_then(|no| match no.texto("method")? {
            "hvc" => Some(MetodoPsci::Hvc),
            "smc" => Some(MetodoPsci::Smc),
            _ => None,
        });

    let processadores = arvore.contar(|no, caminho| {
        caminho.len() == 3 && caminho[1] == "cpus" && no.texto("device_type") == Some("cpu")
    });

    Ok(Aparelho {
        maquina: Rotulo::de(maquina),
        processadores,
        gic_distribuidor: regiao(&gic, 0).ok_or("GIC sem endereço do distribuidor")?,
        gic_cpu: regiao(&gic, 1).ok_or("GIC sem endereço da interface do processador")?,
        serial: regiao(&serial, 0).ok_or("serial sem endereço")?,
        interrupcao_serial: interrupcao(&serial, 0).ok_or("serial sem interrupção")?,
        // O terceiro item é o temporizador virtual, o que o núcleo usa.
        interrupcao_temporizador: interrupcao(&temporizador, 2)
            .ok_or("temporizador sem a interrupção virtual")?,
        psci,
        pci_ecam: arvore
            .compativel("pci-host-ecam-generic")
            .and_then(|no| regiao(&no, 0)),
        relogio: arvore.compativel("arm,pl031").and_then(|no| regiao(&no, 0)),
        botao_de_energia: botao_de_energia(arvore),
    })
}
