# Broken Math

This fixture contains formulas that KaTeX cannot render. The reader must show the
error in place and keep the rest of the document usable.

Inline math with an unknown command: $\notacommand{x}$.

A display formula with an unknown command:

$$
\frac{1}{\notacommand{y}} + \left( \right.
$$

An unclosed inline dollar is left as text: $x + 1.

A valid formula follows so that the document does not become a wall of errors:

$$
a^2 + b^2 = c^2
$$
