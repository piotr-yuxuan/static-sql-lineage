# The benchmarks

`scripts/bench.py` measures how the time and the memory of the binary grow with its input. To judge a change with
them, see [Measure a change in cost](../how-to/measure-a-change-in-cost.md).

| Command | What it measures | Results |
|---|---|---|
| `make bench` | the synthetic estates, at `SIZES="100 1000 6000"` writes by default | `target/bench/results.json` |
| `make bench-corpora` | the real corpora. It needs the network and duckdb, which `nix develop .#bench` has | `target/bench/corpora.json` |

Each builds the release build first, and prints a line for each figure, then the growth from 1,000 to 6,000 writes.
Neither is part of `make check`. The workflow `bench.yml` runs both, weekly and by hand, and keeps the two files.

## The estates

An estate is written from a seed, and is synthetic. It has three files: `tables.sql`, `writes.sql`, and
`request.json`, which holds the same writes as a request. Every relation has 20 columns, and only the number of
writes grows. The dialect is `tsql` for `wide`, and `duckdb` for the others.

| Shape | Each write |
|---|---|
| `chain` | reads the write before it |
| `fan` | reads the one base relation |
| `ctes` | is a chain of 4 CTEs over an earlier relation |
| `unions` | is a union of 4 branches, each over an earlier relation |
| `mix` | is shaped like a dbt project: staging, then joins of two staging writes, then marts |
| `refused` | is a join `USING` a key, with a subquery that, in about one write in two, reads a column that is not there |
| `wide` | is a star join of eleven dimensions, four through CTEs, under `DISTINCT`, with a `CASE` |

## The corpora

- Microsoft's sql-server-samples, at a pinned commit, in `tsql`;
- the 99 queries of TPC-DS, from the extension of duckdb, as views.

Neither is committed or redistributed.

## The figures

| `way` | What runs |
|---|---|
| `protocol1` | the binary, with `request.json` on standard input |
| `graph`, `lineage` | the command over the scripts |
| `trace`, `uses` | the command from the column `a` of the last write |
| `whole` | `trace` of the last write |

A figure is the median time of five runs, or of three from 6,000 writes on, and their largest peak of resident
memory. A peak near `floor_kib`, the memory that the runner itself had, says little.
