// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

/**
 * d3-random: seedable LCG plus every distribution, each with `.source(rng)`. Draw order and
 * algorithms follow D3 so seeded sequences match it exactly.
 */
/* tslint:disable:enforce-comments-on-exported-symbols */

import {getShared} from './chunks/shared-runtime';

type Rng = () => number;

type Sourced<F> = F & {source(rng: Rng): Sourced<F>};

/** Wraps a distribution factory so that `.source(rng)` rebinds its random source. */
function sourced<F extends (...args: never[]) => unknown>(make: (src: Rng) => F): Sourced<F> {
  const bind = (src: Rng | null): Sourced<F> => {
    // One factory instance per source, so state kept at source level (the gamma
    // distribution's shared normal variate cache) behaves as in D3.
    let boundSrc: Rng | null = null;
    let inst: F | null = null;
    const f = ((...args: Parameters<F>) => {
      const s = src ?? getShared().getDefaultRandomSource();
      if (s !== boundSrc || !inst) {
        boundSrc = s;
        inst = make(s);
      }
      return inst(...args);
    }) as Sourced<F>;
    f.source = (rng: Rng) => bind(rng);
    return f;
  };
  return bind(null);
}

export const randomUniform = sourced((src) => (...args: Array<number | null | undefined>) => {
  let min = args[0] == null ? 0 : +args[0];
  let max = args[1] == null ? 1 : +args[1];
  if (args.length === 1) {
    max = min;
    min = 0;
  } else {
    max -= min;
  }
  return () => src() * max + min;
});

export const randomInt = sourced((src) => (...args: number[]) => {
  let min = args[0];
  let max = args[1];
  if (args.length < 2) {
    max = min;
    min = 0;
  }
  min = Math.floor(min);
  max = Math.floor(max) - min;
  return () => Math.floor(src() * max + min);
});

export const randomNormal = sourced((src) => (mu?: number | null, sigma?: number | null) => {
  const m = mu == null ? 0 : +mu;
  const s = sigma == null ? 1 : +sigma;
  // Marsaglia polar method: each accepted pair yields two variates sharing `r`.
  let x: number | null = null;
  let r = 0;
  return () => {
    let y: number;
    if (x != null) {
      y = x;
      x = null;
    } else {
      do {
        x = src() * 2 - 1;
        y = src() * 2 - 1;
        r = x * x + y * y;
      } while (!r || r > 1);
    }
    return m + s * y * Math.sqrt((-2 * Math.log(r)) / r);
  };
});

export const randomLogNormal = sourced((src) => (mu?: number | null, sigma?: number | null) => {
  const n = randomNormal.source(src)(mu, sigma);
  return () => Math.exp(n());
});

export const randomIrwinHall = sourced((src) => (n: number) => {
  n = +n;
  if (n <= 0) return () => 0;
  return () => {
    let sum = 0;
    let i = n;
    for (; i > 1; --i) sum += src();
    return sum + i * src();
  };
});

export const randomBates = sourced((src) => (n: number) => {
  n = +n;
  if (n <= 0) return () => 0;
  const ih = randomIrwinHall.source(src)(n);
  return () => ih() / n;
});

export const randomExponential = sourced(
  (src) => (lambda: number) => () => -Math.log1p(-src()) / lambda,
);

export const randomPareto = sourced((src) => (alpha: number) => {
  alpha = +alpha;
  if (alpha < 0) throw new RangeError('invalid alpha');
  const e = 1 / -alpha;
  return () => Math.pow(1 - src(), e);
});

export const randomBernoulli = sourced((src) => (p: number) => {
  p = +p;
  if (p < 0 || p > 1) throw new RangeError('invalid p');
  return () => Math.floor(src() + p);
});

export const randomGeometric = sourced((src) => (p: number) => {
  p = +p;
  if (p < 0 || p > 1) throw new RangeError('invalid p');
  if (p === 0) return () => Infinity;
  if (p === 1) return () => 1;
  const lp = Math.log1p(-p);
  return () => 1 + Math.floor(Math.log1p(-src()) / lp);
});

export const randomGamma = sourced((src) => {
  const normal = randomNormal.source(src)();
  return (k: number, theta?: number | null) => {
  k = +k;
  if (k < 0) throw new RangeError('invalid k');
  if (k === 0) return () => 0;
  const th = theta == null ? 1 : +theta;
  if (k === 1) return () => -Math.log1p(-src()) * th;
  // Marsaglia & Tsang (2000); k < 1 is boosted to k + 1 and scaled by U^(1/k).
  const d = (k < 1 ? k + 1 : k) - 1 / 3;
  const c = 1 / (3 * Math.sqrt(d));
  const multiplier = k < 1 ? () => Math.pow(src(), 1 / k) : () => 1;
  return () => {
    let x: number;
    let v: number;
    let u: number;
    do {
      do {
        x = normal();
        v = 1 + c * x;
      } while (v <= 0);
      v *= v * v;
      u = 1 - src();
    } while (u >= 1 - 0.0331 * x * x * x * x && Math.log(u) >= 0.5 * x * x + d * (1 - v + Math.log(v)));
    return d * v * multiplier() * th;
  };
  };
});

export const randomBeta = sourced((src) => {
  const gamma = randomGamma.source(src);
  return (alpha: number, beta: number) => {
    const x = gamma(alpha);
    const y = gamma(beta);
    return () => {
      const a = x();
      return a === 0 ? 0 : a / (a + y());
    };
  };
});

export const randomBinomial = sourced((src) => {
  const geometric = randomGeometric.source(src);
  const beta = randomBeta.source(src);
  return (n: number, p: number) => {
  n = +n;
  p = +p;
  if (p >= 1) return () => n;
  if (p <= 0) return () => 0;
  return () => {
    let acc = 0;
    let nn = n;
    let pp = p;
    // Recursive beta splitting until the remaining problem is small.
    while (nn * pp > 16 && nn * (1 - pp) > 16) {
      const i = Math.floor((nn + 1) * pp);
      const y = beta(i, nn - i + 1)();
      if (y <= pp) {
        acc += i;
        nn -= i;
        pp = (pp - y) / (1 - y);
      } else {
        nn = i - 1;
        pp /= y;
      }
    }
    const low = pp < 0.5;
    const g = geometric(low ? pp : 1 - pp);
    let s = g();
    let k = 0;
    for (; s <= nn; ++k) s += g();
    return acc + (low ? k : nn - k);
  };
  };
});

export const randomWeibull = sourced(
  (src) => (k: number, a?: number | null, b?: number | null) => {
    k = +k;
    const outer = k === 0 ? (x: number) => -Math.log(x) : ((e) => (x: number) => Math.pow(x, e))(1 / k);
    const lo = a == null ? 0 : +a;
    const scale = b == null ? 1 : +b;
    return () => lo + scale * outer(-Math.log1p(-src()));
  },
);

export const randomCauchy = sourced((src) => (a?: number | null, b?: number | null) => {
  const lo = a == null ? 0 : +a;
  const scale = b == null ? 1 : +b;
  return () => lo + scale * Math.tan(Math.PI * src());
});

export const randomLogistic = sourced((src) => (a?: number | null, b?: number | null) => {
  const lo = a == null ? 0 : +a;
  const scale = b == null ? 1 : +b;
  return () => {
    const u = src();
    return lo + scale * Math.log(u / (1 - u));
  };
});

export const randomPoisson = sourced((src) => {
  const gamma = randomGamma.source(src);
  const binomial = randomBinomial.source(src);
  return (lambda: number) => () => {
    let acc = 0;
    let l = lambda;
    while (l > 16) {
      const n = Math.floor(0.875 * l);
      const t = gamma(n)();
      if (t > l) return acc + binomial(n - 1, l / t)();
      acc += n;
      l -= t;
    }
    let s = -Math.log1p(-src());
    let k = 0;
    for (; s <= l; ++k) s -= Math.log1p(-src());
    return acc + k;
  };
});
