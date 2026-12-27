-- Quando o celular do cliente recebeu a mensagem, e quando ele a leu. Quem desliga a confirmação de leitura nunca aparece como lida.
ALTER TABLE eventos ADD COLUMN entregue_em TEXT;
ALTER TABLE eventos ADD COLUMN lida_em TEXT;

-- Respostas que a pessoa ajustou e quis guardar. A IA imita o jeito delas.
CREATE TABLE exemplos (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    texto TEXT NOT NULL,
    -- Sem acento e sem pontuação, para a mesma resposta não entrar duas vezes.
    normal TEXT NOT NULL UNIQUE
) STRICT;
