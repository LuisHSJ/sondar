-- Fotos e documentos que chegaram pelo WhatsApp. O nome e a miniatura ficam em `anexos`.
-- A foto vem sozinha e fica por um tempo. O documento só vem quando a pessoa abre, e vai direto para a pasta Downloads.
-- `chave`: o que o WhatsApp mandou para baixar o arquivo.
CREATE TABLE recebidos (
    evento_id INTEGER PRIMARY KEY REFERENCES eventos (id) ON DELETE CASCADE,
    estado TEXT NOT NULL CHECK (estado IN ('esperando', 'baixando', 'pronto', 'falhou')),
    motivo TEXT,
    tentativas INTEGER NOT NULL DEFAULT 0,
    criado_em TEXT NOT NULL,
    foto INTEGER NOT NULL,
    chave BLOB,
    bytes BLOB
) STRICT;
CREATE INDEX recebidos_estado ON recebidos (estado) WHERE estado = 'baixando';

-- Mudar o texto de uma das versões recomeça a conta: o que foi enviado antes era outra mensagem.
ALTER TABLE campanhas ADD COLUMN comparando_desde TEXT;

-- 1: saiu da conta da pessoa na Anthropic, pela chave de API. 0: coube no plano dela.
ALTER TABLE uso_ia ADD COLUMN cobrado INTEGER NOT NULL DEFAULT 0 CHECK (cobrado IN (0, 1));
