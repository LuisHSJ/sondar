-- O envio automático. `aprovada_em`: a pessoa leu e deixou o app enviar.
ALTER TABLE fila ADD COLUMN aprovada_em TEXT;
-- Só vale com a mensagem aberta. "enviando": o app mandou e espera a confirmação. "duvida": não se sabe se saiu, e a pessoa confere.
ALTER TABLE fila ADD COLUMN saida TEXT CHECK (saida IN ('enviando', 'duvida'));
