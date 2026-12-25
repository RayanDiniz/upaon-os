//! Camada de hardware: interfaces comuns que os drivers implementam, para o
//! resto do núcleo não depender de um aparelho: o armazenamento (Etapa 5) e
//! as placas de rede (Etapa 6).

pub mod armazenamento;
pub mod rede;
