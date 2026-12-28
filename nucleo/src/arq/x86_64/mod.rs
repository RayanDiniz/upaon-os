//! Suporte a x86_64.

mod apic;
mod chamada;
pub mod contexto;
mod cpus;
mod gdt;
mod idt;
pub mod mmu;
pub mod pci;
mod pic;
pub mod porta;
pub mod serial;
mod teclado;

use core::sync::atomic::{AtomicUsize, Ordering};

use crate::acpi::Tabelas;
use crate::uma_vez::UmaVez;

pub const NOME: &str = "x86_64";

static ACPI: UmaVez<Tabelas> = UmaVez::new();
static APIC: AtomicUsize = AtomicUsize::new(0);

fn acpi() -> &'static Tabelas {
    ACPI.pegar().expect("hardware ainda não lido")
}

/// Primeiro passo: a serial COM1, que no PC fica sempre nas mesmas portas.
pub fn iniciar_cedo() {
    serial::iniciar();
    crate::console::serial_pronta();
}

/// Lê o hardware nas tabelas ACPI que o firmware deixou.
pub fn descobrir(inicio: &crate::Inicio) -> Result<(), &'static str> {
    let rsdp = inicio
        .rsdp
        .ok_or("o carregador não entregou as tabelas ACPI")?;
    let hhdm = inicio.deslocamento_hhdm;
    // SEGURANÇA: o RSDP veio do Limine, e as tabelas ACPI ficam na RAM que o
    // mapa direto cobre.
    let tabelas = unsafe { crate::acpi::ler(rsdp, |fisico| (fisico + hhdm) as *const u8)? };
    if tabelas.apic_local == 0 {
        return Err("o ACPI não informou o endereço do APIC local");
    }
    for ioapic in &tabelas.ioapics[..tabelas.quantos_ioapics] {
        crate::logln!(
            "I/O APIC em {:#x}, interrupções a partir da {}",
            ioapic.endereco,
            ioapic.base_gsi
        );
    }
    ACPI.definir(tabelas);
    Ok(())
}

/// Resumo do hardware para o `ver`.
pub fn hardware() -> super::Hardware {
    let t = acpi();
    super::Hardware {
        origem: "do ACPI",
        maquina: t.fabricante,
        processadores: t.processadores,
    }
}

/// Mapeia o APIC local e pede ao firmware o modo ACPI, se preciso.
pub fn iniciar_dispositivos() {
    let t = acpi();
    APIC.store(
        crate::memoria::mapear_dispositivo(t.apic_local, 0x1000),
        Ordering::Relaxed,
    );
    apic::definir_base(APIC.load(Ordering::Relaxed));
    ligar_modo_acpi(&t.energia);
    ligar_botao_de_energia(&t.energia);
}

/// O bit do botão de energia nos registros de eventos PM1.
const BOTAO_DE_ENERGIA: u16 = 1 << 8;

/// Liga o aviso do botão de energia fixo do ACPI (Etapa 12). O núcleo olha
/// o aviso a cada tique, sem interrupção.
fn ligar_botao_de_energia(energia: &crate::acpi::Energia) {
    if !energia.botao_fixo || energia.pm1a_evento == 0 || energia.pm1_evento_tamanho < 4 {
        return;
    }
    let habilitar = energia.pm1a_evento + energia.pm1_evento_tamanho as u16 / 2;
    // SEGURANÇA: portas dos registros PM1 informadas pelo FADT. O aviso se
    // limpa escrevendo 1 nele.
    unsafe {
        porta::escrever_u16(energia.pm1a_evento, BOTAO_DE_ENERGIA);
        porta::escrever_u16(habilitar, porta::ler_u16(habilitar) | BOTAO_DE_ENERGIA);
    }
    BOTAO_LIGADO.store(true, Ordering::Relaxed);
}

static BOTAO_LIGADO: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Diz se o botão de energia foi apertado desde a última vez (e limpa o
/// aviso).
pub fn botao_de_energia() -> bool {
    if !BOTAO_LIGADO.load(Ordering::Relaxed) {
        return false;
    }
    let Some(energia) = ACPI.pegar().map(|t| t.energia) else {
        return false;
    };
    // SEGURANÇA: a mesma de `ligar_botao_de_energia`.
    unsafe {
        if porta::ler_u16(energia.pm1a_evento) & BOTAO_DE_ENERGIA == 0 {
            return false;
        }
        porta::escrever_u16(energia.pm1a_evento, BOTAO_DE_ENERGIA);
    }
    true
}

/// Em alguns PCs o firmware começa fora do modo ACPI; sem ele, o
/// desligamento pelo ACPI não funciona.
fn ligar_modo_acpi(energia: &crate::acpi::Energia) {
    const SCI_LIGADO: u16 = 1;
    if energia.pm1a_controle == 0 || energia.smi_comando == 0 || energia.acpi_ligar == 0 {
        return;
    }
    // SEGURANÇA: portas informadas pelo FADT; a sequência é a da especificação ACPI.
    unsafe {
        if porta::ler_u16(energia.pm1a_controle) & SCI_LIGADO != 0 {
            return;
        }
        porta::escrever_u8(energia.smi_comando, energia.acpi_ligar);
        for _ in 0..1_000_000 {
            if porta::ler_u16(energia.pm1a_controle) & SCI_LIGADO != 0 {
                return;
            }
            core::hint::spin_loop();
        }
    }
    crate::logln!("Aviso: o firmware não entrou no modo ACPI.");
}

/// Liga a GDT e a TSS do Upaon, a tabela de interrupções, as chamadas de
/// sistema, o controlador de interrupções (8259), o relógio (PIT), o
/// teclado e o mouse PS/2 e a recepção da serial.
pub fn ligar_interrupcoes() {
    gdt::carregar(0);
    idt::carregar();
    chamada::iniciar(0);
    pic::iniciar();
    apic::passar_8259();
    pic::iniciar_relogio(crate::tempo::TIQUES_POR_SEGUNDO as u32);
    teclado::iniciar();
    if teclado::tem_mouse() {
        pic::ligar(12);
    }
    serial::ligar_recepcao();
    // SEGURANÇA: a tabela de interrupções e os controladores já estão
    // prontos para receber interrupções.
    unsafe { core::arch::asm!("sti", options(nomem, nostack)) };
}

pub use cpus::MAX_CPUS;

/// O índice do processador que roda este código (0 é o primeiro).
pub fn cpu_atual() -> usize {
    cpus::atual()
}

/// Quantos processadores estão rodando.
pub fn cpus_ligados() -> usize {
    cpus::ligados()
}

/// Acorda os outros processadores (Etapa 11). Chamar depois de ligar as
/// interrupções e de registrar o processo 0. Devolve quantos estão
/// rodando, contando o primeiro.
pub fn ligar_outros_processadores() -> usize {
    let t = acpi();
    cpus::ligar_outros(&t.ids_apic[..t.quantos_ids])
}

/// Joga fora as traduções de página guardadas neste processador, até as do
/// núcleo.
pub fn limpar_traducoes() {
    mmu::limpar_traducoes();
}

const CR4_SMEP: u64 = 1 << 20;
const CR4_SMAP: u64 = 1 << 21;

/// Liga as proteções do processador que o Upaon usa (seção 5.2 de
/// `docs/05-seguranca.md`) e devolve os nomes das que ficaram ligadas.
///
/// - W^X: as páginas de escrita não executam (bit NX, ligado em `mmu`).
/// - SMEP: o núcleo não executa código de página de programa.
/// - SMAP: o núcleo não lê nem escreve página de programa. O Upaon copia
///   os dados dos programas pelo mapa direto da memória física, nunca pelo
///   endereço do programa, então não precisa de `stac` e `clac`.
pub fn ligar_protecoes() -> alloc::vec::Vec<&'static str> {
    use core::arch::x86_64::{__cpuid, __cpuid_count};
    let mut ligadas = alloc::vec!["W^X (NX)"];
    // `cpuid` existe em todo x86_64 e só lê informações.
    let (maior, recursos) = (__cpuid(0).eax, __cpuid_count(7, 0).ebx);
    if maior < 7 {
        return ligadas;
    }
    let mut cr4: u64;
    // SEGURANÇA: só lê o CR4.
    unsafe { core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack)) };
    if recursos & (1 << 7) != 0 {
        cr4 |= CR4_SMEP;
        ligadas.push("SMEP");
    }
    if recursos & (1 << 20) != 0 {
        cr4 |= CR4_SMAP;
        ligadas.push("SMAP");
    }
    // SEGURANÇA: o núcleo não executa nem acessa páginas de programa pelo
    // endereço do programa (ver acima), então as duas proteções não mudam
    // nada no que ele já faz.
    unsafe { core::arch::asm!("mov cr4, {}", in(reg) cr4, options(nostack)) };
    ligadas
}

/// Um contador que anda sem parar (o TSC), para misturar no sorteio de
/// `chamadas::aleatorio`.
pub fn contador_ciclos() -> u64 {
    // SEGURANÇA: `rdtsc` só lê o contador.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// Os segundos desde 1/1/1970 (UTC) no relógio do PC (o RTC do CMOS),
/// que o firmware deixa em UTC no QEMU.
pub fn relogio() -> Option<u64> {
    use porta::{escrever_u8, ler_u8};
    let ler = |registro: u8| {
        // SEGURANÇA: as portas 0x70 e 0x71 são as do CMOS; só leitura de
        // registros do relógio (o bit 7 de 0x70 mantém a NMI ligada).
        unsafe {
            escrever_u8(0x70, registro);
            ler_u8(0x71)
        }
    };
    // Espera o relógio não estar no meio de uma atualização, e lê duas
    // vezes até dar igual.
    let ler_tudo = || {
        let mut espera = 0;
        while ler(0x0a) & 0x80 != 0 {
            espera += 1;
            if espera > 1_000_000 {
                break;
            }
        }
        [
            ler(0x00),
            ler(0x02),
            ler(0x04),
            ler(0x07),
            ler(0x08),
            ler(0x09),
            ler(0x32),
        ]
    };
    let mut valores = ler_tudo();
    loop {
        let de_novo = ler_tudo();
        if de_novo == valores {
            break;
        }
        valores = de_novo;
    }
    let estado_b = ler(0x0b);
    let bcd = estado_b & 0x04 == 0;
    let num = |v: u8| if bcd { (v & 0x0f) + (v >> 4) * 10 } else { v } as u64;
    let [s, m, h, dia, mes, ano, seculo] = valores;
    let mut hora = num(h & 0x7f);
    if estado_b & 0x02 == 0 && h & 0x80 != 0 {
        // Relógio de 12 horas, depois do meio-dia.
        hora = (hora % 12) + 12;
    }
    let seculo = match num(seculo) {
        19..=21 => num(seculo),
        _ => 20,
    };
    let ano = seculo * 100 + num(ano);
    crate::tempo::segundos_desde_1970(ano, num(mes), num(dia), hora, num(m), num(s))
}

/// Espera a próxima interrupção.
pub fn esperar_interrupcao() {
    // SEGURANÇA: `hlt` só espera a próxima interrupção.
    unsafe { core::arch::asm!("hlt", options(nomem, nostack)) };
}

/// Desliga as interrupções.
pub fn desligar_interrupcoes() {
    // SEGURANÇA: `cli` só mexe no bit de interrupções.
    unsafe { core::arch::asm!("cli", options(nomem, nostack)) };
}

/// Desliga as interrupções e diz se elas estavam ligadas.
pub fn desligar_interrupcoes_salvando() -> bool {
    let flags: u64;
    // SEGURANÇA: lê as flags pela pilha e desliga as interrupções.
    unsafe { core::arch::asm!("pushfq", "pop {}", "cli", out(reg) flags, options(nomem)) };
    flags & (1 << 9) != 0
}

/// Volta as interrupções ao estado guardado por `desligar_interrupcoes_salvando`.
pub fn restaurar_interrupcoes(ligadas: bool) {
    if ligadas {
        // SEGURANÇA: `sti` só liga as interrupções.
        unsafe { core::arch::asm!("sti", options(nomem, nostack)) };
    }
}

/// Desliga as interrupções e deixa o processador parado para sempre.
pub fn parar() -> ! {
    loop {
        // SEGURANÇA: `cli` e `hlt` só param o processador; não leem nem
        // escrevem memória.
        unsafe { core::arch::asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

/// Reinicia pelo registro de reinício do ACPI e, se não der, pelo
/// controlador de teclado (funciona na maioria dos PCs).
pub fn reiniciar() -> ! {
    desligar_interrupcoes();
    // SEGURANÇA: a porta e o valor de reinício vêm do FADT; 0x64 é a porta
    // de comando do controlador de teclado, e 0xFE pede o reinício.
    unsafe {
        if let Some((porta_reinicio, valor)) = ACPI.pegar().and_then(|t| t.energia.reinicio) {
            porta::escrever_u8(porta_reinicio, valor);
        }
        porta::escrever_u8(0x64, 0xFE);
    }
    parar();
}

/// Desliga pelo ACPI: escreve o tipo de sono S5 com o bit SLP_EN nos
/// registros PM1 que o FADT informou.
pub fn desligar() -> ! {
    const SLP_EN: u16 = 1 << 13;
    let energia = ACPI.pegar().map(|t| t.energia).unwrap_or_default();
    match energia.s5 {
        Some((tipo_a, tipo_b)) if energia.pm1a_controle != 0 => {
            desligar_interrupcoes();
            // SEGURANÇA: registros PM1 do FADT; o valor vem do objeto \_S5_.
            unsafe {
                porta::escrever_u16(energia.pm1a_controle, tipo_a << 10 | SLP_EN);
                if energia.pm1b_controle != 0 {
                    porta::escrever_u16(energia.pm1b_controle, tipo_b << 10 | SLP_EN);
                }
            }
        }
        _ => crate::logln!("Este aparelho não informou como desligar (ACPI \\_S5_)."),
    }
    parar();
}
