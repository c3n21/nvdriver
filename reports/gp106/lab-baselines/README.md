# GP106 lab report

Run offline against a saved VFIO result directory:

```sh
python3 tools/gp106/lab_report.py RESULTS_DIR --json /tmp/gp106-lab-report.json
```

Stdout is paste-ready Markdown. The optional JSON includes all guest steps,
control command/request pairs and reply details, per-workload sequence diffs,
clock/stress summaries, and bring-up notes with their source filenames. Exit
codes: `0` pass, `1` regression, `2` input/output error.

The default baseline is `rust-tlb611.json` (17 accepted reply differences and
floors of 3600 GFLOPS FP32 and 15 GB/s kernel copy). Use `--baseline FILE` to
select another set of accepted pairs and floors, and `--stock STOCK_CAPTURE_DIR`
to replace the default `~/nvdriver-ref/lab-results/20261204-221741-stock-capture`.
Control comparison uses the first reply for each command and 32-byte request
prefix. A missing pair is untested, not fixed; runs without comparable captures
explicitly report that the control check was unavailable. Sequence differences
are informational.

Floors apply to `baseline.txt` for a normal run and to the single-process
cycle/soak minima for a stress run. Parallel per-worker metrics are informational
because the processes share the GPU. In the saved `m10-smoke` run, single-process
kernel copy stayed at or above 16.417 GB/s, while the two parallel workers reached
11.936 and 12.812 GB/s; the report passes.
