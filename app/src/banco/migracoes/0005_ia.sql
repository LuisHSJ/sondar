-- O que a pessoa vende. A IA só pode falar de preço e prazo que estiverem aqui e com permissão.
CREATE TABLE produtos (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    nome TEXT NOT NULL,
    descricao TEXT,
    preco_centavos INTEGER CHECK (preco_centavos >= 0),
    -- O preço é "a partir de".
    a_partir INTEGER NOT NULL DEFAULT 0 CHECK (a_partir IN (0, 1)),
    prazo TEXT,
    citar INTEGER NOT NULL DEFAULT 0 CHECK (citar IN (0, 1))
) STRICT;

-- O que a IA sabe sobre quem escreve, um texto por assunto.
CREATE TABLE conhecimento (
    assunto TEXT PRIMARY KEY NOT NULL CHECK (assunto IN ('pessoa', 'sobre', 'estilo')),
    texto TEXT NOT NULL
) STRICT, WITHOUT ROWID;

-- O texto que a IA entregou e os fatos em que se baseou, em JSON. Continua aqui se a pessoa ajustar a mensagem.
ALTER TABLE fila ADD COLUMN ia TEXT;

CREATE TABLE uso_ia (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    em TEXT NOT NULL,
    tarefa TEXT NOT NULL,
    modelo TEXT NOT NULL,
    lidos INTEGER NOT NULL,
    escritos INTEGER NOT NULL,
    -- Em milionésimos de dólar, a preço de tabela.
    custo INTEGER NOT NULL
) STRICT;
CREATE INDEX uso_ia_em ON uso_ia (em);
