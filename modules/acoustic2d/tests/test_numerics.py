import math
from pathlib import Path
import sys

import numpy as np
import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))
from numerics import Parameters, laplacian_2d, simulate


def test_laplacian_polynomial():
    x = np.arange(9) * 0.2
    z = np.arange(8) * 0.3
    u = 3 * x[None, :] ** 2 + 2 * z[:, None] ** 2
    result = laplacian_2d(u, 0.2, 0.3)
    np.testing.assert_allclose(result[1:-1, 1:-1], 10.0, atol=1e-12)
    assert np.all(result[[0, -1], :] == 0)


def test_laplacian_spatial_convergence():
    errors = []
    for n in (17, 33, 65):
        x = np.linspace(0, 1, n)
        h = x[1] - x[0]
        u = np.sin(np.pi * x[:, None]) * np.sin(np.pi * x[None, :])
        exact = -2 * np.pi**2 * u
        error = np.max(np.abs(laplacian_2d(u, h, h)[1:-1, 1:-1] - exact[1:-1, 1:-1]))
        errors.append(error)
    assert all(3.9 < errors[i] / errors[i + 1] < 4.1 for i in (0, 1)), errors


def test_wave_equation_eigenmode_converges():
    errors = []
    for n in (21, 41, 81):
        x = np.linspace(0, 1, n)
        h = x[1] - x[0]
        dt = 0.4 * h
        omega = math.sqrt(2) * math.pi
        spatial = np.sin(np.pi * x[:, None]) * np.sin(np.pi * x[None, :])
        current = spatial.copy()
        previous = spatial * math.cos(omega * dt)
        steps = round(0.4 / dt)
        for _ in range(steps):
            following = 2 * current - previous + dt**2 * laplacian_2d(current, h, h)
            following[[0, -1], :] = 0
            following[:, [0, -1]] = 0
            previous, current = current, following
        exact = spatial * math.cos(omega * steps * dt)
        errors.append(float(np.max(np.abs(current - exact))))
    assert all(3.9 < errors[i] / errors[i + 1] < 4.1 for i in (0, 1)), errors


def test_zero_source_stays_zero():
    params = Parameters(nx=16, nz=16, nt=4, source_x=70, source_z=70, source_amplitude=0)
    frames, times, final = simulate(params)
    assert np.count_nonzero(frames) == 0
    assert np.count_nonzero(final) == 0
    assert times.tolist() == [params.dt]


def test_small_grid_matches_scalar_reference():
    params = Parameters(nx=16, nz=16, nt=6, source_x=70, source_z=70, snapshot_every=1)
    frames, _, final = simulate(params)
    before = np.zeros((params.nz, params.nx))
    current = np.zeros_like(before)
    for step in range(params.nt):
        after = np.zeros_like(current)
        for j in range(1, params.nz - 1):
            for i in range(1, params.nx - 1):
                lap = (current[j, i + 1] - 2 * current[j, i] + current[j, i - 1]) / params.dx**2
                lap += (current[j + 1, i] - 2 * current[j, i] + current[j - 1, i]) / params.dz**2
                after[j, i] = 2 * current[j, i] - before[j, i] + params.dt**2 * params.velocity**2 * lap
        phase = math.pi * params.source_frequency * (step * params.dt - 1.5 / params.source_frequency)
        after[7, 7] += params.dt**2 * params.source_amplitude * (1 - 2 * phase**2) * math.exp(-phase**2)
        np.testing.assert_allclose(frames[step], after, rtol=1e-13, atol=1e-20)
        before, current = current, after
    np.testing.assert_array_equal(final, current)
    assert np.all(final[[0, -1], :] == 0)
    assert np.all(final[:, [0, -1]] == 0)


@pytest.mark.parametrize("change", [
    {"dx": 0}, {"dt": 1}, {"velocity": float("inf")},
    {"source_x": -10}, {"source_z": float("nan")}, {"nx": 16.5},
])
def test_invalid_parameters(change):
    data = {"nx": 16, "nz": 16, "source_x": 70, "source_z": 70}
    data.update(change)
    with pytest.raises(ValueError):
        Parameters(**data).validate()


def test_nonfinite_field_is_rejected():
    u = np.zeros((4, 4))
    u[1, 1] = np.nan
    with pytest.raises(ValueError):
        laplacian_2d(u, 1, 1)
