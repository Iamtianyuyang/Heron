# Experiment

Train the example model and draw samples locally. From this directory:

```bash
python experiments/run_demo.py
```

The default run takes about 10 seconds on CPU and writes to `experiments/runs/demo`:

- `artifacts/samples.png` — training data beside generated samples
- `artifacts/loss.png` — noise-prediction loss over training
- `artifacts/samples.npz` — generated and training points
- `metrics.json` — parameters, losses, sample statistics, and wall time

Options: `--samples`, `--steps`, `--timesteps`, `--seed`, and `--output`. Requirements are NumPy and Matplotlib. This is an example experiment, not a reproduction of published results.
