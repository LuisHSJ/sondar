
-- A IA respondeu sem ninguém ler antes.
ALTER TABLE eventos ADD COLUMN por_ia INTEGER NOT NULL DEFAULT 0 CHECK (por_ia IN (0, 1));
ALTER TABLE respostas_saindo ADD COLUMN por_ia INTEGER NOT NULL DEFAULT 0 CHECK (por_ia IN (0, 1));
-- Por que o modo automático deixou esta mensagem para a pessoa.
ALTER TABLE eventos ADD COLUMN passada TEXT;
-- Quantas vezes a IA falhou ao responder esta mensagem.
ALTER TABLE eventos ADD COLUMN falhas_ia INTEGER NOT NULL DEFAULT 0;
-- A pessoa cuida desta conversa, e o modo automático não responde.
ALTER TABLE empresas ADD COLUMN assumida_em TEXT;
