<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/imagens/simbolo-escuro.svg">
  <img src="docs/imagens/simbolo-claro.svg" alt="" width="72">
</picture>

# Sondar

**Ache as empresas certas. Fale com elas. Saiba o próximo passo.**<br>
Prospecção e CRM para Windows, para quem vende por conta própria, com os dados no seu computador.

[![Testes](https://github.com/LuisHSJ/sondar/actions/workflows/testes.yml/badge.svg)](https://github.com/LuisHSJ/sondar/actions/workflows/testes.yml)
[![Licença: MIT](https://img.shields.io/badge/licença-MIT-1E1E1E)](LICENSE)
![Windows 10 e 11](https://img.shields.io/badge/Windows-10%20e%2011-1E1E1E)

[Instalar](#instalar) · [O que ele faz](#o-que-ele-faz) · [WhatsApp](#whatsapp-leia-antes-de-conectar) · [Privacidade](#privacidade) · [Compilar](#compilar) · [Contribuir](CONTRIBUTING.md)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/imagens/mapa-escuro.png">
  <img src="docs/imagens/mapa-claro.png" alt="Tela Achar empresas: um mapa de Goiânia com a nota de cada dentista e, ao lado, a lista das notas mais altas">
</picture>

<sub>As empresas, os telefones e as conversas das imagens são inventados.</sub>

</div>

## Por que usar

- **Da busca à venda, sem planilha no meio.** A empresa que você achou, a mensagem, a resposta e o negócio ficam na mesma ficha.
- **Sem conta e sem assinatura.** Não há cadastro, servidor do projeto nem coleta de uso.
- **A IA é escolha sua.** Use a que você já tem, ou nenhuma. Ela sugere e você envia, a não ser que você ligue as respostas automáticas.
- **Feito para o Brasil.** Busca no cadastro da Receita, entende CNPJ, MEI e CEP, e não conta feriado nacional como dia de envio.

## O que ele faz

### Acha empresas e diz por quais começar

Escolha um ramo e uma cidade, ou só o ramo para buscar no Brasil inteiro. O ramo pode ser qualquer palavra, como "chicotes elétricos": o app
mostra em quais atividades da Receita ela aparece, e você marca as que interessam. O app junta o cadastro da Receita com o Google Maps, confere o site de cada empresa e dá uma nota de
0 a 100, sempre com o motivo: não tem site, abriu há pouco tempo, tem celular.

Quer continuar de olho? Clique em **Acompanhar**: o app repete a busca uma vez por semana, enquanto estiver aberto, e mostra só as empresas que ainda
não tinham aparecido. Nenhuma entra no cadastro nem recebe mensagem sozinha.

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/imagens/nota-escuro.png">
  <img src="docs/imagens/nota-claro.png" alt="Janela Como a nota é calculada: o peso de cada critério e, ao lado, as empresas que viriam primeiro" width="720">
</picture>
</div>

- **A nota é sua.** Diga o que você vende, mude o peso de cada critério e veja na hora quem subiu e quem desceu.
- Veja em lista ou no mapa, e desenhe uma área para marcar várias empresas de uma vez.
- Já tem uma lista? Importe do Excel ou de um CSV.

### Prepara as mensagens e lembra dos retornos

Uma campanha tem a primeira mensagem e até cinco retornos, cada um no dia que você escolher. O que sai hoje espera em **Hoje**,
pronto para você ler. A empresa respondeu? Os retornos param.

### Junta as conversas num lugar só

Quem está esperando você, o que falta enviar e as tarefas do dia, na mesma tela.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/imagens/hoje-escuro.png">
  <img src="docs/imagens/hoje-claro.png" alt="Tela Hoje: as conversas que esperam resposta e uma sugestão da IA, com a informação em que ela se baseou">
</picture>

- **A sugestão da IA mostra em que se baseou.** Ela usa os preços, os prazos e as respostas que você cadastrou em Meu negócio.
- **O áudio do cliente vira texto** no próprio computador, sem ir para a nuvem.
- **Mudou o texto da IA?** Você pode guardar o seu como exemplo, e as próximas sugestões imitam o seu jeito.
- Com o número conectado, fotos, documentos e materiais prontos saem pelo app, e você vê se a mensagem foi entregue e lida.

### Mostra em que pé está cada venda

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/imagens/funil-escuro.png">
  <img src="docs/imagens/funil-claro.png" alt="Tela Funil: os negócios em cinco etapas, com valor, próxima tarefa e quais estão parados">
</picture>

O funil soma os valores e aponta o que ficou sem próximo passo. Em **Resultados**, você vê quais ramos, cidades e campanhas mais
respondem, e por que os negócios não fecharam. Perdeu uma venda? O app
pode lembrar você de falar de novo daqui a 3 meses, 6 meses ou 1 ano.

### E mais

- **Assistente:** aperte Ctrl+K e pergunte "quem não teve retorno esta semana?". Ele também propõe mudanças no cadastro, e nada muda
  sem o seu ok.
- **Modo de teste:** toda conversa vai para um número seu, para treinar antes de falar com uma empresa.
- **Outros programas de IA:** por MCP, o Claude Code, o Cursor e outros podem consultar as suas vendas, sem mudar nada. Vem desligado.
- **Seus dados saem quando você quiser:** exporta tudo em CSV e JSON, e faz uma cópia de segurança por dia.

## WhatsApp: leia antes de conectar

Existem dois jeitos de enviar, e você escolhe:

| | Você envia | O app envia |
|---|---|---|
| Como funciona | O app abre a conversa com o texto pronto, e você aperta Enviar | Você conecta o número por QR code, e ele envia no seu ritmo |
| De fábrica | Ligado | Desligado |
| Ritmo inicial | 20 mensagens de campanha por dia | 10 por dia, em horário comercial, uma a cada 5 minutos, só as que você aprovou |

> [!WARNING]
> No envio pelo app, **o WhatsApp pode restringir ou bloquear o seu número para sempre**, mesmo com poucas mensagens. A conexão usada
> não é autorizada por ele. Use um número que você possa perder.

O app não esconde que é automático nem tenta enganar o WhatsApp. Se o WhatsApp recusar um envio ou restringir a conta, tudo para até você
religar. O envio automático também para quando quase ninguém responde ou quando várias empresas pedem para parar, e um número novo pode
começar com 3 mensagens por dia. Quando alguém parece pedir para não receber mais, o app avisa, e quem você manda parar não recebe de novo, nem em outro
cadastro com o mesmo telefone, e-mail ou CNPJ.

## IA, se você quiser

| Como ligar | Quanto custa |
|---|---|
| **Pelo seu plano do Claude**, com o Claude Code instalado | Usa a franquia do plano |
| **Pelo seu plano do ChatGPT**, com o Codex instalado | Usa a franquia do plano |
| **Por chave de API** da Anthropic, da OpenAI, do Google (Gemini) ou da DeepSeek | Cada pedido é cobrado na sua conta. O limite começa em 5 dólares por mês, e você pode mudar |
| **Outra, pelo endereço:** OpenRouter, Grok, ou no seu computador, com Ollama e LM Studio | Depende do serviço. No seu computador, nada |

No serviço pelo endereço, o app não sabe quanto você gasta: acompanhe no site dele.

### Respostas automáticas

Vêm desligadas. Com o número conectado, a IA pode responder quem escreve, sem você ler antes. Neste modo:

- Ela usa só o que está em Meu negócio. Desconto, fechamento, reclamação e o que ela não sabe ficam com você, e o app avisa.
- Quem pede para parar recebe uma despedida e nenhuma mensagem depois.
- Se perguntarem, ela diz que é um assistente automático.
- Você escreveu para o cliente pelo celular? Ela sai daquela conversa.
- São até 6 respostas por dia em cada conversa e 60 no total, no horário que você escolher. Você muda esses limites.

A IA erra, e aqui ninguém corrige antes de o cliente ler. Preencha Meu negócio e treine no modo de teste primeiro.

A nota das empresas e as contas dos resultados não usam IA.

## Privacidade

O cadastro e as conversas ficam numa pasta sua do Windows. Para funcionar, o app consulta a Receita, o Google Maps e o site de cada
empresa. A empresa da IA que você escolher só recebe algo se você ligar a IA, e o app mostra antes o que vai.

Dois cuidados: **essa pasta não tem senha própria**, e telefone de MEI e nome de sócio são dados pessoais, protegidos pela LGPD.

O que cada serviço recebe, de onde vêm as empresas e como apagar tudo está em [docs/privacidade.md](docs/privacidade.md).

## Instalar

1. Baixe o instalador na página de [Releases](https://github.com/LuisHSJ/sondar/releases).
2. Abra o arquivo. O programa não tem assinatura digital, então o Windows pode mostrar um aviso: confira se o SHA-256 é o publicado
   junto e, se for, escolha **Mais informações › Executar assim mesmo**.
3. Em **Hoje**, siga os três passos até a primeira mensagem.

Precisa do Windows 10 (1809 ou mais novo) ou 11, de 64 bits. Para transcrever áudios, o app baixa um modelo de voz de 528 MB quando
você pedir.

Se o Controle Inteligente de Aplicativos do Windows bloquear o app, não desligue essa proteção por causa dele.

## Limites conhecidos

- É para uma pessoa em um computador. Não há versão para celular nem para equipe, e os dados de dois computadores não se juntam.
- Só existe para Windows, só em português, e só acha empresas do Brasil.
- O Google não autoriza a consulta direta ao Maps e pode recusar. Quando isso acontece, a busca segue só com a Receita.
- O WhatsApp pode mudar e o envio pelo app parar até sair uma correção. Enviar você mesmo continua funcionando.
- A IA erra. Leia antes de enviar, ou confira depois o que ela respondeu sozinha.
- OpenAI, Gemini, DeepSeek e o plano do ChatGPT ainda não foram testados com contas de verdade. O plano do Claude foi.
- O app avisa quando sai versão nova, mas não se atualiza sozinho. Baixe e instale por cima: os dados continuam.

## Compilar

Precisa de [Rust](https://rustup.rs) 1.95 ou mais novo, [Node.js](https://nodejs.org) 26, WebView2 (já vem no Windows 11) e das
ferramentas de compilação C++ do Visual Studio. A partir da pasta do projeto:

```powershell
cd interface; npm ci; npm run build
cd ../app; cargo run
```

Assim, os dados vão para `%LOCALAPPDATA%\MeuCRM-dev`, separados dos do app instalado.

Para rodar os testes e gerar o instalador, use `./scripts/montar.ps1`, que precisa do PowerShell 7.4 e do
[Inno Setup 6](https://jrsoftware.org/isinfo.php). O arquivo sai em `instalador/saida`.

<details>
<summary><b>Como o projeto é organizado</b></summary>
<br>

| Pasta | O que tem |
|---|---|
| `app/` | O programa, em Rust: banco (SQLite), regras do CRM, consultas à Receita, ao Maps e aos sites, WhatsApp e voz |
| `interface/` | As telas, em React e TypeScript, mostradas numa janela WebView2 |
| `contrato/ponte.json` | O formato da conversa entre os dois, testado de cada lado |
| `instalador/` e `scripts/` | O que gera o arquivo de instalação |
| `docs/` | Privacidade e as imagens desta página |

- Para mexer só na interface, `npm run dev` em `interface` abre tudo no navegador com os exemplos do contrato.
- Para usar outra pasta de dados, defina `CRM_PASTA_DADOS`.
- Para os áudios virarem texto rodando pelo código, use antes `./scripts/voz.ps1`, que monta o programa da transcrição.

</details>

## Contribuir

Erros, ideias e código são bem-vindos: comece pelo [CONTRIBUTING.md](CONTRIBUTING.md). Para falhas de segurança ou de privacidade,
siga o [SECURITY.md](SECURITY.md) em vez de abrir uma issue.

## Créditos e licença

Partes do Sondar vêm do [Entrelinhas](https://github.com/LuisHSJ/entrelinhas), do mesmo autor. As empresas chegam pela
[Minha Receita](https://minhareceita.org), o mapa é do [OpenFreeMap](https://openfreemap.org) com dados do
[OpenStreetMap](https://www.openstreetmap.org/copyright), e a lista completa está em [NOTICE](NOTICE).

O código está sob a licença [MIT](LICENSE): você pode usar, mudar e vender, desde que mantenha o aviso de autoria. O app não tem
ligação com o WhatsApp, o Google, a Receita Federal nem com as empresas de IA.

<p align="center"><sub>Sondar · Saiba com quem falar.</sub></p>
