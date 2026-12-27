-- Datas com hora ficam em UTC (RFC 3339). Dias e horas de tarefas ficam no horário da pessoa.

CREATE TABLE empresas (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    nome TEXT NOT NULL,
    -- Minúsculo e sem acento, para achar repetidas e ordenar.
    nome_normal TEXT NOT NULL,
    razao_social TEXT,
    -- Texto porque o CNPJ pode ter letras.
    cnpj TEXT UNIQUE CHECK (length(cnpj) = 14),
    atividade TEXT,
    cidade TEXT,
    uf TEXT CHECK (length(uf) = 2),
    endereco TEXT,
    site TEXT,
    criada_em TEXT NOT NULL,
    atualizada_em TEXT NOT NULL
) STRICT;
CREATE INDEX empresas_nome ON empresas (nome_normal);

CREATE TABLE origens (
    id INTEGER PRIMARY KEY,
    empresa_id INTEGER NOT NULL REFERENCES empresas (id) ON DELETE CASCADE,
    fonte TEXT NOT NULL CHECK (fonte IN ('manual', 'planilha')),
    detalhe TEXT,
    em TEXT NOT NULL
) STRICT;
CREATE INDEX origens_empresa ON origens (empresa_id);

CREATE TABLE contatos (
    id INTEGER PRIMARY KEY,
    empresa_id INTEGER NOT NULL REFERENCES empresas (id) ON DELETE CASCADE,
    nome TEXT NOT NULL,
    cargo TEXT
) STRICT;
CREATE INDEX contatos_empresa ON contatos (empresa_id);

CREATE TABLE canais_contato (
    id INTEGER PRIMARY KEY,
    empresa_id INTEGER NOT NULL REFERENCES empresas (id) ON DELETE CASCADE,
    -- Vazio quando o canal é da empresa, e não de uma pessoa.
    contato_id INTEGER REFERENCES contatos (id) ON DELETE CASCADE,
    tipo TEXT NOT NULL CHECK (tipo IN ('telefone', 'email')),
    -- Telefone: só dígitos, com o código do país. E-mail: minúsculo.
    valor TEXT NOT NULL,
    estado TEXT NOT NULL DEFAULT 'provavel' CHECK (estado IN ('provavel', 'confirmado', 'semWhatsapp')),
    UNIQUE (empresa_id, tipo, valor)
) STRICT;
CREATE INDEX canais_valor ON canais_contato (tipo, valor);
CREATE INDEX canais_contato_id ON canais_contato (contato_id);

CREATE TABLE etapas (
    id INTEGER PRIMARY KEY,
    nome TEXT NOT NULL,
    ordem INTEGER NOT NULL
) STRICT;
INSERT INTO etapas (nome, ordem) VALUES
    ('Novo', 0), ('Contato feito', 1), ('Conversando', 2), ('Reunião', 3), ('Proposta', 4);

CREATE TABLE negocios (
    id INTEGER PRIMARY KEY,
    empresa_id INTEGER NOT NULL REFERENCES empresas (id) ON DELETE CASCADE,
    titulo TEXT,
    valor_centavos INTEGER CHECK (valor_centavos >= 0),
    -- Continua guardando a última etapa depois de ganho ou perdido.
    etapa_id INTEGER NOT NULL REFERENCES etapas (id),
    situacao TEXT NOT NULL DEFAULT 'aberto' CHECK (situacao IN ('aberto', 'ganho', 'perdido')),
    motivo_perda TEXT,
    criado_em TEXT NOT NULL,
    etapa_desde TEXT NOT NULL,
    fechado_em TEXT
) STRICT;
CREATE INDEX negocios_empresa ON negocios (empresa_id);
CREATE INDEX negocios_etapa ON negocios (etapa_id);

CREATE TABLE eventos (
    id INTEGER PRIMARY KEY,
    empresa_id INTEGER NOT NULL REFERENCES empresas (id) ON DELETE CASCADE,
    negocio_id INTEGER REFERENCES negocios (id) ON DELETE SET NULL,
    tipo TEXT NOT NULL CHECK (tipo IN (
        'nota', 'ligacao', 'mensagemEnviada', 'mensagemRecebida', 'email', 'reuniao',
        'negocio', 'etapa', 'ganho', 'perdido', 'reaberto', 'juncao'
    )),
    texto TEXT NOT NULL,
    em TEXT NOT NULL
) STRICT;
CREATE INDEX eventos_empresa ON eventos (empresa_id, em);
CREATE INDEX eventos_negocio ON eventos (negocio_id);

CREATE TABLE tarefas (
    id INTEGER PRIMARY KEY,
    empresa_id INTEGER REFERENCES empresas (id) ON DELETE CASCADE,
    titulo TEXT NOT NULL,
    dia TEXT NOT NULL CHECK (dia GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    hora TEXT CHECK (hora GLOB '[0-2][0-9]:[0-5][0-9]'),
    criada_em TEXT NOT NULL,
    concluida_em TEXT
) STRICT;
CREATE INDEX tarefas_empresa ON tarefas (empresa_id);
CREATE INDEX tarefas_pendentes ON tarefas (dia) WHERE concluida_em IS NULL;

-- Uma linha por empresa (rowid = empresas.id), com nome, cidade, atividade, pessoas e e-mails.
CREATE VIRTUAL TABLE empresas_busca USING fts5 (texto, tokenize = 'unicode61 remove_diacritics 2');
CREATE TRIGGER empresas_busca_apagar AFTER DELETE ON empresas BEGIN
    DELETE FROM empresas_busca WHERE rowid = old.id;
END;
