-- Por qual telefone a mensagem chegou ou saiu. A resposta volta por ele.
ALTER TABLE eventos ADD COLUMN canal_id INTEGER REFERENCES canais_contato (id) ON DELETE SET NULL;
CREATE INDEX eventos_canal ON eventos (canal_id) WHERE canal_id IS NOT NULL;

-- Uma campanha apagada some da tela, mas o que ela enviou continua contando no limite do dia e nos resultados.
ALTER TABLE campanhas ADD COLUMN apagada_em TEXT;

-- O app não compara mais duas primeiras mensagens: a campanha tem uma só, e quem falta receber fica com ela.
ALTER TABLE passos DROP COLUMN texto_b;
ALTER TABLE fila DROP COLUMN versao;
ALTER TABLE campanhas DROP COLUMN comparando_desde;

-- Mensagens que voltaram à fila e continuavam parecendo que estavam saindo.
UPDATE fila SET saida = NULL WHERE estado <> 'aberto';

-- Respostas que o app mandou e o WhatsApp ainda não confirmou. "duvida": não se sabe se saiu, e a pessoa confere.
CREATE TABLE respostas_saindo (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Uma de cada vez por empresa.
    empresa_id INTEGER NOT NULL UNIQUE REFERENCES empresas (id) ON DELETE CASCADE,
    canal_id INTEGER REFERENCES canais_contato (id) ON DELETE SET NULL,
    -- Como fica no histórico, se ela saiu.
    texto TEXT NOT NULL,
    em TEXT NOT NULL,
    estado TEXT NOT NULL DEFAULT 'saindo' CHECK (estado IN ('saindo', 'duvida'))
) STRICT;
CREATE INDEX respostas_saindo_canal ON respostas_saindo (canal_id);

-- Quem escreveu no WhatsApp e não está no cadastro. O texto não fica guardado.
CREATE TABLE numeros_novos (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- O telefone, ou "lid:" e o código interno quando o WhatsApp não informa o telefone. De quem não é cliente, só um código que não volta a ser o número.
    chave TEXT NOT NULL UNIQUE,
    em TEXT NOT NULL,
    ignorado INTEGER NOT NULL DEFAULT 0 CHECK (ignorado IN (0, 1))
) STRICT;
