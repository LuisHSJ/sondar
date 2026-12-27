-- A conversa com o assistente. "Limpar conversa" apaga tudo daqui, com as propostas.
CREATE TABLE assistente (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    quem TEXT NOT NULL CHECK (quem IN ('voce', 'ia')),
    texto TEXT NOT NULL,
    -- A resposta não chegou inteira: `texto` diz o motivo.
    falhou INTEGER NOT NULL DEFAULT 0 CHECK (falhou IN (0, 1)),
    em TEXT NOT NULL
) STRICT;

-- O que a IA quer mudar. Nada acontece até a pessoa aprovar.
CREATE TABLE aprovacoes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Vazio enquanto a IA ainda escreve a resposta.
    mensagem_id INTEGER REFERENCES assistente (id) ON DELETE CASCADE,
    proposta TEXT NOT NULL,
    -- O que a pessoa viu ao decidir, com o antes e o depois.
    cartao TEXT NOT NULL,
    estado TEXT NOT NULL DEFAULT 'pendente' CHECK (estado IN ('pendente', 'aprovada', 'descartada', 'falhou')),
    resultado TEXT,
    -- A IA já soube da decisão.
    avisada INTEGER NOT NULL DEFAULT 0 CHECK (avisada IN (0, 1)),
    em TEXT NOT NULL,
    decidida_em TEXT
) STRICT;
CREATE INDEX aprovacoes_mensagem ON aprovacoes (mensagem_id);
