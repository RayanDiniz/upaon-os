# 20. Som

A parte 4 da Etapa 12 traz o som: o driver do Intel High Definition Audio (HDA), a saída `/disp/som` e o comando `som`.

O HDA é o controlador de som dos PCs. O VirtualBox e o QEMU também imitam um: no VirtualBox, é o controlador de áudio **Intel HD Audio**; no QEMU, `-device intel-hda` com um codec (`hda-duplex` ou `hda-output`).

## 20.1 Como usar

```
som                     # mostra o controlador e a saída escolhida
som teste               # toca um lá (440 Hz) por 2 segundos
som teste 5             # o mesmo, por 5 segundos
som tocar musica.wav    # toca um WAV de 16 bits, com um ou dois canais
```

O `som tocar` aceita WAV em qualquer taxa e leva para 48 kHz.

Um programa também pode escrever direto em `/disp/som`: amostras de 16 bits, com sinal, dois canais intercalados (esquerdo e direito), a 48 kHz. A escrita espera quando o som ainda não tocou o que já foi escrito, então o som sai no ritmo certo. `/info/som` diz qual controlador e qual saída o núcleo escolheu.

## 20.2 O driver

O driver fica em `nucleo/src/drivers/hda.rs`. O controlador conversa com o codec (o chip que tem os conversores e as saídas) por dois anéis na memória: o CORB, com os comandos (os "verbos"), e o RIRB, com as respostas.

Na partida, o driver:

1. reinicia o controlador e procura, nos codecs que responderam, o primeiro com saídas analógicas: num PC, o codec da placa-mãe (Realtek ALC e parecidos) vem junto com o do HDMI, que não tem;
2. no grupo de funções de áudio do codec, pega todas as saídas: o alto-falante, o fone e a saída de linha, deixando de fora as que a configuração do codec diz que não têm ligação física;
3. segue as ligações de cada saída, por misturadores e seletores, até um conversor digital-analógico (DAC): escolhe a entrada certa nos seletores, tira o mudo da entrada usada nos misturadores e do caminho, põe o volume em 3/4, liga a saída (no fone, com o amplificador de fone) e o EAPD, que liga o amplificador externo, onde a saída tem;
4. põe todos os DACs usados na mesma fila. Assim o som sai em todas as saídas ao mesmo tempo, sem a detecção do plugue: num PC de mesa, a caixa de som costuma ficar na saída de linha de trás e o fone na frente (Etapa 12c);
5. prepara uma fila de saída (stream) com um anel de 64 KiB na memória, em 48 kHz, 16 bits e dois canais, dividido em quatro pedaços.

O anel toca sem parar. A escrita em `/disp/som` vai à frente do ponto que o controlador está lendo; a cada tique do relógio, o driver apaga o pedaço que já tocou, e o anel volta ao silêncio quando ninguém escreve. Com o anel cheio, quem escreve espera (`Evento::Som`) até o próximo tique. Como os outros drivers, este não usa interrupções.

## 20.3 Testes

No `cargo xtask testar`, o QEMU tem o `intel-hda` com o `hda-duplex` e grava o som que sai num WAV (`target/upaon/som-<arq>.wav`). Na partida 1, `som` precisa mostrar o Intel HDA e `som teste 1` precisa terminar. Depois que a máquina desliga, o teste lê o WAV e confere que tem perto de 1 segundo de som, perto de 440 Hz.

No `cargo xtask rodar`, o som fica mudo, a não ser que `UPAON_SOM` diga a saída do QEMU: por exemplo, `UPAON_SOM=pa cargo xtask rodar` no Linux com PulseAudio ou PipeWire, ou `UPAON_SOM=coreaudio` no macOS.

## 20.4 Ficou para depois

- Volume e mudo pelo sistema (hoje, o volume fica fixo em 3/4), e um botão na barra de tarefas.
- Mais de um programa tocando ao mesmo tempo (um misturador no núcleo ou num serviço).
- O microfone e a entrada de linha.
- Som pelo USB (fones e placas de som USB) e pela saída HDMI.
- Interrupções, para o som não depender do tique do relógio.
