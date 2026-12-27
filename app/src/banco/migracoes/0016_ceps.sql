-- O meio de cada CEP, dos endereços do Censo 2022 do IBGE. Só entram os CEPs pequenos o bastante para dizer onde a empresa fica.
CREATE TABLE ceps (
    cep TEXT PRIMARY KEY,
    lat REAL NOT NULL,
    lon REAL NOT NULL,
    -- O mesmo CEP pode aparecer na divisa de duas cidades: vale a que tem mais endereços nele.
    enderecos INTEGER NOT NULL
) WITHOUT ROWID;

-- As cidades que já vieram, pelo código do IBGE.
CREATE TABLE ceps_cidades (cidade INTEGER PRIMARY KEY);
