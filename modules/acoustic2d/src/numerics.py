"""Second-order finite differences for a constant-density acoustic wave."""

from dataclasses import dataclass
import math

import numpy as np


@dataclass(frozen=True)
class Parameters:
    nx: int = 128
    nz: int = 128
    dx: float = 10.0
    dz: float = 10.0
    dt: float = 0.001
    nt: int = 300
    velocity: float = 1500.0
    source_x: float = 640.0
    source_z: float = 640.0
    source_frequency: float = 25.0
    source_amplitude: float = 1.0
    snapshot_every: int = 10

    def validate(self) -> None:
        for name, value, lower, upper in (
            ("nx", self.nx, 16, 1024),
            ("nz", self.nz, 16, 1024),
            ("nt", self.nt, 1, 20000),
            ("snapshot_every", self.snapshot_every, 1, 20000),
        ):
            if type(value) is not int or not lower <= value <= upper:
                raise ValueError(f"{name} must be an integer between {lower} and {upper}")
        for name in ("dx", "dz", "dt", "velocity", "source_frequency"):
            value = getattr(self, name)
            if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value) or value <= 0:
                raise ValueError(f"{name} must be finite and positive")
        for name in ("source_x", "source_z", "source_amplitude"):
            value = getattr(self, name)
            if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
                raise ValueError(f"{name} must be finite")
        ix = round(self.source_x / self.dx)
        iz = round(self.source_z / self.dz)
        if not (1 <= ix < self.nx - 1 and 1 <= iz < self.nz - 1):
            raise ValueError("source must map to an interior grid point")
        if self.cfl > 1.0:
            raise ValueError(f"CFL condition violated: {self.cfl:.6g} > 1")
        frames = (self.nt - 1) // self.snapshot_every + 1
        if frames * self.nx * self.nz * np.dtype(np.float64).itemsize > 512 * 1024 * 1024:
            raise ValueError("estimated snapshot memory exceeds 512 MiB")

    @property
    def cfl(self) -> float:
        return self.velocity * self.dt * math.hypot(1 / self.dx, 1 / self.dz)


def laplacian_2d(u: np.ndarray, dx: float, dz: float) -> np.ndarray:
    """Return the centered discrete Laplacian; boundaries are zero.

    Theory: theory.md#spatial-discretization
    Validation: tests/test_numerics.py::test_laplacian_polynomial
    """
    if u.ndim != 2 or min(u.shape) < 3 or not np.isfinite(u).all():
        raise ValueError("u must be a finite 2D field of at least 3 by 3")
    if not math.isfinite(dx) or not math.isfinite(dz) or dx <= 0 or dz <= 0:
        raise ValueError("grid spacings must be finite and positive")
    out = np.zeros(u.shape, dtype=np.float64)
    out[1:-1, 1:-1] = (
        (u[1:-1, 2:] - 2 * u[1:-1, 1:-1] + u[1:-1, :-2]) / dx**2
        + (u[2:, 1:-1] - 2 * u[1:-1, 1:-1] + u[:-2, 1:-1]) / dz**2
    )
    return out


def simulate(params: Parameters, progress=None):
    """Advance a zero-initialized field with a grid-point Ricker source.

    Theory: theory.md#time-stepping
    Validation: tests/test_numerics.py::test_zero_source_stays_zero
    """
    params.validate()
    current = np.zeros((params.nz, params.nx), dtype=np.float64)
    previous = np.zeros_like(current)
    frame_count = (params.nt - 1) // params.snapshot_every + 1
    frames = np.empty((frame_count, params.nz, params.nx), dtype=np.float64)
    times = np.empty(frame_count, dtype=np.float64)
    frame_index = 0
    ix = round(params.source_x / params.dx)
    iz = round(params.source_z / params.dz)
    dt2 = params.dt**2
    for step in range(params.nt):
        t = step * params.dt
        phase = math.pi * params.source_frequency * (t - 1.5 / params.source_frequency)
        source = params.source_amplitude * (1 - 2 * phase**2) * math.exp(-phase**2)
        next_field = 2 * current - previous + dt2 * params.velocity**2 * laplacian_2d(current, params.dx, params.dz)
        next_field[iz, ix] += dt2 * source
        next_field[[0, -1], :] = 0
        next_field[:, [0, -1]] = 0
        if not np.isfinite(next_field).all():
            raise ValueError("non-finite wavefield during simulation")
        previous, current = current, next_field
        if step % params.snapshot_every == 0:
            frames[frame_index] = current
            times[frame_index] = (step + 1) * params.dt
            frame_index += 1
        if progress is not None:
            progress(step + 1, params.nt)
    return frames, times, current
