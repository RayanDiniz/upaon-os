#!/bin/sh
# Prepara o git do GitHub Actions para baixar a zinidtech-desenho, que é um
# repositório privado, com a chave só de leitura do segredo
# DESENHO_CHAVE_SSH. Só a zinidtech-desenho passa pela chave; o resto do
# GitHub continua pelo HTTPS de sempre.
set -eu

if [ -z "${DESENHO_CHAVE_SSH:-}" ]; then
    echo "::error::Falta o segredo DESENHO_CHAVE_SSH, a chave só de leitura da zinidtech-desenho (veja docs/22-fontes.md)."
    exit 1
fi

mkdir -p "$HOME/.ssh"
chmod 700 "$HOME/.ssh"
printf '%s\n' "$DESENHO_CHAVE_SSH" > "$HOME/.ssh/desenho"
chmod 600 "$HOME/.ssh/desenho"
# A chave do servidor do GitHub, como o GitHub publica, para não confiar em
# quem responder na primeira vez.
echo "github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl" \
    >> "$HOME/.ssh/known_hosts"
git config --global url."ssh://git@github.com/RayanDiniz/zinidtech-desenho".insteadOf \
    "https://github.com/RayanDiniz/zinidtech-desenho"
git config --global core.sshCommand "ssh -i $HOME/.ssh/desenho -o IdentitiesOnly=yes"
