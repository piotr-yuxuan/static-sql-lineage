# Performance

How the binary's time and memory grow with its input. `scripts/bench.py` measures, and says how; R22 of
`docs/decisions.md` sets the limit.

- `make bench`: the synthetic estates, at `SIZES="100 1000 6000"` by default, into `target/bench/results.json`.
- `make bench-corpora`: the real corpora, into `target/bench/corpora.json`. It needs the network, and duckdb: run it
  in `nix develop .#bench`.

Each builds the release build first, and prints a line for each figure, then the growth from 1,000 to 6,000 writes.
Neither is part of `make check`. The workflow `bench.yml` runs both, weekly and by hand, and keeps the two files.

## What is measured

An estate is written from a seed, and is synthetic (R5): `tables.sql`, `writes.sql` and `request.json`, the same
writes as a request. Every relation has 20 columns; only the number of writes grows. Its dialect is `duckdb`, but for
`wide`, in `tsql`.

| Shape | Each write |
|---|---|
| `chain` | reads the write before it |
| `fan` | reads the one base relation |
| `ctes` | a chain of 4 CTEs over an earlier relation |
| `unions` | a union of 4 branches, each over an earlier relation |
| `mix` | shaped like a dbt project: staging, then joins of two staging writes, then marts |
| `refused` | a join `USING` a key, with a subquery that in about one write in two reads a column that is not there |
| `wide` | a star join of eleven dimensions, four through CTEs, under `DISTINCT`, with a `CASE` |

The corpora are Microsoft's sql-server-samples, at a pinned commit, in `tsql`, and the 99 queries of TPC-DS, from
duckdb's own extension, as views. Neither is committed or redistributed.

| `way` | What runs |
|---|---|
| `protocol1` | the binary, `request.json` on standard input |
| `graph`, `lineage` | the command over the scripts |
| `trace`, `uses` | of the column `a` of the last write |
| `whole` | `trace` of the last write |

A figure is the median time of five runs, three from 6,000 writes, and their largest peak of resident memory. A peak
near `floor_kib`, the memory that the runner itself had, says little.

## A plan's change in cost

A plan that changes what `protocol1` or `trace` run measures it on an otherwise idle machine: `make bench SIZES="1000
6000"` on its base and on its tip, five times a side, in turn. Its summary gives, for each shape, the change of the
medians. The limit reads these two ways at 6,000 writes, their growth from 1,000, and `whole` and `graph` of `fan`.
