# Measure a change in cost

A plan that changes what `protocol1` or `trace` run says how much time it adds or takes away.
[The benchmarks](../reference/performance.md) describe the shapes and the figures named here.

1. **Leave the machine idle.** Another program changes the medians.

2. **Run the benchmark on the base of the plan and on its tip, in turn, five times each**:

   ```sh
   make bench SIZES="1000 6000"
   ```

   Each run replaces `target/bench/results.json`: copy the file before the next one.

3. **Compare the medians, shape by shape.** The summary of the plan gives the change of each.

4. **Hold the change to the limit**, which the ruling R22 of [the decisions](../decisions.md) sets. It reads:
   - `protocol1` and `trace` at 6,000 writes, and their growth from 1,000;
   - `whole` and `graph` of `fan`.

A change beyond the limit says why, or comes down before the merge.
