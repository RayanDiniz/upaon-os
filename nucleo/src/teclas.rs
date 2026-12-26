//! O mapa de teclas americano, comum ao teclado PS/2 do PC e ao
//! virtio-keyboard: os códigos de 1 a 57 são os mesmos nos dois (o
//! conjunto 1 do PS/2 e os códigos do `evdev`). O layout ABNT2 entra depois.

/// O caractere da tecla `codigo`, com ou sem Shift.
pub fn traduzir(codigo: u16, shift: bool) -> Option<u8> {
    const NORMAL: &[u8; 58] =
        b"\x00\x1b1234567890-=\x08\tqwertyuiop[]\n\x00asdfghjkl;'`\x00\\zxcvbnm,./\x00*\x00 ";
    const COM_SHIFT: &[u8; 58] =
        b"\x00\x1b!@#$%^&*()_+\x08\tQWERTYUIOP{}\n\x00ASDFGHJKL:\"~\x00|ZXCVBNM<>?\x00*\x00 ";
    let tabela = if shift { COM_SHIFT } else { NORMAL };
    match tabela.get(codigo as usize) {
        Some(0) | None => None,
        Some(&b) => Some(b),
    }
}
