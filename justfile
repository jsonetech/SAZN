# SAZN corpus pipeline - command surface of SAZN-ORCHESTRATOR (F0-F9).
#
# `just` is not installed on every machine; every recipe maps 1:1 to a cargo
# command you can run by hand. Run ids are directories under sazn-corpus/runs;
# pass `run=<id>` when you need a specific one instead of `latest`.

corpus := "sazn-corpus"
# Local ephemeral PostgreSQL 16 cluster documented in the executive report.
db_url := env_var_or_default("DATABASE_URL", "postgres://postgres@127.0.0.1:55432/sazn_corpus")

default: ci

# ---- Workspace gates -----------------------------------------------------
ci:
    pwsh -File scripts/ci.ps1

# Scoped fmt list (ADR-0015): never `cargo fmt --all` on this machine.
fmt:
    cargo fmt -p sazn-core -p sazn-kkg -p sazn-safety -p sazn-proto -p sazn-receipt -p sazn-server -p sazn-client -p sazn-web -p sazn-nexus -p sazn-mcp -p corpus-extract -p corpus-dedupe -p corpus-chunk -p corpus-vector -p corpus-attest -p corpus-gapscan -p demo-runner -p sazn-rag-eval -p xtask

# ---- F0-F4: bootstrap and harvest ----------------------------------------
f0:
    cargo run -q -p demo-runner -- f0 --sazn . --out {{corpus}}/00_repo

f1:
    cargo run -q -p demo-runner -- f1 --out {{corpus}}/01_env

f2:
    cargo run -q -p demo-runner -- f2 --phase bulk --out {{corpus}}/02_raw --manifest {{corpus}}/manifiesto_fuentes.json --resume

f2-crawl:
    cargo run -q -p demo-runner -- f2 --phase crawl --out {{corpus}}/02_raw --manifest {{corpus}}/manifiesto_fuentes.json --resume

f2-gov:
    cargo run -q -p demo-runner -- f4 --out {{corpus}}/04_enrichment

# ---- F5-F8: processing ---------------------------------------------------
f5 raw="sazn-corpus/02_parsed" out="sazn-corpus/03_normalized":
    cargo run -q -p corpus-extract -- run --input {{raw}} --output {{out}} --run-id local --region latam

f6:
    cargo run -q -p corpus-dedupe -- run --input {{corpus}}/03_normalized/recipes_norm.jsonl --output {{corpus}}/05_dedup

f7:
    cargo run -q -p corpus-chunk -- run --input {{corpus}}/03_normalized/recipes_norm.jsonl --safety {{corpus}}/03_normalized/safety_facts.jsonl --clusters {{corpus}}/05_dedup/dedupe_results.jsonl --output {{corpus}}/08_rag
    cargo run -q -p corpus-vector -- index --chunks {{corpus}}/08_rag/chunks_rag.jsonl --recipes {{corpus}}/03_normalized/recipes_norm.jsonl --database-url {{db_url}}

f8 raw="sazn-corpus/02_parsed":
    cargo run -q -p demo-runner -- pipeline --raw {{raw}} --manifest {{corpus}}/manifiesto_fuentes.json --out {{corpus}}/runs --database-url {{db_url}}

# ---- F9 and evaluation ---------------------------------------------------
f9 run="latest":
    cargo run -q -p corpus-gapscan -- scan --coverage {{corpus}}/runs/{{run}}/08_publication/informe_cobertura_por_pais.csv --tiers {{corpus}}/manifiesto_fuentes.json --output {{corpus}}/09_gapscan --postres-gap --poco-conocidos-gap --seguridad-gap

golden region="LATAM":
    cargo run -q -p sazn-rag-eval -- generate --region {{region}} --out {{corpus}}/eval/golden/{{region}}.500.jsonl
    cargo run -q -p sazn-rag-eval -- validate --file {{corpus}}/eval/golden/{{region}}.500.jsonl --region {{region}}

eval run="latest" region="latam":
    cargo run -q -p sazn-rag-eval -- evaluate --golden {{corpus}}/eval/golden/{{region}}.500.jsonl --index {{corpus}}/runs/{{run}}/07_rag/chunks_rag.jsonl --out {{corpus}}/eval/results/{{region}}

eval-pg run="latest" region="latam":
    cargo run -q -p sazn-rag-eval -- evaluate --golden {{corpus}}/eval/golden/{{region}}.500.jsonl --retriever pg --embed hash --database-url {{db_url}} --out {{corpus}}/eval/results/{{region}}-pg

# ---- Attestation and release --------------------------------------------
attest-dry-run run="latest":
    cargo run -q -p corpus-attest -- run --seeds {{corpus}}/runs/{{run}}/05_normalized/stage_inputs.jsonl --sessions {{corpus}}/sessions_export.jsonl --db {{corpus}}/runs/{{run}}/attestations.jsonl --out {{corpus}}/runs/{{run}}/staging --kind safety

attest-seal run="latest":
    cargo run -q -p corpus-attest -- run --seeds {{corpus}}/runs/{{run}}/05_normalized/stage_inputs.jsonl --sessions {{corpus}}/sessions_export.jsonl --db {{corpus}}/runs/{{run}}/attestations.jsonl --out {{corpus}}/runs/{{run}}/staging --kind safety --seal --fail-fast

release run="latest":
    cargo run -q -p demo-runner -- release --run {{corpus}}/runs/{{run}} --run-id {{run}}

# ---- Database ------------------------------------------------------------
db-reset:
    psql "{{db_url}}" -c "DROP SCHEMA public CASCADE; CREATE SCHEMA public;"

prepare:
    @echo "No sqlx offline metadata needed: the corpus crates use runtime-checked queries only."
