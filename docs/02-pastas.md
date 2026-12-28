# 2. Estrutura de pastas

São duas estruturas diferentes: a deste repositório (onde o código vive) e a do sistema instalado (o que aparece quando o Upaon liga).

## 2.1 Este repositório

```
upaon-os/
├── README.md
├── Cargo.toml               # workspace Rust com todos os pacotes abaixo
├── rust-toolchain.toml      # versão fixa do Rust
├── docs/                    # este plano, a documentação de cada parte e o símbolo (docs/imagens)
├── nucleo/                  # o núcleo (kernel)
│   └── src/
│       ├── arq/aarch64/     # o que depende do processador ARM
│       ├── arq/x86_64/      # o que depende do processador x86_64
│       ├── dt/              # árvore de dispositivos (ARM)
│       ├── acpi/            # tabelas ACPI e PCI (x86_64)
│       ├── hal/             # interfaces de tela, toque, teclas, áudio, energia
│       ├── console/  mem/  tempo/  proc/  chamadas/
│       ├── arquivos/  drivers/  rede/  energia/  seguranca/
│       └── main.rs
├── libs/
│   ├── abi/                 # números das chamadas e mapa da memória, iguais no núcleo e nos programas
│   ├── libupaon/            # chamadas de sistema e base para os programas
│   ├── libupa/              # formato dos pacotes .upa, assinaturas e dependências
│   ├── libcontas/           # contas, grupos, senhas (Argon2) e o elevar.toml
│   ├── libhttp/             # HTTP e HTTPS (TLS 1.3 do rustls) para o baixar e o upa
│   ├── libupa/              # leitura, conferência e instalação de pacotes .upa
│   ├── libterminal/         # cores, edição de linha e tabelas no terminal
│   ├── libtela/             # botões, listas, texto e animações para apps gráficos
│   └── libdriver/           # interface estável entre drivers e núcleo
├── sistema/                 # programas que rodam dentro do Upaon
│   ├── farol/               # processo inicial e gerenciador de serviços
│   ├── login/               # pede usuário e senha e abre o shell da conta
│   ├── elevar/              # roda um comando como raiz, se /config/elevar.toml deixar
│   ├── senha/               # troca a senha
│   ├── mare/                # o shell
│   ├── base/                # comandos básicos num binário só (ls, cp, cat...)
│   ├── upa/                 # gerenciador de pacotes
│   ├── diario/              # registro de eventos (logs)
│   ├── cais/                # recebe o ponte shell pela rede (os comandos de rede estão no base)
│   ├── contas/              # usuários e grupos
│   ├── editar/              # editor de texto
│   ├── vitral/              # compositor e área de trabalho: janelas, barra de tarefas, menu
│   ├── entrada/             # toque, botões e controle remoto viram eventos comuns
│   ├── som/                 # o comando som: a saída de som, um tom de teste e WAV
│   ├── energia/             # bateria, suspensão e brilho
│   └── arquipelago/         # integração entre aparelhos do mesmo usuário
├── apps/                    # apps gráficos feitos com a libtela (a calculadora e o terminal)
├── drivers/                 # drivers grandes que rodam como processos isolados (GPU, Wi-Fi)
├── edicoes/
│   ├── movel/               # tela inicial de toque, barra de status, sensores
│   ├── tv/                  # interface de 10 pés e serviço de controle remoto
│   ├── desktop/             # área de trabalho com janelas e barra de tarefas
│   ├── tablet/              # tela grande de toque, dois apps lado a lado
│   └── relogio/             # mostradores e notificações
├── pacotes/
│   └── receitas/            # uma receita por pacote (como compilar e o que instalar)
├── imagem/
│   ├── limine.conf          # configuração do boot
│   └── raiz/                # arquivos fixos que vão para o sistema (configurações padrão)
├── ferramentas/             # programas que rodam no computador de desenvolvimento
│   ├── xtask/               # compilar, montar a imagem, abrir o QEMU, testar
│   ├── ponte/               # shell remoto e instalação num aparelho real (como o adb)
│   └── upa-assinar/         # assinar pacotes e o índice do repositório
├── pacotes/receitas/        # como montar cada pacote .upa (cargo xtask empacotar)
└── .github/workflows/       # compilação, testes no QEMU e publicação de pacotes
```

## 2.2 O sistema instalado

O Upaon não segue a árvore do Linux (`/usr`, `/etc`, `/var`). A ideia é que cada pasta tenha um nome que diga o que tem dentro, e que a parte do sistema seja separada do que o usuário muda.

```
/
├── boot/                    # partição EFI: o arranque, o Limine (reserva) e o núcleo da imagem
├── sistema/                 # só leitura no uso normal; quem mexe é o upa
│   ├── atual -> geracoes/7  # a geração em uso
│   └── geracoes/
│       ├── 6/               # geração anterior, para voltar se algo der errado
│       └── 7/
│           ├── bin/         # links para os programas dos pacotes instalados
│           ├── lib/
│           └── dados/       # arquivos compartilhados (fontes/, ajuda dos comandos)
├── pacotes/                 # cada pacote instalado, numa pasta por versão
│   ├── mare/1.2.0/
│   ├── base/0.4.1/
│   └── editar/0.2.0/
├── config/                  # configurações do sistema (equivale ao /etc)
│   ├── farol/               # serviços que ligam com o sistema
│   ├── rede.toml
│   ├── upa/
│   │   ├── repositorios.toml
│   │   └── chaves/          # chaves públicas confiáveis
│   ├── contas.toml          # usuários e grupos
│   ├── senhas               # hashes Argon2, só a conta raiz lê
│   └── elevar.toml          # quem pode rodar comandos como raiz
├── estado/                  # o que muda enquanto o sistema roda (equivale ao /var)
│   ├── diario/              # registros de eventos
│   ├── upa/                 # banco de pacotes instalados e cache de downloads
│   └── servicos/            # dados dos serviços
├── apps/                    # apps instalados, um por pasta
│   └── zinidtech.calculadora/
├── dados/
│   └── apps/<app>/          # dados de cada app; só o usuário daquele app lê
├── usuarios/                # pastas pessoais (fotos, músicas, downloads)
│   └── rayan/
├── raiz/                    # pasta pessoal da conta raiz (administrador)
├── temp/                    # arquivos temporários, apagados ao desligar (fica na RAM)
├── disp/                    # dispositivos: armazenamento0, tela0, toque0, teclas0, audio0, serial0, nulo, aleatorio
├── info/                    # informações vivas do sistema, geradas pelo núcleo
│   ├── processos/<pid>/     # nome, usuário, memória, estado
│   ├── memoria
│   ├── nucleo               # versão e opções de boot
│   └── dispositivos
└── montar/                  # cartões SD e pendrives montados
```

Desde a Etapa 4, uma parte disso já existe, na memória, e desde a Etapa 5 `/usuarios` fica no disco de dados (um `ext2`, montado pelo `farol`; ver o [documento de disco e editor](11-disco-e-editor.md)): `/sistema/atual/bin` com os programas do initrd, `/config/farol`, `/estado/diario` e `/estado/servicos`, `/temp`, `/usuarios`, `/raiz`, `/info` (com `diario`, `memoria`, `nucleo`, `tempo` e `processos/<pid>/{nome,estado,pai,usuario}`) e `/disp` (com `console` e `nulo` e, desde a Etapa 11, os discos e as partições, como `disco0` e `disco0p3`, só para a raiz). Detalhes no [documento de arquivos e shell](10-arquivos-e-shell.md).

Desde a Etapa 8, o sistema fica instalado no disco, com gerações de verdade: o disco de dados é montado em `/disco`, e as pastas `usuarios`, `config`, `pacotes` e `sistema` dele são ligadas em `/usuarios`, `/config`, `/pacotes` e `/sistema`; a geração em uso é ligada em `/sistema/atual`, e `/sistema/geracao` guarda o número dela (no lugar do link `atual -> geracoes/7` do desenho acima, porque o Upaon ainda não tem links simbólicos). `/estado`, `/temp` e `/raiz` continuam na memória. Detalhes no [documento de pacotes e gerações](14-pacotes-e-geracoes.md).

### Gerações: por que o sistema fica em `/sistema/geracoes`

Toda vez que o `upa` instala, remove ou atualiza algo, ele monta uma geração nova ao lado da atual, com links para as versões certas em `/pacotes`. Só no fim ele troca o link `/sistema/atual` de uma vez.

- Se a energia cair no meio, o sistema continua na geração anterior, inteira.
- `upa voltar` troca o link de volta. O menu do gerenciador de boot também lista as gerações, para voltar mesmo se o sistema não ligar, e uma geração que não liga três vezes seguidas volta sozinha para a anterior ([gerenciador de boot](16-gerenciador-de-boot.md)).
- Duas versões do mesmo pacote podem estar no disco ao mesmo tempo sem conflito.

O caminho de busca de programas (`CAMINHO`, equivalente ao `PATH`) é `/sistema/atual/bin`, mais `~/bin` para programas do próprio usuário.

### Nomes

- Pastas em português, sem acentos, para não dar problema em scripts e em teclados sem acentuação.
- Os comandos básicos mantêm os nomes do Unix (`ls`, `cd`, `cp`). Quem já usou Linux se sente em casa, e qualquer tutorial serve. As ferramentas próprias do Upaon têm nomes próprios e subcomandos em português (`upa instalar`, `farol iniciar`). Detalhes no [documento de comandos](03-comandos.md).
- Sistemas de arquivos: FAT32 na partição de boot (exigência do UEFI e do Raspberry Pi) e ext2 na partição do sistema, porque é simples, bem documentado e dá para inspecionar a imagem a partir do Linux durante o desenvolvimento. Um sistema de arquivos próprio pode vir depois.
