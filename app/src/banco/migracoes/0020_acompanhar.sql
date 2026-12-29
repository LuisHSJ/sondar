-- O app repete esta busca de tempos em tempos e avisa das empresas que ainda não tinham aparecido.
ALTER TABLE buscas ADD COLUMN acompanhada INTEGER NOT NULL DEFAULT 0 CHECK (acompanhada IN (0, 1));
-- A pessoa já olhou as novas. Elas continuam marcadas até a próxima vez que a busca rodar.
ALTER TABLE buscas ADD COLUMN novas_vistas INTEGER NOT NULL DEFAULT 0 CHECK (novas_vistas IN (0, 1));
ALTER TABLE buscas_achados ADD COLUMN nova INTEGER NOT NULL DEFAULT 0 CHECK (nova IN (0, 1));
-- Uma linha da IA sobre a conversa: o que foi combinado e o que falta. Em JSON.
ALTER TABLE empresas ADD COLUMN onde_parou TEXT;
