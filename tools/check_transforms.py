"""Recompute nonlinear operands from their recorded parents with mpmath."""
import argparse
from itertools import product
from pathlib import Path
import sqlite3

from mpmath import mp


def geometry(c):
    u = mp.findroot(lambda t: (t-1)*t**(c-1)-2, (2, 3))
    a2 = 2**(2/c)
    corner = mp.atan(c*mp.sqrt(a2-1))/mp.pi
    m = (1-u**-2)*(1-1/a2)
    k, kc = mp.ellipk(m), mp.ellipk(1-m)
    return dict(extent=u, corner=corner, cross=m, alpha=1/(2-2*corner),
                Kpi=k/mp.pi, Kcpi=kc/mp.pi, Epi=mp.ellipe(m)/mp.pi,
                Ecpi=mp.ellipe(1-m)/mp.pi, tau=kc/k, nome=mp.qfrom(m=m),
                klein=mp.kleinj(1j*kc/k).real)


def transform(term, parents):
    if len(parents) == 2:
        a, b = parents
        if term == a+'*'+b:
            return lambda x, y: x*y
        if term == a+'/'+b:
            return lambda x, y: x/y
    else:
        a, = parents
        op = term.split('(')[0]
        if term == f'{op}({a})' and op not in ('sqrt','ln','exp','W','gamma','exp2inv'):
            return lambda x: geometry(x)[op]
        return {a+'^2': lambda x: x*x, a+'^3': lambda x: x**3, '1/'+a: lambda x: 1/x,
                f'sqrt({a})': mp.sqrt, f'ln({a})': mp.log, f'exp({a})': mp.exp,
                f'W({a})': mp.lambertw, f'gamma({a})': mp.gamma,
                f'exp2inv({a})': lambda x: mp.power(2, 1/x)}[term]
    raise ValueError(f'invalid transform {term}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('database', type=Path)
    parser.add_argument('--study', type=int)
    args = parser.parse_args()
    mp.dps = 170
    db = sqlite3.connect(args.database.resolve().as_uri() + '?mode=ro', uri=True)
    study = args.study if args.study is not None else db.execute('SELECT max(id) FROM studies').fetchone()[0]
    rows = db.execute('SELECT name,decimal,places,source FROM study_values WHERE study=?', (study,))
    values = {n: (mp.mpf(d), mp.power(10, -p), s) for n, d, p, s in rows}
    if not values:
        parser.error('unknown study')
    computed = {}
    for name, (center, unit, src) in values.items():
        if not src.startswith('derived:'):
            computed[name] = center
            continue
        parents = src[8:].split(',')
        f = transform(name, parents)
        xs = [values[n][0] for n in parents]
        actual = computed[name] = f(*xs)
        if abs(actual-center) > mp.mpf('1e-120')*max(1, abs(center)):
            raise ValueError(f'decimal mismatch for {name}')
        corners = [(x-values[n][1], x+values[n][1]) for n, x in zip(parents, xs)]
        if any(abs(f(*point)-center) > unit for point in product(*corners)):
            raise ValueError(f'insufficient uncertainty for {name}')
    print('equation', 'residual', 'budget', sep='\t')
    for equation, in db.execute('SELECT equation FROM identities WHERE study=? ORDER BY equation', (study,)):
        terms = db.execute('SELECT name,power,coefficient FROM terms WHERE study=? AND equation=?',
                           (study, equation)).fetchall()
        if any(p != 1 for _, p, _ in terms):
            name = terms[0][0]
            def poly(x):
                return mp.fsum(k*x**p for _, p, k in terms)
            x, delta = computed[name], values[name][1]
            lo, hi = poly(x-delta), poly(x+delta)
            if lo*hi >= 0:
                raise ValueError(f'no sign change for {equation}')
            y = poly(x)
            residual, budget = abs(y), max(abs(lo-y), abs(hi-y))
        else:
            residual = abs(mp.fsum(k*computed[n] for n, _, k in terms))
            budget = mp.fsum(abs(k)*values[n][1] for n, _, k in terms)
        if residual > budget:
            raise ValueError(f'failed replay of {equation}')
        print(equation, mp.nstr(residual, 12), mp.nstr(budget, 12), sep='\t')


if __name__ == '__main__':
    main()
