# 5. Segurança

Segurança no Upaon vem em camadas: a linguagem, o núcleo, os usuários, os pacotes e o boot.

## 5.1 Na linguagem

- Núcleo e programas em Rust, que impede no compilador a maioria dos erros de memória (estouro de buffer, uso de memória já liberada, corrida entre threads).
- Blocos `unsafe` só onde é inevitável, cada um com comentário `// SEGURANÇA:` justificando, e revisados com atenção em cada PR.
- Programas do sistema com `#![forbid(unsafe_code)]` sempre que possível.
- Dependências externas fixadas no `Cargo.lock` e conferidas com `cargo deny` e `cargo audit` no GitHub Actions.

## 5.2 No núcleo

| Proteção | O que impede |
|---|---|
| Separação núcleo e usuário (anéis 0 e 3) | Programa comum não acessa a memória nem as instruções do núcleo |
| Espaço de memória separado por processo | Um programa não lê a memória de outro |
| Páginas W^X (escrita ou execução, nunca as duas) com o bit NX | Código injetado em dados não roda |
| SMEP e SMAP | O núcleo não executa nem lê memória de programa sem querer |
| Páginas de guarda nas pilhas | Estouro de pilha vira erro, em vez de corromper memória vizinha |
| Conferência de todo ponteiro vindo de chamada de sistema | Programa não engana o núcleo para ler ou escrever onde não devia |
| Endereços aleatórios (ASLR e KASLR) | Ataques que dependem de saber onde o código está ficam difíceis (Etapa 9 em diante) |

## 5.3 Usuários e permissões

- Modelo Unix, conhecido e testado há décadas: cada arquivo tem dono, grupo e permissões de leitura, escrita e execução para dono, grupo e outros.
- `raiz` (UID 0) é o administrador. Ninguém usa a raiz no dia a dia: o primeiro usuário criado entra no grupo `admin` e usa `elevar <comando>` quando precisa.
- `elevar` pede a senha do próprio usuário, lembra por 5 minutos e registra no diário quem rodou o quê.
- Senhas guardadas só como hash **Argon2** em `/config/senhas`, que só a raiz lê. Login errado várias vezes seguidas faz o sistema esperar cada vez mais.
- Serviços do `farol` rodam com contas próprias sem login (por exemplo, `_rede`), nunca como raiz, a não ser que precisem.
- `/sistema` e `/pacotes` são só leitura para todo mundo; só o `upa` (como raiz) escreve neles.
- Mais adiante: capacidades (dar a um programa só o poder específico que ele precisa, como abrir a porta 80, sem dar raiz inteira).

## 5.4 Pacotes e atualizações

Resumo do que está no [documento de pacotes](04-pacotes.md):

- Índice do repositório assinado com Ed25519, com o hash de cada pacote.
- Chave raiz fora da internet e chave de publicação com validade de um ano.
- Recusa de índice mais antigo que o atual e aviso de índice vencido.
- Pacotes sem scripts de instalação, só ações declaradas.
- Instalação atômica por gerações, com `upa voltar`.
- `upa verificar` acha arquivos do sistema que foram alterados.

## 5.5 Boot

- O `limine.conf` traz o hash BLAKE2B do núcleo, e o Limine recusa ligar um núcleo diferente.
- Depois da Etapa 10: suporte a Secure Boot, com o Limine e o núcleo assinados por uma chave da ZinidTech que o usuário cadastra no firmware.

## 5.6 Como testar a segurança

- Testes automáticos no QEMU em cada PR: um programa comum tenta ler `/config/senhas`, ler memória do núcleo, escrever em `/sistema` e instalar um pacote adulterado. Todos têm que falhar.
- Fuzzing (testes com entradas aleatórias) do leitor de ELF, do leitor de pacotes e do ext2, que são as partes que leem dados de fora.
