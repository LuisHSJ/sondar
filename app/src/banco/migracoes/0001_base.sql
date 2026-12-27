-- Configurações do app. Cada valor é um JSON.
CREATE TABLE configuracoes (
    chave TEXT PRIMARY KEY NOT NULL,
    valor TEXT NOT NULL CHECK (json_valid(valor))
) STRICT;
