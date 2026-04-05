# Math Test

## Inline Math

Einstein's equation: $E = mc^2$

The quadratic formula: $x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}$

Greek letters: $\alpha + \beta = \gamma$

## Display Math

$$\int_{0}^{\infty} e^{-x} dx = 1$$

$$\sum_{i=1}^{n} i = \frac{n(n+1)}{2}$$

$$\forall x \in \mathbb{R}, \exists y \in \mathbb{R} : x + y = 0$$

## Code blocks should not be affected

```python
price = "$100"
x = "$variable$"
```

Inline code `$not_math$` should stay.

## Edge cases

Regular dollar: The price is $50 total.

Escaped: \$100 is a lot.

Subscripts: $H_2O$ and $x_{n+1}$

Superscripts: $x^{2n}$ and $e^{i\pi}$

Vectors: $\vec{F} = m\vec{a}$

Nabla: $\nabla \times \vec{E} = -\frac{\partial \vec{B}}{\partial t}$
