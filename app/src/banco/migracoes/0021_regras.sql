-- A tarefa foi criada por uma regra do funil, e não pela pessoa.
ALTER TABLE tarefas ADD COLUMN por_regra INTEGER NOT NULL DEFAULT 0 CHECK (por_regra IN (0, 1));
-- Quando uma regra criou tarefa para este negócio pela última vez. Ela só cria outra se algo acontecer depois.
ALTER TABLE negocios ADD COLUMN regra_em TEXT;
