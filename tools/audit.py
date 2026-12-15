"""Independently replay the latest discovery run with mpmath at 140 digits."""
import argparse
import csv
import operator
from pathlib import Path
import sqlite3
import sys

from mpmath import mp

UNARY = dict(n=operator.neg, r=lambda a: 1/a, s=lambda a: a*a, q=mp.sqrt, l=mp.log,
             E=mp.exp, S=mp.sinpi, C=mp.cospi, T=lambda a: mp.tan(mp.pi*a), W=mp.lambertw)
BINARY = {'+': operator.add, '-': operator.sub, '*': operator.mul, '/': operator.truediv,
          '^': operator.pow, 'L': mp.log, 'A': mp.atan2,
          'v': lambda a, b: -mp.cbrt(-a) if b == 3 and a < 0 else a**(1/b)}


def evaluate(expr, x):
    stack = []
    literals = dict(x=x, p=mp.pi, e=mp.e, f=mp.phi)
    for op in expr:
        if op in '123456789':
            stack.append(mp.mpf(op))
        elif op in literals:
            stack.append(literals[op])
        elif op in UNARY:
            stack.append(UNARY[op](stack.pop()))
        else:
            b = stack.pop()
            stack.append(BINARY[op](stack.pop(), b))
        if not mp.isfinite(stack[-1]) or mp.im(stack[-1]):
            raise ValueError(f'non-real or non-finite intermediate in {expr}')
    value, = stack
    return value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('database', type=Path)
    args = parser.parse_args()
    mp.dps = 140
    db = sqlite3.connect(args.database.resolve().as_uri() + '?mode=ro', uri=True)
    run, = db.execute('SELECT max(id) FROM runs').fetchone()
    if run is None:
        parser.error('no runs to audit')
    constants = {n: (mp.mpf(d), mp.power(10, -p)) for n, d, p in db.execute(
        'SELECT name,decimal,places FROM constants WHERE run=?', (run,))}
    output = csv.writer(sys.stdout, delimiter='\t', lineterminator='\n')
    output.writerow(['target', 'input', 'postfix', 'modes', 'places', 'error',
                     'sampled_error_plus_target_unit', 'pass'])
    failed = 0
    for target, source, expr, places, modes in db.execute(
            'SELECT target,input,postfix,places,count(*) FROM evidence WHERE run=? '
            'GROUP BY target,input,postfix,places ORDER BY target,input,postfix', (run,)):
        t, dt = constants[target]
        x, dx = constants[source]
        error = abs(evaluate(expr, x) - t)
        sampled = max(error, abs(evaluate(expr, x+dx) - t), abs(evaluate(expr, x-dx) - t)) + dt
        passed = sampled <= mp.power(10, -places)
        output.writerow([target, source, expr, modes, places, mp.nstr(error, 8),
                         mp.nstr(sampled, 8), passed])
        failed += not passed
    if failed:
        raise SystemExit(f'{failed} formulas failed the sensitivity check')


if __name__ == '__main__':
    main()
