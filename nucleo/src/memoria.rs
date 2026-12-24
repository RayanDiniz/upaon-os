//! Resumo da memória a partir do mapa que o Limine entrega. O gerenciador
//! de memória de verdade chega na Etapa 2.

use limine::memory_map::EntryType;

/// (memória utilizável no total, memória livre agora), em bytes.
pub fn resumo() -> (u64, u64) {
    let Some(mapa) = crate::MAPA_MEMORIA.get_response() else {
        return (0, 0);
    };
    let mut total = 0;
    let mut livre = 0;
    for entrada in mapa.entries() {
        if entrada.entry_type == EntryType::USABLE {
            livre += entrada.length;
            total += entrada.length;
        } else if entrada.entry_type == EntryType::BOOTLOADER_RECLAIMABLE
            || entrada.entry_type == EntryType::EXECUTABLE_AND_MODULES
        {
            total += entrada.length;
        }
    }
    (total, livre)
}
