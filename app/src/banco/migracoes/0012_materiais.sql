-- O que a pessoa deixa pronto para mandar: um arquivo, um texto (como um link), ou os dois. `quando`: ajuda a IA a escolher.
CREATE TABLE materiais (
    id INTEGER PRIMARY KEY,
    titulo TEXT NOT NULL,
    quando TEXT,
    texto TEXT,
    nome TEXT,
    tipo TEXT,
    bytes BLOB,
    miniatura BLOB,
    CHECK (bytes IS NOT NULL OR texto IS NOT NULL),
    CHECK ((bytes IS NULL) = (nome IS NULL) AND (bytes IS NULL) = (tipo IS NULL))
) STRICT;
-- O arquivo que foi junto de uma mensagem. Ele mesmo fica no WhatsApp: aqui, só o bastante para reconhecer.
CREATE TABLE anexos (
    evento_id INTEGER PRIMARY KEY REFERENCES eventos (id) ON DELETE CASCADE,
    nome TEXT NOT NULL,
    tipo TEXT NOT NULL,
    tamanho INTEGER NOT NULL,
    miniatura BLOB
) STRICT;
