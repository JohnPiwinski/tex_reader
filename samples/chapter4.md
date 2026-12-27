# Chapter 4. Cohomology

Cohomology is homology's dual. It carries more structure, a ring, and that extra structure tells apart spaces that homology cannot.

## 4.1 Cochains

Fix an abelian group $G$. The **singular cochains** are $C^n(X; G) = \operatorname{Hom}(C_n(X), G)$, and the coboundary $\delta : C^n \to C^{n+1}$ is the dual of $\partial$:
$$(\delta \varphi)(\sigma) = \varphi(\partial \sigma).$$
Since $\partial^2 = 0$ we get $\delta^2 = 0$, and
$$H^n(X; G) = \frac{\ker \delta : C^n \to C^{n+1}}{\operatorname{im} \delta : C^{n-1} \to C^n}.$$

### Universal coefficients

The cohomology groups are determined by the homology groups.

#### The split exact sequence

**Theorem 4.1.** There is a split short exact sequence
$$0 \to \operatorname{Ext}(H_{n-1}(X), G) \to H^n(X; G) \to \operatorname{Hom}(H_n(X), G) \to 0.$$

#### Examples

For $\mathbb{RP}^2$ with $G = \mathbb{Z}$: $H^1 = \operatorname{Hom}(\mathbb{Z}/2, \mathbb{Z}) = 0$ and $H^2 = \operatorname{Ext}(\mathbb{Z}/2, \mathbb{Z}) = \mathbb{Z}/2$. The torsion moves up one degree.

## 4.2 The cup product

For $\varphi \in C^k(X; R)$ and $\psi \in C^l(X; R)$ define $\varphi \smile \psi \in C^{k+l}(X; R)$ by
$$(\varphi \smile \psi)(\sigma) = \varphi\big(\sigma|_{[v_0, \dots, v_k]}\big)\, \psi\big(\sigma|_{[v_k, \dots, v_{k+l}]}\big).$$

### Properties

The coboundary is a derivation: $\delta(\varphi \smile \psi) = \delta\varphi \smile \psi + (-1)^k \varphi \smile \delta\psi$. So the cup product passes to cohomology and makes $H^\bullet(X; R)$ a graded ring.

#### Graded commutativity: $\alpha \cup \beta = (-1)^{pq}\, \beta \cup \alpha$

On cohomology classes, $\alpha \smile \beta = (-1)^{kl}\, \beta \smile \alpha$ for $\alpha \in H^k$, $\beta \in H^l$.

### Computations

#### The torus $T^2 = S^1 \times S^1$

$H^\bullet(T^2; \mathbb{Z}) \cong \Lambda_{\mathbb{Z}}[\alpha, \beta]$ with $|\alpha| = |\beta| = 1$, so $\alpha \smile \beta$ generates $H^2$.

#### Projective space $\mathbb{RP}^n$ with $\mathbb{Z}/2$ coefficients

$H^\bullet(\mathbb{RP}^n; \mathbb{F}_2) \cong \mathbb{F}_2[\alpha]/(\alpha^{n+1})$ with $|\alpha| = 1$. Comparing cup products shows $\mathbb{RP}^3 \not\simeq \mathbb{RP}^2 \vee S^3$, although the two have the same homology.

#### Summary

| Space | Coefficients | Cohomology ring | Generators | Why |
|:--|:-:|:--|:-:|:--|
| $S^n$ | $\mathbb{Z}$ | $\Lambda_{\mathbb{Z}}[x]$ | $\deg x = n$ | Cellular cochains have one cell in degree $n$ and nothing else to multiply. |
| $T^2$ | $\mathbb{Z}$ | $\Lambda_{\mathbb{Z}}[\alpha, \beta]$ | $\deg\alpha = \deg\beta = 1$ | Künneth formula for $S^1 \times S^1$. |
| $\mathbb{RP}^n$ | $\mathbb{F}_2$ | $\mathbb{F}_2[\alpha]/(\alpha^{n+1})$ | $\deg\alpha = 1$ | Induction on $n$ with the cell structure and Poincaré duality. |
| $\mathbb{CP}^n$ | $\mathbb{Z}$ | $\mathbb{Z}[x]/(x^{n+1})$ | $\deg x = 2$ | Same argument, cells in even degrees only. |

## Exercises

1. Show that $S^2 \vee S^4$ and $\mathbb{CP}^2$ have isomorphic cohomology groups but non-isomorphic cohomology rings.
2. Use the cup product to show that every map $S^4 \to S^2 \times S^2$ has degree zero on $H^4$.
