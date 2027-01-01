"""Fixture module for theory-to-code links."""

import numpy as np


def forward_sample(x0, alpha_bar, noise):
    return np.sqrt(alpha_bar) * x0 + np.sqrt(1.0 - alpha_bar) * noise


def training_objective(epsilon, predicted, weight):
    residual = epsilon - predicted
    return weight * np.square(residual).sum()
