-- O SQLite não muda um CHECK: a tabela é refeita com as fontes novas.
CREATE TABLE origens_nova (
    id INTEGER PRIMARY KEY,
    empresa_id INTEGER NOT NULL REFERENCES empresas (id) ON DELETE CASCADE,
    fonte TEXT NOT NULL CHECK (fonte IN ('manual', 'planilha', 'receita', 'maps')),
    detalhe TEXT,
    em TEXT NOT NULL
) STRICT;
INSERT INTO origens_nova SELECT id, empresa_id, fonte, detalhe, em FROM origens;
DROP TABLE origens;
ALTER TABLE origens_nova RENAME TO origens;
CREATE INDEX origens_empresa ON origens (empresa_id);

-- Uma linha por ramo e cidade. Buscar de novo atualiza a mesma.
CREATE TABLE buscas (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    chave TEXT NOT NULL UNIQUE,
    ramo TEXT NOT NULL,
    cidade TEXT NOT NULL,
    em TEXT NOT NULL,
    rodando INTEGER NOT NULL DEFAULT 0 CHECK (rodando IN (0, 1)),
    andamento TEXT NOT NULL,
    -- Para não repetir consultas ao Google e respeitar o limite por hora.
    maps_em TEXT,
    maps_consultas INTEGER NOT NULL DEFAULT 0
) STRICT;

-- Empresas encontradas, antes de a pessoa escolher quais quer. Uma linha por empresa, mesmo que várias buscas a achem.
CREATE TABLE achados (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    empresa_id INTEGER REFERENCES empresas (id) ON DELETE CASCADE,
    descartado INTEGER NOT NULL DEFAULT 0 CHECK (descartado IN (0, 1)),
    nome TEXT NOT NULL,
    nome_normal TEXT NOT NULL,
    razao_social TEXT,
    cnpj TEXT UNIQUE,
    maps_id TEXT UNIQUE,
    atividade TEXT,
    endereco TEXT,
    cep TEXT,
    cidade TEXT NOT NULL,
    uf TEXT NOT NULL,
    nota_google REAL,
    avaliacoes INTEGER,
    site TEXT,
    rede TEXT,
    abertura TEXT,
    porte TEXT,
    situacao TEXT,
    socios TEXT NOT NULL DEFAULT '[]',
    emails TEXT NOT NULL DEFAULT '[]',
    receita_em TEXT,
    maps_em TEXT,
    analise TEXT,
    -- O endereço que foi analisado. Se o site mudar, a análise perde a validade.
    analise_site TEXT,
    nota INTEGER NOT NULL DEFAULT 0,
    motivos TEXT NOT NULL DEFAULT '[]',
    problemas INTEGER NOT NULL DEFAULT 0,
    -- Pode ser a mesma empresa que esta outra: a pessoa decide.
    talvez_id INTEGER REFERENCES achados (id) ON DELETE SET NULL
) STRICT;
CREATE INDEX achados_empresa ON achados (empresa_id);
CREATE INDEX achados_cep ON achados (cep);
CREATE INDEX achados_talvez ON achados (talvez_id);

CREATE TABLE achados_telefones (
    achado_id INTEGER NOT NULL REFERENCES achados (id) ON DELETE CASCADE,
    valor TEXT NOT NULL,
    fonte TEXT NOT NULL CHECK (fonte IN ('receita', 'maps', 'site')),
    PRIMARY KEY (achado_id, valor)
) STRICT;
CREATE INDEX achados_telefones_valor ON achados_telefones (valor);

CREATE TABLE buscas_achados (
    busca_id INTEGER NOT NULL REFERENCES buscas (id) ON DELETE CASCADE,
    achado_id INTEGER NOT NULL REFERENCES achados (id) ON DELETE CASCADE,
    PRIMARY KEY (busca_id, achado_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX buscas_achados_achado ON buscas_achados (achado_id);
