/* Layout de um programa do Upaon em aarch64.
 * O programa é PIE, ligado a partir de abi::memoria::INICIO_PROGRAMA; o
 * núcleo soma um deslocamento sorteado a cada execução (ASLR) e aplica as
 * relocações de .rela.dyn. Cada parte começa numa página nova, para o
 * núcleo dar a permissão certa a cada uma: código (ler e executar),
 * constantes e o que as relocações mudam (só ler, depois das relocações)
 * e dados (ler e escrever). */
OUTPUT_FORMAT(elf64-littleaarch64)
ENTRY(_start)

PHDRS
{
    text   PT_LOAD FLAGS(5);
    rodata PT_LOAD FLAGS(4);
    data   PT_LOAD FLAGS(6);
    dinamico PT_DYNAMIC;
}

SECTIONS
{
    . = 0x400000;
    .text : { *(.text .text.*) } :text

    . = ALIGN(4096);
    .rodata : { *(.rodata .rodata.*) } :rodata
    .data.rel.ro : { *(.data.rel.ro .data.rel.ro.*) } :rodata
    .got : { *(.got .got.*) } :rodata
    .dynamic : { *(.dynamic) } :rodata :dinamico
    .rela.dyn : { *(.rela.*) } :rodata
    .dynsym : { *(.dynsym) } :rodata
    .dynstr : { *(.dynstr) } :rodata
    .hash : { *(.hash) } :rodata
    .gnu.hash : { *(.gnu.hash) } :rodata

    . = ALIGN(4096);
    .data : { *(.data .data.*) } :data
    .bss : { *(.bss .bss.*) *(COMMON) } :data

    /DISCARD/ : { *(.eh_frame*) *(.note .note.*) *(.comment) }
}
