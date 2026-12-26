/* Layout do núcleo do Upaon em aarch64.
 * O Limine carrega o núcleo na metade alta do espaço de endereços. O
 * núcleo é PIE: o Limine escolhe um deslocamento sorteado (KASLR) e aplica
 * as relocações de .rela.dyn antes de pular para ele. */
OUTPUT_FORMAT(elf64-littleaarch64)
ENTRY(upaon_entrada_aarch64)

PHDRS
{
    pedidos_limine PT_LOAD;
    text           PT_LOAD;
    rodata         PT_LOAD;
    data           PT_LOAD;
    dinamico       PT_DYNAMIC;
}

SECTIONS
{
    . = 0xffffffff80000000;
    __upaon_inicio = .;

    .pedidos_limine : {
        KEEP(*(.pedidos_limine_inicio))
        KEEP(*(.pedidos_limine))
        KEEP(*(.pedidos_limine_fim))
    } :pedidos_limine

    . = ALIGN(CONSTANT(MAXPAGESIZE));
    __upaon_texto = .;
    .text : { *(.text .text.*) } :text

    . = ALIGN(CONSTANT(MAXPAGESIZE));
    __upaon_leitura = .;
    .rodata : { *(.rodata .rodata.*) } :rodata
    /* O que as relocações mudam no boot fica só para leitura depois. */
    .data.rel.ro : { *(.data.rel.ro .data.rel.ro.*) } :rodata
    .got : { *(.got .got.*) } :rodata
    .dynamic : { *(.dynamic) } :rodata :dinamico
    .rela.dyn : { *(.rela.*) } :rodata
    .dynsym : { *(.dynsym) } :rodata
    .dynstr : { *(.dynstr) } :rodata
    .hash : { *(.hash) } :rodata
    .gnu.hash : { *(.gnu.hash) } :rodata

    . = ALIGN(CONSTANT(MAXPAGESIZE));
    __upaon_dados = .;
    .data : { *(.data .data.*) } :data
    .bss : { *(.bss .bss.*) *(COMMON) } :data

    /* Fim da imagem, arredondado para a página: o gerenciador de memória
     * usa esses símbolos para dar a cada seção a permissão certa. */
    . = ALIGN(4096);
    __upaon_fim = .;

    /DISCARD/ : { *(.eh_frame*) *(.note .note.*) }
}
