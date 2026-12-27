-- Só na mudança de etapa que o app fez porque a empresa respondeu: de onde o negócio saiu.
-- Se a resposta era automática, ele volta para lá.
ALTER TABLE eventos ADD COLUMN etapa_anterior INTEGER REFERENCES etapas (id) ON DELETE SET NULL;
