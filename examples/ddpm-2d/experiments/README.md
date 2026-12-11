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

## Python environment

Use Python 3.9 or newer (3.11+ recommended). Install the experiment dependencies in the selected environment:

```
python -m pip install numpy matplotlib
```

In Heron, open the project, go to Experiments, and use **运行环境** to select and validate the interpreter. The same environment must contain both dependencies.
