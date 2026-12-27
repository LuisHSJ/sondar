# Segurança

Achou uma falha que pode expor dados, contas ou o computador de alguém? **Não abra uma issue pública.** Na página do projeto
no GitHub, entre em **Security** e use **Report a vulnerability**. Só quem mantém o projeto lê.

Conte a versão do app, o que acontece e como repetir. **Não mande dados de clientes**: nem o banco, nem cópias de segurança,
nem telas ou registros com nomes, telefones e conversas. Use o modo de teste e empresas inventadas.

O projeto é mantido por uma pessoa, sem prazo garantido de resposta. A correção sai só para a versão mais recente.

## O que já se sabe

- Os dados e o login do WhatsApp ficam na pasta do usuário do Windows, sem senha própria. Quem usa a mesma conta do
  computador consegue ler.
- As cópias de segurança também não têm senha.
- O instalador não tem assinatura digital. Confira a soma SHA-256 publicada com ele.
