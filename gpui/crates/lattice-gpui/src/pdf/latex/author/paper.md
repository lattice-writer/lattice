---
title: "Attention Is All You Need"
version: "v7"
authors: ["Ashish Vaswani", "Affiliation:", "Google Brain", "Email:", "Noam Shazeer", "Niki Parmar", "Google Research", "Jakob Uszkoreit", "Llion Jones", "Aidan N. Gomez", "University of Toronto", "Łukasz Kaiser", "Illia Polosukhin"]
url: "https://arxiv.org/abs/1706.03762v7"
sections: 27
estimated_tokens: "9.8k"
---

In practice, we compute the attention function on a set of queries simultaneously, packed together into a matrix $Q$. The keys and values are also packed together into matrices $K$ and $V$. We compute the matrix of outputs as:

<a id="S3.E1"></a>

$$
\mathrm{Attention}(Q,K,V)=\mathrm{softmax}(\frac{QK^{T}}{\sqrt{d_{k}}})V\tag{1}
$$

The two most commonly used attention functions are additive attention [2], and dot-product (multiplicative) attention. Dot-product attention is identical to our algorithm, except for the scaling factor of $\frac{1}{\sqrt{d_{k}}}$. Additive attention computes the compatibility function using a feed-forward network with a single hidden layer. While the two are similar in theoretical complexity, dot-product attention is much faster and more space-efficient in practice, since it can be implemented using highly optimized matrix multiplication code.

While for small values of $d_{k}$ the two mechanisms perform similarly, additive attention outperforms dot product attention without scaling for larger values of $d_{k}$ [3]. We suspect that for large values of $d_{k}$, the dot products grow large in magnitude, pushing the softmax function into regions where it has extremely small gradients (^1^1 1 To illustrate why the dot products get large, assume that the components of $q$ and $k$ are independent random variables with mean $0$ and variance $1$. Then their dot product, $q\cdot k=\sum_{i=1}^{d_{k}}q_{i}k_{i}$, has mean $0$ and variance $d_{k}$.). To counteract this effect, we scale the dot products by $\frac{1}{\sqrt{d_{k}}}$.
