// A conversa com o app (Rust). O formato está em contrato/ponte.json, testado dos dois lados.
import contrato from "../../contrato/ponte.json";

export type TamanhoTexto = "normal" | "grande" | "muitoGrande";
export type Tema = "sistema" | "claro" | "escuro";

export interface GastoIa { pedidos: number; tokens: number }
export type ModeloIa = "haiku" | "sonnet" | "opus";
/** `porUso`: entrou com uma conta que cobra por uso, e não com um plano. */
export type CondicaoIa = "pronto" | "porUso" | "semEntrar" | "naoInstalado" | "comChave" | "semChave" | "chaveRecusada" | "semResposta" | "incompleto";
/** Com qual IA o app fala, e por onde. `chave`: o Claude, cobrado por uso. `compativel`: um servidor que fala como o da OpenAI. */
export type ViaIa = "claudeCode" | "chave" | "codex" | "openai" | "gemini" | "deepseek" | "compativel";

/** A porta por onde outros programas de IA deste computador leem o app. */
export interface ConsultaDeFora { ligada: boolean; endereco: string | null; senha: string | null; erro: string | null; /** O endereço e a senha mudaram: precisa copiar de novo. */ trocada: boolean; ultima: string | null }

/** Quando o Windows avisa de uma tarefa com hora. */
export type AvisoTarefa = "desligado" | "naHora" | "dezMinutos" | "meiaHora" | "umaHora";

export interface Preferencias {
  nomeNegocio: string;
  tema: Tema;
  manterNaBandeja: boolean;
  pastaCopias: string;
  buscarNoMaps: boolean;
  /** Baixa as ruas do OpenFreeMap. Só liga depois de a pessoa ler o que sai do computador. */
  verMapa: boolean;
  limiteDiario: number;
  escreverComIa: boolean;
  /** Manda também a conversa com o cliente. Tem a própria permissão. */
  responderComIa: boolean;
  /** Deixa a IA consultar os dados do app para conversar. Tem a própria permissão. */
  assistenteComIa: boolean;
  /** Outros programas de IA podem ler. Muda só por "consulta.ligar". */
  consultaExterna: boolean;
  viaIa: ViaIa;
  modeloIa: ModeloIa;
  /** O modelo que a pessoa escreveu para cada IA, no lugar do que o app usa. */
  modelosIa: Partial<Record<ViaIa, string>>;
  enderecoIa: string;
  /** Tokens por mês, somando tudo. Zero: sem limite. */
  limiteIa: number;
  /** Dólares por mês, nas que cobram por uso. Zero: sem limite. */
  limiteDolares: number;
  atalho: "desligado" | "ctrlAltR" | "ctrlAltC" | "ctrlShiftF8";
  janelaWhatsapp: boolean;
  tamanhoTexto: TamanhoTexto;
  /** O menu lateral mostra só os ícones. */
  barraRecolhida: boolean;
  avisoTarefa: AvisoTarefa;
  /** Pergunta ao GitHub, uma vez por dia, se saiu versão nova. */
  avisarVersao: boolean;
  /** Quanto a pessoa quer vender por mês, em centavos. Zero: sem meta. */
  metaMes: number;
}

/** `modeloEscrito`: o modelo da IA escolhida, pelo nome. Vazio: o app escolhe. */
export type MudancasDePreferencias = Partial<Omit<Preferencias, "pastaCopias" | "modelosIa"> & { modeloEscrito: string }>;

export interface Mudanca { nome: string; antes: string | null; depois: string }
/** Uma mudança que a IA propôs. O cartão é montado pelo app, com os dados de verdade. */
export interface Aprovacao {
  id: number;
  cartao: { titulo: string; mudancas: Mudanca[]; lista: string[]; aviso: string | null };
  estado: "pendente" | "aprovada" | "descartada" | "falhou";
  resultado: string | null;
}
export interface FalaDoAssistente {
  id: number;
  quem: "voce" | "ia";
  texto: string;
  /** Não é resposta: `texto` diz por que ela não veio inteira. */
  falhou: boolean;
  em: string;
  propostas: Aprovacao[];
}
/** A resposta que está sendo escrita. */
export interface Agora { respondendo: boolean; texto: string; passo: string | null }

export interface Periodo {
  de: string;
  ate: string;
  abordadas: number;
  responderam: number;
  mensagens: number;
  ligacoes: number;
  reunioes: number;
  ganhos: number;
  ganhoCentavos: number;
  perdidos: number;
  tarefasFeitas: number;
}
export interface Semana { passada: Periodo; anterior: Periodo }

/** Até onde chegaram as empresas abordadas no período. */
export interface Caminho { abordadas: number; responderam: number; reuniao: number; compraram: number; vendidoCentavos: number }
export interface Grupo { nome: string; abordadas: number; responderam: number }
export interface PainelDeResultados {
  de: string;
  ate: string;
  /** O dia da primeira mensagem de todas. */
  primeira: string | null;
  caminho: Caminho;
  /** Null quando o período é tudo. */
  anterior: Caminho | null;
  ramos: Grupo[];
  cidades: Grupo[];
  campanhas: Grupo[];
  perdidos: number;
  motivos: { motivo: string | null; vezes: number }[];
  semanas: { segunda: string; abordadas: number }[];
  /** Tudo o que foi ganho desde o dia 1 deste mês, tenha vindo de campanha ou não. */
  vendidoNoMes: number;
}

export interface Copia {
  arquivo: string;
  rotulo: string;
  criadaEm: string;
}

export interface Estado {
  nome: string;
  versao: string;
  pastaDados: string;
  ultimaCopia: Copia | null;
  avisoCopia: string | null;
  preferencias: Preferencias;
  /** O número que recebe tudo, quando o modo de teste está ligado. */
  teste: string | null;
  /** O número da versão mais nova que esta. */
  versaoNova: string | null;
}

export interface DadosEmpresa {
  nome: string;
  razaoSocial: string;
  cnpj: string;
  atividade: string;
  cidade: string;
  uf: string;
  endereco: string;
  site: string;
}

export interface EmpresaNaLista {
  id: number;
  nome: string;
  cidade: string | null;
  uf: string | null;
  atividade: string | null;
  telefone: string | null;
  etapa: string | null;
  proximaTarefa: string | null;
}

export type FiltroEmpresas = "todas" | "semNegocio" | "emAndamento" | "clientes";
export type OrdemEmpresas = "nome" | "cidade" | "etapa" | "proximaTarefa";

export interface Consulta {
  busca: string;
  cidade: string | null;
  filtro: FiltroEmpresas;
  inicio: number;
  limite: number;
  /** Sem isto, por nome. Quem não tem o dado fica sempre no fim. */
  ordem?: OrdemEmpresas;
  descendente?: boolean;
}

export interface Contato {
  id: number;
  nome: string;
  cargo: string | null;
}

export type EstadoCanal = "provavel" | "confirmado" | "semWhatsapp";

export interface Canal {
  id: number;
  contatoId: number | null;
  tipo: "telefone" | "email";
  valor: string;
  estado: EstadoCanal;
}

export type Situacao = "aberto" | "ganho" | "perdido";

export interface Negocio {
  id: number;
  empresaId: number;
  empresa: string;
  titulo: string | null;
  valorCentavos: number | null;
  etapaId: number;
  situacao: Situacao;
  motivoPerda: string | null;
  fechadoEm: string | null;
  paradoHa: number;
  proximaTarefa: string | null;
  /** O dia da próxima mensagem de uma campanha que não está pausada. */
  proximaMensagem: string | null;
  /** O título da próxima tarefa, se foi uma regra que criou. */
  tarefaDaRegra: string | null;
}

export interface Etapa {
  id: number;
  nome: string;
}

export interface Tarefa {
  id: number;
  empresaId: number | null;
  empresa: string | null;
  titulo: string;
  dia: string;
  hora: string | null;
  /** Criada por uma regra do funil. */
  porRegra: boolean;
}

/** O que desfaz o apagar: volta igual, inclusive a data em que foi criada. */
export interface Regra { ligada: boolean; dias: number; tarefa: string }
export type QualRegra = "parado" | "proposta" | "reuniao";
export type Regras = Record<QualRegra, Regra>;
export interface PainelDeRegras {
  regras: Regras;
  /** As empresas que receberiam uma tarefa agora, em cada regra. */
  agora: Record<QualRegra, string[]>;
  temProposta: boolean;
  /** As tarefas criadas por esta mudança. */
  criadas: number[];
}

export type TarefaApagada = Omit<Tarefa, "id" | "empresa"> & { criadaEm: string; concluidaEm: string | null };

export type TipoManual = "nota" | "ligacao" | "mensagemEnviada" | "mensagemRecebida" | "email" | "reuniao";

export interface Evento {
  id: number;
  tipo: TipoManual | "negocio" | "etapa" | "ganho" | "perdido" | "reaberto" | "juncao" | "tarefa";
  texto: string;
  em: string;
  /** Resposta automática do WhatsApp do cliente. */
  automatica: boolean;
  /** A mensagem foi falada. O texto do áudio está em `texto`. */
  audio: AudioDaMensagem | null;
  /** O arquivo que foi junto. */
  anexo: Anexo | null;
  /** Da mensagem enviada pelo app, quando o WhatsApp contou. */
  entregueEm: string | null;
  lidaEm: string | null;
  /** A IA enviou sem ninguém ler antes. */
  porIa: boolean;
}

export interface Anexo {
  nome: string;
  foto: boolean;
  tamanho: number;
  /** Um endereço "data:". */
  miniatura: string | null;
  /** Chegou do WhatsApp. Sem isto, é um arquivo da própria pessoa. */
  recebido: { estado: "esperando" | "baixando" | "pronto" | "falhou"; motivo: string | null } | null;
}

/** Um arquivo que a pessoa escolheu. `dados` e `miniatura` em base64. */
export interface Escolhido {
  nome: string;
  tipo: string;
  dados: string;
  miniatura: string | null;
}

export interface Material {
  id: number;
  titulo: string;
  /** Quando usar: ajuda a IA a escolher. */
  quando: string;
  texto: string;
  /** Sem arquivo, o material é só o texto. */
  arquivo: Anexo | null;
}

export interface AudioDaMensagem {
  estado: "baixando" | "transcrever" | "pronto" | "falhou";
  motivo: string | null;
  temSom: boolean;
  /** Dá para tentar de novo. */
  repete: boolean;
}

/** O que passa os áudios para texto. */
export interface Voz {
  estado: "falta" | "baixando" | "pronto";
  baixados: number;
  bytes: number;
  /** Baixado por este app, e não pelo Entrelinhas. */
  nosso: boolean;
  erro: string | null;
}

export interface Linha {
  texto: string;
  fonte: string | null;
}

/** O que ler antes de abordar. */
export interface Resumo {
  quem: Linha[];
  decide: Linha[];
  presenca: Linha[];
  ganchos: Linha[];
  riscos: Linha[];
}

export interface Ficha {
  id: number;
  /** Desde quando pediu para não receber mensagens. */
  bloqueadaEm: string | null;
  dados: DadosEmpresa;
  origens: { fonte: "manual" | "planilha" | "receita" | "maps"; detalhe: string | null; em: string }[];
  contatos: Contato[];
  canais: Canal[];
  negocios: Negocio[];
  tarefas: Tarefa[];
  /** As que ainda vão mandar mensagem a ela. O id é o da mensagem. */
  campanhas: { id: number; campanha: string; passo: number; passos: number; dia: string; pausada: boolean; aberta: boolean }[];
  eventos: Evento[];
  repetidas: { id: number; nome: string; cidade: string | null; igual: "nome" | "telefone" | "email" }[];
  pesquisa: Achado | null;
  ondeParou: OndeParou | null;
}

/** Uma linha da IA sobre a conversa. */
export interface OndeParou {
  texto: string;
  em: string;
  /** Falso se a conversa mudou depois. */
  atual: boolean;
}

export interface Motivo {
  texto: string;
  pontos: number | null;
}

export interface RespostaDeCliente {
  id: number;
  empresaId: number;
  empresa: string;
  texto: string;
  em: string;
  /** Por onde responder no WhatsApp: o telefone que escreveu, quando se sabe. */
  canalId: number | null;
  telefone: string | null;
  /** A resposta que o app mandou e o WhatsApp ainda não confirmou. `duvida`: a pessoa precisa conferir se saiu. */
  saindo: { id: number; texto: string; em: string; duvida: boolean } | null;
  /** Parece um pedido para não receber mais mensagens. */
  pediuParar: boolean;
  /** O que a IA sugeriu responder. */
  sugestao: Sugestao | null;
  /** Quem escreveu foi um robô. `sugerida`: a opção que parece levar a uma pessoa. `texto`: o que já vem escrito. `botoes`: são botões do WhatsApp. */
  robo: { opcoes: { nome: string; enviar: string }[]; sugerida: number | null; texto: string; botoes: boolean } | null;
  /** Antes era um robô, e quem escreveu agora parece gente. */
  assumiu: boolean;
  /** O modo automático vai responder. Na já respondida: foi ele quem respondeu. */
  daIa: boolean;
  /** Por que o modo automático deixou para a pessoa. */
  passada: string | null;
  /** A pessoa disse que cuida desta conversa. */
  assumida: boolean;
}

/** `aberto`: já foi aberta no WhatsApp e falta a pessoa dizer se enviou. `outras`: empresas com o mesmo telefone. */
export interface Mensagem {
  id: number;
  empresaId: number;
  empresa: string;
  cidade: string | null;
  atividade: string | null;
  campanha: string;
  passo: number;
  passos: number;
  texto: string;
  telefone: string | null;
  outras: number;
  aberto: boolean;
  dia: string;
  nota: number | null;
  motivos: Motivo[];
  /** "ia" continua valendo depois de um ajuste da pessoa. */
  origem: "campanha" | "pessoa" | "ia";
  fatos: Citado[];
  /** Quando a campanha compara duas primeiras mensagens. */
  /** A pessoa leu e deixou o app enviar. */
  aprovada: boolean;
  /** Só com `aberto`, quando foi o app que enviou. */
  saida: "enviando" | "duvida" | null;
  /** Por que o app não envia esta sozinho. `aprovavel`: a pessoa pode aprovar mesmo assim. */
  impedimento: { texto: string; aprovavel: boolean } | null;
}

export interface RitmoDoEnvio {
  /** De segunda a domingo. */
  dias: boolean[];
  de: string;
  ate: string;
  /** Minutos. */
  intervalo: number;
  porDia: number;
  aprovar: boolean;
  /** O número é novo: o limite começa baixo e sobe aos poucos, desde este momento. */
  devagarDesde: string | null;
}

/** O WhatsApp conectado por QR code. */
export interface Aparelho {
  conexao: "desligado" | "conectando" | "esperandoQr" | "qrVenceu" | "conectado" | "semConexao";
  /** SVG. */
  qr: string | null;
  numero: string | null;
  aviso: string | null;
  ajustes: RitmoDoEnvio;
  /** Envia as campanhas sozinho. */
  ligado: boolean;
  /** Por que o envio parou sozinho. */
  travado: string | null;
  /** O que o envio está fazendo, numa frase. */
  agora: string | null;
  /** As mensagens não estão funcionando. Só com o envio automático desligado. */
  alerta: string | null;
  /** Parou porque as mensagens não estão funcionando. Uma por uma, ainda dá para enviar. */
  freio: boolean;
  limiteDeHoje: number;
  /** `agora`: o que a IA está fazendo, só quando ligado. `hoje`: quantas ela já respondeu. */
  modo: ModoAutomatico & { ligado: boolean; desde: string | null; agora: string | null; hoje: number };
}

/** A IA responde aos clientes sem ninguém ler antes. */
export interface ModoAutomatico {
  porConversa: number;
  porDia: number;
  /** Senão, vale o horário do envio das campanhas. */
  aQualquerHora: boolean;
  /** A IA também escreve as mensagens das campanhas. */
  campanhas: boolean;
}

/** Um fato em que a IA se baseou, e onde o app viu. */
export interface Citado {
  texto: string;
  fonte: string;
}

export interface MeuNegocio {
  pessoa: string;
  sobre: string;
  estilo: string;
  produtos: { nome: string; descricao: string; precoCentavos: number | null; aPartir: boolean; prazo: string; citar: boolean }[];
  perguntas: Frequente[];
  /** Respostas da pessoa que a IA imita. */
  exemplos: string[];
}

/** Uma pergunta que os clientes fazem, com a resposta da pessoa. */
export interface Frequente { pergunta: string; resposta: string }

/** O que a IA sugeriu responder a um cliente. */
export interface Sugestao {
  /** Vazio se o app recusou o texto da IA e falta a pessoa decidir. */
  texto: string;
  fatos: Citado[];
  /** `decisao`: depende deste cliente, como um desconto. O resto serve para todos. */
  duvidas: { pergunta: string; decisao: boolean }[];
  parar: boolean;
  decisoes: Frequente[];
  /** O material pronto que a IA quer mandar junto. */
  material: number | null;
  /** O que a IA tinha escrito antes de a pessoa mudar. */
  original: string | null;
}

export interface NoWhatsapp {
  /** A conversa aberta que o app não sabe de qual empresa é. */
  desconhecida: string | null;
  chegaram: { empresaId: number; empresa: string }[];
  /** A página mudou, e o app não consegue mais ler. */
  mudou: boolean;
}

export interface FilaDoDia {
  limite: number;
  enviadas: number;
  prontas: number;
  itens: Mensagem[];
}

/** O primeiro passo é a abordagem. Nos outros, `dias` conta a partir do envio anterior. */
export interface Passo {
  dias: number;
  texto: string;
}

export interface Campanha {
  id: number;
  nome: string;
  oferta: string;
  pausada: boolean;
  passos: Passo[];
  empresas: number;
  abordadas: number;
  responderam: number;
  naFila: number;
}

export interface NaCampanha {
  id: number;
  empresaId: number;
  empresa: string;
  passo: number;
  estado: "rascunho" | "aberto" | "enviado" | "pulado" | "cancelado";
  motivo: string | null;
  dia: string;
  enviadoEm: string | null;
  respondeu: boolean;
  /** O que só a pessoa resolve: dizer se a mensagem saiu, ou dar um número com WhatsApp. */
  pendencia: "confirmar" | "semNumero" | null;
}

export interface Candidata {
  id: number;
  nome: string;
  cidade: string | null;
  atividade: string | null;
  telefone: string;
  outras: number;
  nota: number | null;
  motivos: Motivo[];
}

export interface EtapaBusca {
  estado: "esperando" | "rodando" | "pronta" | "limite" | "parada" | "falhou" | "pulada";
  quantas: number;
  total: number | null;
  mensagem: string | null;
}

/** Um código da Receita, com o exemplo do IBGE em que a palavra aparece. */
export interface Atividade { codigo: string; nome: string; exemplo: string }

export interface Busca {
  id: number;
  ramo: string;
  /** "Goiânia, GO" ou "Brasil inteiro". */
  cidade: string;
  paisInteiro: boolean;
  em: string;
  rodando: boolean;
  andamento: { receita: EtapaBusca; maps: EtapaBusca; sites: EtapaBusca };
  total: number;
  aberturaMaisNova: string | null;
  /** O centro da cidade. */
  centro: Posicao;
  /** Os pontos da cidade que a busca já consultou no Google Maps, na ordem. */
  areas: Posicao[];
  /** O app repete esta busca toda semana. */
  acompanhada: boolean;
  /** As que ainda não tinham aparecido e não foram adicionadas nem descartadas. */
  novas: number;
  novasVistas: boolean;
}

/** Um ponto no mapa, em graus. */
export interface Posicao { lat: number; lon: number }

/** O download dos endereços da cidade no IBGE. `bytes` é zero enquanto o tamanho não chega. */
export interface CepsDaCidade { estado: "falta" | "baixando" | "pronto"; baixados: number; bytes: number; erro: string | null }

/** Quanto cada critério importa na nota: -1 tira pontos, 0 não conta, 1 pouco, 2 normal, 3 muito. */
export interface Pesos {
  semSite: number;
  soRede: number;
  siteRuim: number;
  siteBom: number;
  bemAvaliada: number;
  poucasAvaliacoes: number;
  malAvaliada: number;
  anuncia: number;
  recente: number;
  antiga: number;
  celular: number;
  fixo: number;
  email: number;
}

/** Um ponto de partida para cada tipo de oferta. */
export interface ModeloDaNota { nome: string; pesos: Pesos }

/** Uma empresa no topo da lista, se a nota fosse calculada de outro jeito. `antes` é o lugar dela hoje, a partir de 1. */
export interface PreviaDaNota { id: number; nome: string; nota: number; motivos: Motivo[]; antes: number }

export type FiltroAchados =
  | "todas" | "semSite" | "soRede" | "comProblema" | "poucasAvaliacoes" | "celular" | "recentes30" | "recentes90" | "recentes180" | "semPosicao" | "novas" | "descartadas";

/** Uma empresa que a busca achou. Em `motivos`, pontos nulo quer dizer "não sei". */
export interface Achado {
  id: number;
  empresaId: number | null;
  descartado: boolean;
  nome: string;
  razaoSocial: string | null;
  cnpj: string | null;
  atividade: string | null;
  endereco: string | null;
  cidade: string;
  uf: string;
  telefones: { valor: string; fonte: "receita" | "maps" | "site" }[];
  emails: string[];
  site: string | null;
  rede: string | null;
  naReceita: boolean;
  noMaps: boolean;
  notaGoogle: number | null;
  avaliacoes: number | null;
  abertura: string | null;
  porte: string | null;
  socios: string[];
  situacao: string | null;
  receitaEm: string | null;
  analise: {
    situacao: "noAr" | "foraDoAr" | "estacionado" | "naoVerificado";
    detalhe: string | null;
    seguro: boolean | null;
    celular: boolean | null;
    lento: boolean | null;
    contato: boolean | null;
    anuncios: string | null;
    em: string;
  } | null;
  nota: number;
  motivos: Motivo[];
  talvez: { id: number; nome: string; endereco: string | null } | null;
  posicao: Posicao | null;
  /** A posição é o meio do CEP, e não o lugar que o Google informou. */
  aproximada: boolean;
}

export type Campo =
  | "nome" | "razaoSocial" | "cnpj" | "atividade" | "cidade" | "uf" | "endereco"
  | "site" | "telefone" | "email" | "contato" | "cargo" | "nota";

export interface Arquivo {
  nome: string;
  conteudo: string;
}

export interface ResultadoImportacao {
  novas: number;
  completadas: number;
  iguais: number;
  ignoradas: number;
  avisos: { linha: number; texto: string }[];
}

type Vazio = Record<string, never>;
type PorId = { parametros: { id: number }; resultado: null };

export interface Metodos {
  "app.estado": { parametros: Vazio; resultado: Estado };
  "preferencias.salvar": { parametros: MudancasDePreferencias; resultado: Preferencias };
  "pasta.abrir": { parametros: { qual: "dados" | "copias" | "exportacoes" }; resultado: null };
  "copia.criar": { parametros: Vazio; resultado: Copia };
  "copia.listar": { parametros: Vazio; resultado: Copia[] };
  "copia.restaurar": { parametros: { arquivo: string | null }; resultado: boolean };
  "copia.escolherPasta": { parametros: Vazio; resultado: Estado };
  "dados.exportar": { parametros: Vazio; resultado: null };
  "hoje.abrir": {
    parametros: Vazio;
    resultado: { dia: string; atrasadas: Tarefa[]; hoje: Tarefa[]; proximas: Tarefa[]; /** Depois dos próximos sete dias. */ depois: Tarefa[]; parados: Negocio[]; respostas: RespostaDeCliente[]; /** Quem atendeu foi um robô, e a pessoa escolhe a opção. */ robos: RespostaDeCliente[]; /** A última palavra foi da pessoa: `texto` e `em` são do que ela enviou. */ respondidas: RespostaDeCliente[]; /** Escreveram no WhatsApp e não estão no cadastro. Sem `numero`, o WhatsApp não informou o telefone. */ numerosNovos: { id: number; numero: string | null; em: string }[]; fila: FilaDoDia; /** Das buscas acompanhadas, as que a pessoa ainda não viu. */ empresasNovas: number; semana: Semana | null; whatsapp: NoWhatsapp; aparelho: Aparelho; /** As cópias de segurança estão falhando há dias. */ avisoCopia: string | null };
  };
  "empresas.listar": { parametros: Consulta; resultado: { total: number; itens: EmpresaNaLista[]; cidades: string[] } };
  "empresa.abrir": { parametros: { id: number }; resultado: Ficha };
  "empresa.salvar": {
    parametros: { id: number | null; dados: DadosEmpresa; contato: { nome: string; telefone: string; email: string } | null };
    resultado: number;
  };
  "empresa.apagar": PorId;
  "empresa.juntar": { parametros: { manter: number; remover: number }; resultado: null };
  "empresa.abrirSite": PorId;
  "empresa.bloquear": { parametros: { id: number; bloquear: boolean }; resultado: null };
  "empresa.conferirCnpj": PorId;
  "achar.abrir": { parametros: Vazio; resultado: { buscas: Busca[]; pesos: Pesos; modelos: ModeloDaNota[]; /** Quem aparece primeiro com estes pesos, em uma frase. */ primeiro: string } };
  "achar.opcoes": { parametros: Vazio; resultado: { ramos: string[]; cidades: string[] } };
  /** Os códigos da Receita em que essa palavra aparece. Vazio se o ramo já tem código. */
  "achar.atividades": { parametros: { ramo: string }; resultado: Atividade[] };
  "achar.iniciar": { parametros: { ramo: string; cidade: string; /** Os códigos marcados. Nulo repete os da última vez. */ atividades: string[] | null }; resultado: number };
  "achar.parar": { parametros: Vazio; resultado: null };
  "achar.listar": {
    parametros: { busca: number; texto: string; filtro: FiltroAchados; /** Só as que têm posição. */ noMapa: boolean; /** No mapa, também as do CEP. */ aproximadas: boolean; limite: number };
    resultado: { busca: Busca; total: number; semPosicao: number; /** Quantas só têm a posição do CEP. */ peloCep: number; ceps: CepsDaCidade; itens: Achado[] };
  };
  "achar.baixarCeps": { parametros: { busca: number }; resultado: null };
  "achar.pararCeps": { parametros: Vazio; resultado: null };
  "versao.abrir": { parametros: Vazio; resultado: null };
  "achar.abrirCredito": { parametros: Vazio; resultado: null };
  "achar.adicionar": { parametros: { ids: number[]; porNoFunil: boolean; campanha: number | null }; resultado: { novas: number; jaEstavam: number; naCampanha: number | null } };
  "achar.descartar": { parametros: { ids: number[]; descartar: boolean }; resultado: null };
  "achar.juntar": PorId;
  "achar.separar": PorId;
  "achar.apagarBusca": PorId;
  "achar.acompanhar": { parametros: { id: number; acompanhar: boolean }; resultado: null };
  "achar.verNovas": PorId;
  "achar.salvarPesos": { parametros: { pesos: Pesos }; resultado: null };
  "achar.previaDaNota": { parametros: { busca: number; pesos: Pesos }; resultado: PreviaDaNota[] };
  "achar.abrirLink": { parametros: { id: number; qual: "site" | "rede" | "maps" }; resultado: null };
  "contato.salvar": { parametros: { id: number | null; empresaId: number; nome: string; cargo: string }; resultado: number };
  "contato.apagar": PorId;
  "canal.salvar": {
    parametros: { id: number | null; canal: Omit<Canal, "id"> & { empresaId: number } };
    resultado: null;
  };
  "canal.apagar": PorId;
  "canal.abrir": { parametros: { id: number; como: "whatsapp" | "ligacao" | "email" }; resultado: null };
  "regras.abrir": { parametros: Record<string, never>; resultado: PainelDeRegras };
  /** `desfazer`: tarefas que a mudança anterior criou. */
  "regras.salvar": { parametros: { regras: Regras; desfazer: number[] }; resultado: PainelDeRegras };
  "funil.abrir": { parametros: { situacao: Situacao }; resultado: { etapas: Etapa[]; negocios: Negocio[] } };
  "resultados.abrir": { parametros: { dias: number | null }; resultado: PainelDeResultados };
  "etapas.salvar": { parametros: { etapas: { id: number | null; nome: string }[] }; resultado: null };
  "negocio.salvar": {
    parametros: {
      id: number | null;
      negocio: { empresaId: number; titulo: string; valorCentavos: number | null; etapaId: number | null };
    };
    resultado: number;
  };
  "negocio.mover": { parametros: { id: number; etapaId: number }; resultado: null };
  "negocio.fechar": { parametros: { id: number; ganho: boolean; motivo: string; valorCentavos: number | null; falarEmMeses: number | null }; resultado: null };
  "negocio.reabrir": PorId;
  "negocio.apagar": PorId;
  "evento.registrar": { parametros: { empresaId: number; tipo: TipoManual; texto: string }; resultado: { automatica: boolean } };
  "evento.marcarAutomatica": { parametros: { id: number; automatica: boolean }; resultado: null };
  "captura.sugerir": {
    parametros: { texto: string };
    resultado: {
      empresas: { id: number; nome: string; cidade: string | null; certa: boolean; em: string | null }[];
      telefone: string | null;
      email: string | null;
      automatica: boolean;
    };
  };
  "teste.entrar": { parametros: { numero: string }; resultado: null };
  "teste.sair": { parametros: Vazio; resultado: null };
  "whatsapp.mostrar": { parametros: Vazio; resultado: null };
  "conversa.ligar": { parametros: { nome: string; empresaId: number | null }; resultado: null };
  /** Leva segundos. */
  "empresa.ondeParou": { parametros: { id: number }; resultado: OndeParou };
  "empresa.resumo": { parametros: { id: number }; resultado: Resumo };
  "evento.apagar": PorId;
  "evento.encerrar": { parametros: { id: number; encerrar: boolean }; resultado: null };
  "campanha.listar": { parametros: Vazio; resultado: Campanha[] };
  "campanha.salvar": {
    parametros: { id: number | null; campanha: { nome: string; oferta: string; passos: Passo[] } };
    resultado: number;
  };
  /** Termina a comparação: quem falta recebe a versão escolhida. */
  "campanha.pausar": { parametros: { id: number; pausada: boolean }; resultado: null };
  "campanha.apagar": PorId;
  "campanha.candidatas": {
    parametros: { id: number; texto: string; cidade: string | null; filtro: "novas" | "todas"; semSite: boolean; limite: number };
    resultado: { total: number; semContato: number; itens: Candidata[]; cidades: string[] };
  };
  "campanha.adicionar": { parametros: { id: number; empresas: number[] }; resultado: number };
  "campanha.empresas": { parametros: { id: number }; resultado: NaCampanha[] };
  "fila.escrever": { parametros: { id: number; texto: string }; resultado: null };
  /** A IA escreve no lugar do texto atual. Leva segundos. */
  "fila.gerar": { parametros: { id: number }; resultado: { texto: string; fatos: Citado[] } };
  "fila.abrir": { parametros: { id: number; texto: string }; resultado: null };
  "fila.enviei": PorId;
  /** Verdadeiro se a empresa tem outro número para tentar. */
  "fila.semWhatsapp": { parametros: { id: number }; resultado: boolean };
  "fila.adiar": PorId;
  "fila.pular": PorId;
  "fila.desfazer": PorId;
  "fila.naoSaiu": PorId;
  /** Devolve quantas mudaram: as que têm impedimento ficam de fora. */
  "fila.aprovar": { parametros: { ids: number[]; aprovar: boolean }; resultado: number };
  /** Sai na hora, pelo WhatsApp conectado. Responde quando o WhatsApp confirma. */
  "fila.enviar": { parametros: { id: number; texto: string }; resultado: null };
  "audio.ouvir": { parametros: { id: number }; resultado: string };
  "audio.juntar": { parametros: { empresaId: number; dados: string }; resultado: null };
  "audio.tentar": PorId;
  /** A foto que chegou, num endereço "data:". */
  "arquivo.ver": { parametros: { id: number }; resultado: string };
  /** Guarda na pasta Downloads e abre. Devolve o que dizer, ou `null` se o arquivo ainda vem do WhatsApp. */
  "arquivo.abrir": { parametros: { id: number }; resultado: string | null };
  "voz.situacao": { parametros: Vazio; resultado: Voz };
  "voz.baixar": { parametros: Vazio; resultado: null };
  "voz.parar": { parametros: Vazio; resultado: null };
  "voz.remover": { parametros: Vazio; resultado: null };
  "aparelho.abrir": { parametros: Vazio; resultado: Aparelho };
  "aparelho.conectar": { parametros: Vazio; resultado: null };
  "aparelho.desconectar": { parametros: Vazio; resultado: null };
  "aparelho.ajustar": { parametros: { ajustes: RitmoDoEnvio }; resultado: null };
  "aparelho.ligarEnvio": { parametros: { ligar: boolean }; resultado: null };
  "aparelho.ligarModo": { parametros: { ligar: boolean }; resultado: null };
  "aparelho.ajustarModo": { parametros: { modo: ModoAutomatico }; resultado: null };
  /** A pessoa cuida desta conversa, ou devolve para a IA. */
  "conversa.assumir": { parametros: { empresaId: number; assumir: boolean }; resultado: null };
  "aparelho.entendi": { parametros: Vazio; resultado: null };
  "resposta.gerar": { parametros: { id: number; respostas: (Frequente & { guardar: boolean })[] }; resultado: Sugestao };
  "resposta.escrever": { parametros: { id: number; texto: string }; resultado: null };
  "resposta.abrir": { parametros: { id: number; texto: string }; resultado: null };
  /** `arquivo` e `materialId`: no máximo um dos dois. O texto vira a legenda. */
  "resposta.conferir": { parametros: { id: number; saiu: boolean }; resultado: null };
  /** `empresaId` nulo: não é cliente, e o app não avisa mais. */
  "numero.resolver": { parametros: { id: number; empresaId: number | null }; resultado: null };
  "resposta.enviar": { parametros: { id: number; texto: string; arquivo: Escolhido | null; materialId: number | null }; resultado: null };
  "material.listar": { parametros: Vazio; resultado: Material[] };
  /** Ao editar, `arquivo` nulo mantém o que havia. */
  "material.salvar": { parametros: { id: number | null; material: { titulo: string; quando: string; texto: string; arquivo: Escolhido | null } }; resultado: null };
  "material.apagar": PorId;
  "material.mostrar": PorId;
  "assistente.abrir": { parametros: Vazio; resultado: { mensagens: FalaDoAssistente[]; agora: Agora } };
  "assistente.dizer": { parametros: { texto: string; tela: string; empresaId: number | null }; resultado: null };
  "assistente.parar": { parametros: Vazio; resultado: null };
  "assistente.limpar": { parametros: Vazio; resultado: null };
  "assistente.decidir": { parametros: { id: number; aprovar: boolean }; resultado: Aprovacao };
  "semana.fechar": { parametros: Vazio; resultado: null };
  "consulta.situacao": { parametros: Vazio; resultado: ConsultaDeFora };
  "consulta.ligar": { parametros: { ligada: boolean }; resultado: ConsultaDeFora };
  /** Os programas que tinham a senha antiga deixam de entrar. */
  "consulta.trocar": { parametros: Vazio; resultado: ConsultaDeFora };
  /** Abre a entrada na conta do plano, em uma janela própria. */
  "ia.entrar": { parametros: Vazio; resultado: null };
  "ia.abrirPagina": { parametros: { via: ViaIa; qual: "instalar" | "chaves" }; resultado: null };
  "ia.guardarChave": { parametros: { via: ViaIa; chave: string }; resultado: null };
  "ia.apagarChave": { parametros: { via: ViaIa }; resultado: null };
  "ia.situacao": {
    parametros: Vazio;
    /** `cobrado`: neste mês, em milionésimos de dólar. `chaves`: as IAs com uma chave guardada. */
    resultado: { via: ViaIa; condicao: CondicaoIa; gasto: GastoIa; gastoRespostas: GastoIa; gastoAssistente: GastoIa; cobrado: number; chaves: ViaIa[] };
  };
  "meuNegocio.abrir": { parametros: Vazio; resultado: MeuNegocio };
  "meuNegocio.salvar": { parametros: { negocio: MeuNegocio }; resultado: null };
  "meuNegocio.guardarExemplo": { parametros: { texto: string }; resultado: null };
  "tarefa.salvar": {
    parametros: { id: number | null; empresaId: number | null; titulo: string; dia: string; hora: string | null };
    resultado: null;
  };
  "tarefa.concluir": { parametros: { id: number; feita: boolean }; resultado: null };
  "tarefa.apagar": { parametros: { id: number }; resultado: TarefaApagada };
  "tarefa.voltar": { parametros: { tarefa: TarefaApagada }; resultado: null };
  "importacao.ler": {
    parametros: { arquivo: Arquivo };
    resultado: { colunas: { titulo: string; exemplo: string; campo: Campo | null }[]; linhas: number };
  };
  "importacao.executar": {
    parametros: { arquivo: Arquivo; mapa: (Campo | null)[]; porNoFunil: boolean; confirmar: boolean };
    resultado: ResultadoImportacao;
  };
}

export type Metodo = keyof Metodos;
type Resposta = { id: number; resultado?: unknown; erro?: string };
/** O que o app manda sem ser perguntado. */
export type DoApp = { evento: "mudou" } | { evento: "assistente"; agora: Agora } | { evento: "captura" | "aviso"; texto: string } | { evento: "versao"; nova: string | null };

declare global {
  interface Window {
    ipc?: { postMessage(corpo: string): void };
    __receberDoApp?: (resposta: Resposta | DoApp) => void;
  }
}

const TEMPO_LIMITE = 60_000;
// Esperam a pessoa escolher numa janela do Windows, lidam com muitos dados ou têm limite próprio no app.
const SEM_LIMITE: readonly Metodo[] = ["copia.escolherPasta", "copia.restaurar", "importacao.executar", "dados.exportar", "fila.gerar", "resposta.gerar", "empresa.ondeParou", "fila.enviar", "resposta.enviar", "material.salvar"];
const esperando = new Map<number, (resposta: Resposta) => void>();
let proximo = 1;

window.__receberDoApp = (resposta) => {
  if ("evento" in resposta) {
    if (resposta.evento === "mudou") window.dispatchEvent(new Event("crm:mudou"));
    else window.dispatchEvent(new CustomEvent("crm:app", { detail: resposta }));
    return;
  }
  esperando.get(resposta.id)?.(resposta);
  esperando.delete(resposta.id);
};

export function pedir<M extends Metodo>(metodo: M, parametros: Metodos[M]["parametros"]): Promise<Metodos[M]["resultado"]> {
  const ipc = window.ipc;
  if (!ipc) return Promise.resolve(imitar(metodo, parametros));

  const id = proximo++;
  return new Promise((resolver, rejeitar) => {
    const relogio = SEM_LIMITE.includes(metodo)
      ? undefined
      : setTimeout(() => {
          esperando.delete(id);
          rejeitar(new Error("O app demorou demais para responder."));
        }, TEMPO_LIMITE);
    esperando.set(id, (resposta) => {
      clearTimeout(relogio);
      if (resposta.erro !== undefined) rejeitar(new Error(resposta.erro));
      else resolver(resposta.resultado as Metodos[M]["resultado"]);
    });
    ipc.postMessage(JSON.stringify({ id, metodo, parametros }));
  });
}

// Fora do app (`npm run dev` no navegador), responde com os exemplos do contrato.
let imitadas = contrato["app.estado"].resultado.preferencias as Preferencias;

function imitar<M extends Metodo>(metodo: M, parametros: Metodos[M]["parametros"]): Metodos[M]["resultado"] {
  if (metodo === "preferencias.salvar") {
    imitadas = { ...imitadas, ...(parametros as Partial<Preferencias>) };
    return imitadas as Metodos[M]["resultado"];
  }
  if (metodo === "app.estado") {
    return { ...contrato["app.estado"].resultado, preferencias: imitadas } as Metodos[M]["resultado"];
  }
  return contrato[metodo].resultado as Metodos[M]["resultado"];
}
