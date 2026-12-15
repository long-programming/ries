"""Optional SageMath check of the rational brackets in a recognition study."""
import argparse
from fractions import Fraction
from pathlib import Path
import sqlite3

from sage.all import PolynomialRing, QQ


def variations(sequence, point):
    signs = [v > 0 for p in sequence if (v := p(point))]
    return sum(a != b for a, b in zip(signs, signs[1:]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('database', type=Path)
    parser.add_argument('--study', type=int)
    args = parser.parse_args()
    db = sqlite3.connect(args.database.resolve().as_uri() + '?mode=ro', uri=True)
    study = args.study if args.study is not None else db.execute('SELECT max(id) FROM studies').fetchone()[0]
    ring = PolynomialRing(QQ, 'x')
    rows = db.execute("""
        SELECT equation, name, decimal, places FROM identities JOIN terms USING(study,equation)
        JOIN study_values USING(study,name)
        WHERE study=? AND method='polynomial' AND power=0 ORDER BY name
        """, (study,)).fetchall()
    if not rows:
        parser.error('no polynomial candidates in this study')
    print('name', 'polynomial', 'places', 'roots_in_bracket', 'irreducible_over_Q', sep='\t')
    for equation, name, text, places in rows:
        terms = db.execute('SELECT power,coefficient FROM terms WHERE study=? AND equation=?',
                           (study, equation))
        polynomial = ring(dict(terms))
        x, unit = QQ(Fraction(text)), QQ(1)/10**places
        lo, hi = x-unit, x+unit
        sequence = [polynomial, polynomial.derivative()]
        while remainder := -(sequence[-2] % sequence[-1]):
            sequence.append(remainder)
        count = variations(sequence, lo) - variations(sequence, hi)
        if polynomial(lo)*polynomial(hi) >= 0 or count != 1:
            raise SystemExit(f'failed root isolation for {name}')
        print(name, polynomial, places, count, polynomial.is_irreducible(), sep='\t')


if __name__ == '__main__':
    main()
