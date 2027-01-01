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
| Separação núcleo e usuário (EL1 e EL0 no ARM, anéis 0 e 3 no x86_64) | Programa comum não acessa a memória nem as instruções do núcleo |
| Espaço de memória separado por processo | Um programa não lê a memória de outro |
| Páginas W^X (escrita ou execução, nunca as duas), com UXN/PXN no ARM e NX no x86_64 | Código injetado em dados não roda |
| PAN no ARM, SMEP e SMAP no x86_64 (desde a Etapa 7, junto com o W^X) | O núcleo não executa nem lê memória de programa sem querer |
| PAC e BTI, onde o processador tiver | Dificultam ataques que desviam o fluxo do programa |
| Páginas de guarda nas pilhas | Estouro de pilha vira erro, em vez de corromper memória vizinha |
| Conferência de todo ponteiro vindo de chamada de sistema | Programa não engana o núcleo para ler ou escrever onde não devia |
| Endereços aleatórios (ASLR e KASLR) | Ataques que dependem de saber onde o código está ficam difíceis (desde a Etapa 9; ver a [seção 13.5](13-usuarios.md#135-proteções-do-processador)) |

## 5.3 Usuários e permissões

Desde a Etapa 7, quase tudo desta seção existe; os detalhes e o que falta estão no [documento de usuários](13-usuarios.md).

- Modelo Unix, conhecido e testado há décadas: cada arquivo tem dono, grupo e permissões de leitura, escrita e execução para dono, grupo e outros.
- `raiz` (UID 0) é o administrador. Ninguém usa a raiz no dia a dia: o primeiro usuário criado entra no grupo `admin` e usa `elevar <comando>` quando precisa.
- `elevar` pede a senha do próprio usuário, lembra por 5 minutos e registra no diário quem rodou o quê.
- Senhas guardadas só como hash **Argon2** em `/config/senhas`, que só a raiz lê. Login errado várias vezes seguidas faz o sistema esperar cada vez mais.
- Serviços do `farol` rodam com contas próprias sem login (por exemplo, `_rede`), nunca como raiz, a não ser que precisem.
- `/sistema` e `/pacotes` são só leitura para todo mundo; só o `upa` (como raiz) escreve neles.
- Mais adiante: capacidades (dar a um programa só o poder específico que ele precisa, como abrir a porta 80, sem dar raiz inteira).

## 5.4 Apps

- Cada app roda com um usuário próprio do sistema e só enxerga a própria pasta em `/dados/apps/<app>/`.
- O manifesto do app declara as permissões (rede, câmera, microfone, localização, arquivos do usuário). As sensíveis são aprovadas pela pessoa na primeira vez que o app precisa, e podem ser tiradas depois. Desde a Etapa 15, o núcleo garante a internet: um app de fora (um programa com a marca `APP`) só tem os acessos que a pessoa deu, pedidos na tela pelo `vitral` e tirados nas Configurações ([seção 26.8](26-sdk.md#268-as-permissões)).
- Só o `vitral` desenha na tela e só o serviço `entrada` lê toque e teclas. Um app recebe eventos apenas quando está em primeiro plano, o que impede um app escondido de ler o que se digita.
- Câmera e microfone ligados aparecem sempre na barra de status.

## 5.5 Pacotes e atualizações

Resumo do que está no [documento de pacotes](04-pacotes.md):

- Índice do repositório assinado com Ed25519, com o hash de cada pacote.
- Chave raiz fora da internet e chave de publicação com validade de um ano.
- Recusa de índice mais antigo que o atual e aviso de índice vencido.
- Pacotes sem scripts de instalação, só ações declaradas.
- Instalação atômica por gerações, com `upa voltar`.
- `upa verificar` acha arquivos do sistema que foram alterados.
- Falhas nas bibliotecas dos apps: cada `.upa` declara as bibliotecas que leva, o repositório publica a lista assinada de versões com falha, e o `upa atualizar` avisa, tira permissões ou, só numa falha crítica já explorada, bloqueia o app. Os apps da ZinidTech são recompilados sozinhos quando uma biblioteca é corrigida ([seção 4.7](04-pacotes.md#47-falhas-de-segurança-nas-bibliotecas-dos-apps), Etapa 15).

Desde a Etapa 8, quase tudo isso existe com o repositório local: a cadeia de assinaturas, a recusa de índice mais antigo, os pacotes sem scripts, as gerações, o `upa voltar` e o `upa verificar`. Faltam as chaves de verdade fora do computador, o aviso de índice vencido (precisa de um relógio) e as ações declaradas ([documento de pacotes e gerações](14-pacotes-e-geracoes.md)).

## 5.6 Boot

- O gerenciador de boot (`arranque`) só liga um núcleo e um initrd assinados pela cadeia de chaves da ZinidTech, a mesma dos pacotes ([seção 16.3](16-gerenciador-de-boot.md#163-assinatura-do-núcleo)).
- Nos aparelhos: boot verificado, com o `arranque` e o núcleo assinados por uma chave da ZinidTech, onde o firmware permitir (UEFI Secure Boot ou boot verificado do U-Boot). Uma atualização que não liga volta sozinha para a geração anterior.

## 5.7 Como testar a segurança

- Testes automáticos no QEMU em cada PR: um programa comum tenta ler `/config/senhas`, ler memória do núcleo, escrever em `/sistema`, ler os dados de outro app e instalar um pacote adulterado. Todos têm que falhar.
- Fuzzing (testes com entradas aleatórias) do leitor de ELF, do leitor de pacotes e do ext2, que são as partes que leem dados de fora.
