-- Quem pediu para parar. Só um código do telefone ou e-mail: continua valendo depois de apagar a empresa.
CREATE TABLE bloqueios (
    codigo TEXT PRIMARY KEY NOT NULL,
    em TEXT NOT NULL
) STRICT, WITHOUT ROWID;
-- Entra na conta do código, para ele não ser descoberto testando números.
INSERT INTO configuracoes (chave, valor) VALUES ('sal_bloqueios', json_quote(lower(hex(randomblob(32)))));
ALTER TABLE empresas ADD COLUMN bloqueada_em TEXT;

-- Resposta de cliente fica pendente até ser respondida, adiada com uma tarefa ou encerrada aqui.
ALTER TABLE eventos ADD COLUMN encerrada_em TEXT;

CREATE TABLE campanhas (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    nome TEXT NOT NULL,
    oferta TEXT,
    pausada INTEGER NOT NULL DEFAULT 0 CHECK (pausada IN (0, 1)),
    criada_em TEXT NOT NULL
) STRICT;

-- O primeiro passo é a abordagem. Os outros são os retornos, contados a partir do envio anterior.
CREATE TABLE passos (
    campanha_id INTEGER NOT NULL REFERENCES campanhas (id) ON DELETE CASCADE,
    ordem INTEGER NOT NULL CHECK (ordem >= 1),
    dias INTEGER NOT NULL CHECK (dias >= 0),
    texto TEXT NOT NULL,
    PRIMARY KEY (campanha_id, ordem)
) STRICT, WITHOUT ROWID;

CREATE TABLE fila (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    campanha_id INTEGER NOT NULL REFERENCES campanhas (id) ON DELETE CASCADE,
    empresa_id INTEGER NOT NULL REFERENCES empresas (id) ON DELETE CASCADE,
    passo INTEGER NOT NULL,
    -- Vazio: vale o texto da campanha. Preenchido: a pessoa mudou só este.
    texto TEXT,
    estado TEXT NOT NULL DEFAULT 'rascunho' CHECK (estado IN ('rascunho', 'aberto', 'enviado', 'pulado', 'cancelado')),
    motivo TEXT,
    -- No horário da pessoa. Antes deste dia, não aparece em Hoje.
    dia TEXT NOT NULL,
    canal_id INTEGER REFERENCES canais_contato (id) ON DELETE SET NULL,
    aberto_em TEXT,
    enviado_em TEXT,
    -- Para desfazer um envio marcado por engano.
    evento_id INTEGER REFERENCES eventos (id) ON DELETE SET NULL,
    negocio_id INTEGER REFERENCES negocios (id) ON DELETE SET NULL,
    etapa_anterior INTEGER,
    UNIQUE (campanha_id, empresa_id, passo)
) STRICT;
CREATE INDEX fila_empresa ON fila (empresa_id);
CREATE INDEX fila_pendentes ON fila (dia) WHERE estado IN ('rascunho', 'aberto');
CREATE INDEX fila_enviados ON fila (enviado_em) WHERE estado = 'enviado';
CREATE INDEX fila_canal ON fila (canal_id);
CREATE INDEX fila_evento ON fila (evento_id);
CREATE INDEX fila_negocio ON fila (negocio_id);
