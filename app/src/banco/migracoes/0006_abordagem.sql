-- Segunda versão da primeira mensagem, para comparar qual recebe mais respostas.
ALTER TABLE passos ADD COLUMN texto_b TEXT;
ALTER TABLE fila ADD COLUMN versao TEXT CHECK (versao IN ('a', 'b'));

-- "Nosso horário é...": fica no histórico, mas não conta como resposta.
ALTER TABLE eventos ADD COLUMN automatica INTEGER NOT NULL DEFAULT 0 CHECK (automatica IN (0, 1));

-- Mensagens que a janela do WhatsApp já mostrou. Apagar o registro não faz a mensagem voltar.
CREATE TABLE lidas (
    codigo TEXT PRIMARY KEY NOT NULL,
    empresa_id INTEGER NOT NULL REFERENCES empresas (id) ON DELETE CASCADE,
    evento_id INTEGER REFERENCES eventos (id) ON DELETE SET NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX lidas_empresa ON lidas (empresa_id);
CREATE INDEX lidas_evento ON lidas (evento_id);

-- De qual empresa é a conversa que aparece com um nome salvo, e não com o número.
CREATE TABLE conversas (
    nome TEXT PRIMARY KEY NOT NULL,
    empresa_id INTEGER NOT NULL REFERENCES empresas (id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX conversas_empresa ON conversas (empresa_id);
