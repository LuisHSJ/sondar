-- O áudio de uma mensagem. A tabela é também a fila: "baixando" espera o WhatsApp, e "transcrever" espera a vez.
-- `chave`: o que o WhatsApp mandou para baixar o áudio. Sai daqui assim que ele chega. O som sai depois de um tempo, e o texto fica.
CREATE TABLE audios (
    evento_id INTEGER PRIMARY KEY REFERENCES eventos (id) ON DELETE CASCADE,
    estado TEXT NOT NULL CHECK (estado IN ('baixando', 'transcrever', 'pronto', 'falhou')),
    motivo TEXT,
    tentativas INTEGER NOT NULL DEFAULT 0,
    criado_em TEXT NOT NULL,
    chave BLOB,
    som BLOB
) STRICT;
CREATE INDEX audios_estado ON audios (estado) WHERE estado IN ('baixando', 'transcrever');
