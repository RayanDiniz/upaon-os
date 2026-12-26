//! As arquiteturas que o Upaon suporta e o que muda em cada uma.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arq {
    Aarch64,
    X86_64,
}

impl Arq {
    pub const TODAS: [Arq; 2] = [Arq::Aarch64, Arq::X86_64];
    /// Arquitetura usada quando nenhuma é escolhida em `rodar`.
    pub const PADRAO: Arq = Arq::Aarch64;

    pub fn de_nome(nome: &str) -> Option<Arq> {
        match nome {
            "aarch64" | "arm64" => Some(Arq::Aarch64),
            "x86_64" | "x64" | "amd64" => Some(Arq::X86_64),
            _ => None,
        }
    }

    pub fn nome(self) -> &'static str {
        match self {
            Arq::Aarch64 => "aarch64",
            Arq::X86_64 => "x86_64",
        }
    }

    /// Alvo do Rust para o núcleo.
    pub fn alvo_nucleo(self) -> &'static str {
        match self {
            // Sem ponto flutuante no núcleo, para não ter que salvar os
            // registros de ponto flutuante a cada interrupção.
            Arq::Aarch64 => "aarch64-unknown-none-softfloat",
            Arq::X86_64 => "x86_64-unknown-none",
        }
    }

    /// Nome do programa UEFI do Limine para esta arquitetura.
    /// O alvo do gerenciador de boot (um programa UEFI).
    pub fn alvo_uefi(self) -> &'static str {
        match self {
            Arq::Aarch64 => "aarch64-unknown-uefi",
            Arq::X86_64 => "x86_64-unknown-uefi",
        }
    }

    pub fn efi_limine(self) -> &'static str {
        match self {
            Arq::Aarch64 => "BOOTAA64.EFI",
            Arq::X86_64 => "BOOTX64.EFI",
        }
    }

    pub fn qemu(self) -> &'static str {
        match self {
            Arq::Aarch64 => "qemu-system-aarch64",
            Arq::X86_64 => "qemu-system-x86_64",
        }
    }

    /// Pacotes que instalam o QEMU e o firmware UEFI desta arquitetura.
    pub fn dica_instalacao(self) -> &'static str {
        match self {
            Arq::Aarch64 => {
                "Debian/Ubuntu: apt install qemu-system-arm qemu-efi-aarch64 · \
                 Fedora: dnf install qemu-system-aarch64 edk2-aarch64 · macOS: brew install qemu"
            }
            Arq::X86_64 => {
                "Debian/Ubuntu: apt install qemu-system-x86 ovmf · \
                 Fedora: dnf install qemu-system-x86 edk2-ovmf · macOS: brew install qemu"
            }
        }
    }

    /// Pares (código, variáveis) do firmware UEFI nas instalações comuns.
    pub fn firmware_conhecido(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Arq::Aarch64 => &[
                // Debian e Ubuntu
                (
                    "/usr/share/AAVMF/AAVMF_CODE.fd",
                    "/usr/share/AAVMF/AAVMF_VARS.fd",
                ),
                // Fedora
                (
                    "/usr/share/edk2/aarch64/QEMU_EFI-pflash.raw",
                    "/usr/share/edk2/aarch64/vars-template-pflash.raw",
                ),
                // Arch
                (
                    "/usr/share/edk2/aarch64/QEMU_CODE.fd",
                    "/usr/share/edk2/aarch64/QEMU_VARS.fd",
                ),
                // macOS com Homebrew
                (
                    "/opt/homebrew/share/qemu/edk2-aarch64-code.fd",
                    "/opt/homebrew/share/qemu/edk2-arm-vars.fd",
                ),
                (
                    "/usr/local/share/qemu/edk2-aarch64-code.fd",
                    "/usr/local/share/qemu/edk2-arm-vars.fd",
                ),
            ],
            Arq::X86_64 => &[
                // Debian e Ubuntu
                (
                    "/usr/share/OVMF/OVMF_CODE_4M.fd",
                    "/usr/share/OVMF/OVMF_VARS_4M.fd",
                ),
                (
                    "/usr/share/OVMF/OVMF_CODE.fd",
                    "/usr/share/OVMF/OVMF_VARS.fd",
                ),
                // Fedora
                (
                    "/usr/share/edk2/ovmf/OVMF_CODE.fd",
                    "/usr/share/edk2/ovmf/OVMF_VARS.fd",
                ),
                // Arch
                (
                    "/usr/share/edk2/x64/OVMF_CODE.4m.fd",
                    "/usr/share/edk2/x64/OVMF_VARS.4m.fd",
                ),
                // macOS com Homebrew
                (
                    "/opt/homebrew/share/qemu/edk2-x86_64-code.fd",
                    "/opt/homebrew/share/qemu/edk2-i386-vars.fd",
                ),
                (
                    "/usr/local/share/qemu/edk2-x86_64-code.fd",
                    "/usr/local/share/qemu/edk2-i386-vars.fd",
                ),
            ],
        }
    }

    /// Máquina emulada, sem o firmware e o disco.
    pub fn argumentos_maquina(self) -> &'static [&'static str] {
        match self {
            Arq::Aarch64 => &[
                "-machine",
                // acpi=off: o firmware entrega a árvore de dispositivos, como
                // nos celulares e TVs, em vez das tabelas ACPI de servidor.
                "virt,gic-version=2,acpi=off",
                // Cortex-A76 (ARMv8.2): tem o PAN, que o núcleo liga.
                "-cpu",
                "cortex-a76",
                "-m",
                "512M",
            ],
            // SMEP e SMAP, que o núcleo liga, não vêm no processador padrão.
            Arq::X86_64 => &[
                "-machine",
                "q35",
                "-cpu",
                "qemu64,+smep,+smap",
                "-m",
                "256M",
                // Etapa 11: dois processadores, para os testes passarem pelo
                // agendador com vários processadores.
                "-smp",
                "2",
                // Sem a placa VGA: a tela é a do virtio-gpu.
                "-vga",
                "none",
            ],
        }
    }

    /// Como a imagem de boot entra na máquina emulada.
    pub fn argumentos_disco(self, iso: &str) -> Vec<String> {
        match self {
            // A máquina `virt` não tem leitor de CD; a imagem entra como disco virtio.
            Arq::Aarch64 => vec![
                "-drive".into(),
                format!("if=none,id=boot,format=raw,readonly=on,file={iso}"),
                "-device".into(),
                "virtio-blk-pci,drive=boot".into(),
            ],
            Arq::X86_64 => vec!["-cdrom".into(), iso.into()],
        }
    }
}

impl fmt::Display for Arq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.nome())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_ida_e_volta() {
        for arq in Arq::TODAS {
            assert_eq!(Arq::de_nome(arq.nome()), Some(arq));
        }
        assert_eq!(Arq::de_nome("arm64"), Some(Arq::Aarch64));
        assert_eq!(Arq::de_nome("riscv64"), None);
    }
}
