# Privacidade

O Sondar não tem servidor, conta nem coleta de uso. O cadastro, as conversas e as campanhas ficam no seu computador. Esta
página diz o que sai dele, o que fica guardado e como apagar.

## O que sai do seu computador

| Para quem | O quê | Quando |
|---|---|---|
| Minha Receita | ramo, cidade e CNPJ procurados | ao buscar ou conferir uma empresa, e uma vez por semana nas buscas que você acompanha |
| BrasilAPI | o CNPJ | ao conferir uma empresa, se a Minha Receita não responder |
| Google Maps | ramo e cidade, ou nome da empresa | ao buscar, se estiver ligado, e uma vez por semana nas buscas que você acompanha |
| OpenFreeMap | o seu endereço de internet e o pedaço da cidade que aparece no mapa. Nenhum dado das empresas | ao abrir o mapa, depois de você ligar |
| IBGE | o seu endereço de internet e a cidade da busca. Nenhum dado das empresas | uma vez por cidade, quando você pede as empresas pelo CEP no mapa |
| registro.br | nada seu: é uma visita para saber se a internet está funcionando | quando o site de uma empresa não abre |
| Site da empresa | uma visita à página inicial | ao conferir a empresa |
| WhatsApp | as mensagens e os arquivos que você manda, e os telefones para quem vai escrever | ao enviar. Com o número conectado, o app também fica ligado ao WhatsApp para receber as respostas |
| A empresa da IA que você escolher (de fábrica, a Anthropic) | dados da empresa, Meu negócio, com os exemplos de resposta que você guardou, e, se você permitir, as conversas | só com a IA ligada; o app lista tudo antes |
| GitHub | o seu endereço de internet e a versão do app. Nenhum dado seu ou das empresas | uma vez por dia, para saber se saiu versão nova. Dá para desligar em Configurações |
| Hugging Face | nada seu: é o download do modelo de voz | quando você pede |

Se você deixar **outros programas de IA** consultarem o Sondar, o que cada um lê vai para a empresa de IA que ele usa. Isso vem
desligado, é só leitura e não mostra telefones, e-mails, CNPJ, sócios nem anotações.

## O que fica guardado

Tudo fica em `%LOCALAPPDATA%\MeuCRM`: o banco, os materiais, o login do WhatsApp e as cópias de segurança. O app se chamava
Meu CRM, e a pasta manteve o nome para ninguém perder dados.

- **Essa pasta não tem senha própria.** Quem usar a sua conta do Windows, ou pegar uma cópia de segurança, consegue abrir.
- O app faz uma cópia por dia e guarda as 14 mais novas. Se você escolher uma segunda pasta para elas, use uma que só você abra.
- O login do WhatsApp fica fora das cópias.

## Como apagar tudo

1. Em Configurações, desconecte o WhatsApp.
2. Desinstale o app. Os dados continuam na pasta.
3. Apague `%LOCALAPPDATA%\MeuCRM`.
4. Apague também as cópias e as planilhas exportadas que você guardou em outro lugar.

## De onde vêm as empresas

- **Receita:** o cadastro público de CNPJ, pela [Minha Receita](https://minhareceita.org). Atualiza uma vez por mês.
- **Google Maps:** consulta direta, sem chave. O Google não autoriza esse uso e pode recusar ou mudar o formato. O app se limita
  a 40 consultas por busca e 120 por hora, para na primeira recusa e segue com a Receita. Dá para desligar em Configurações.
- **Sites:** o app abre só a página inicial de cada um, uma vez a cada 30 dias.

## Sua responsabilidade

Telefone de MEI e nome de sócio são dados pessoais, e a LGPD vale para eles. O app registra de onde veio cada empresa e respeita
quem você marcou para não receber mais, mas quem decide para quem escrever é você.

Se um cliente pedir para ser apagado, lembre-se das cópias de segurança e das planilhas exportadas: elas não mudam sozinhas.
