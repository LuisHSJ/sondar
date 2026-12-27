-- Onde a empresa fica, quando a fonte diz. O endereço da Receita não traz a posição.
ALTER TABLE achados ADD COLUMN lat REAL;
ALTER TABLE achados ADD COLUMN lon REAL;

-- Os pontos da cidade que esta busca consultou no Google Maps, na ordem: [{"lat": 0, "lon": 0}].
ALTER TABLE buscas ADD COLUMN areas TEXT NOT NULL DEFAULT '[]';
