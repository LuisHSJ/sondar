# Como contribuir

Antes de uma mudança grande, abra uma issue contando o problema. Correções pequenas podem vir direto.

1. Siga o [README](README.md) para rodar pelo código.
2. Rode os testes: `npm run lint` e `npm test` em `interface`, e `cargo test` em `app`.
3. Conte no pull request o que mudou para quem usa e como você conferiu.

## O que o projeto não aceita

- Disfarçar o envio automático ou contornar limites do WhatsApp.
- Enviar para quem pediu para parar.
- IA que responde ou envia sem a pessoa ver.
- Mandar dados para fora do computador sem a pessoa saber antes.
- Coleta de uso.

## Costumes

- Código, comentários e textos em português. Na tela, palavras simples: quem usa não é programador.
- O que passa entre o programa e a interface está em `contrato/ponte.json`, e os dois lados são testados contra ele.
- As migrações do banco que já saíram em uma versão não mudam. Crie outra.
- Só empresas, telefones e conversas inventados nos testes, nas issues e nas telas.
- Ideias de outros projetos entram reescritas, com o crédito em `NOTICE`. Se uma biblioteca nova não trouxer o texto da
  licença, `scripts/licencas.mjs` avisa.

O que você enviar fica sob a mesma licença do projeto, a AGPL-3.0, com a permissão adicional que está em `NOTICE`.
