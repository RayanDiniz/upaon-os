/* Layout do núcleo do Upaon em aarch64.
 * O Limine carrega o núcleo na metade alta do espaço de endereços. */
OUTPUT_FORMAT(elf64-littleaarch64)
ENTRY(upaon_entrada_aarch64)

PHDRS
{
    pedidos_limine PT_LOAD;
    text           PT_LOAD;
    rodata         PT_LOAD;
    data           PT_LOAD;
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
