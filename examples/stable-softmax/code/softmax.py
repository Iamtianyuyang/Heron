"""Softmax with a shared offset."""

from math import exp, fsum


def softmax(scores):
    """Return probabilities for finite scores."""
    if not scores:
        raise ValueError("Expected at least one score")

    # Shift the largest score to zero.
    offset = max(scores)
    weights = [exp(x - offset) for x in scores]

    # Normalize the shifted weights.
    total = fsum(weights)
    return [w / total for w in weights]


if __name__ == "__main__":
    scores = [1000, 1001, 1002]
    shifted = [-2, -1, 0]
    probabilities = softmax(scores)
    assert probabilities == softmax(shifted)
    print([round(p, 3) for p in probabilities])
