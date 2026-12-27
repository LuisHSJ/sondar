-- O que os clientes perguntam e a pessoa já respondeu uma vez. A IA responde com isto, e só com isto.
CREATE TABLE perguntas (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    pergunta TEXT NOT NULL,
    -- Sem acento e sem pontuação, para a mesma pergunta não entrar duas vezes.
    normal TEXT NOT NULL UNIQUE,
    resposta TEXT NOT NULL
) STRICT;

-- A resposta que a IA sugeriu para uma mensagem recebida, em JSON: texto, fatos, o que falta decidir e o que já foi decidido.
ALTER TABLE eventos ADD COLUMN sugestao TEXT;
