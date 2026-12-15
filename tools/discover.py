#!/usr/bin/env python3
"""Run both RIES builds and archive pair and integer-relation searches."""
import argparse
import hashlib
from fractions import Fraction
from pathlib import Path
import sqlite3
import subprocess

SCHEMA = """
CREATE TABLE IF NOT EXISTS runs (
    id INTEGER PRIMARY KEY, created TEXT DEFAULT CURRENT_TIMESTAMP, level REAL,
    pairs INTEGER, extended_sha256 TEXT, double_sha256 TEXT, fingerprint TEXT UNIQUE
);
CREATE TABLE IF NOT EXISTS constants (
    run INTEGER REFERENCES runs, name TEXT, decimal TEXT, places INTEGER, source TEXT, form TEXT,
    PRIMARY KEY (run, name)
);
CREATE TABLE IF NOT EXISTS evidence (
    run INTEGER, mode TEXT, target TEXT, input TEXT, formula TEXT, postfix TEXT,
    weight INTEGER, places INTEGER, residual TEXT, class TEXT, equation TEXT,
    PRIMARY KEY (run, mode, target, input),
    FOREIGN KEY (run,target) REFERENCES constants, FOREIGN KEY (run,input) REFERENCES constants
);
CREATE TABLE IF NOT EXISTS reviews (
    run INTEGER REFERENCES runs, a TEXT, b TEXT, note TEXT, PRIMARY KEY (run,a,b)
);
CREATE VIEW IF NOT EXISTS equations AS
    SELECT run, equation, class, count(DISTINCT mode) AS modes, count(DISTINCT target) AS directions,
           min(weight) AS weight, min(places) AS places
    FROM evidence GROUP BY run, equation, class;
"""
STUDIES = """
CREATE TABLE IF NOT EXISTS studies (
    id INTEGER PRIMARY KEY, created TEXT DEFAULT CURRENT_TIMESTAMP, options TEXT,
    binary_sha256 TEXT, fingerprint TEXT UNIQUE
);
CREATE TABLE IF NOT EXISTS study_values (
    study INTEGER REFERENCES studies, name TEXT, decimal TEXT, places INTEGER, source TEXT,
    PRIMARY KEY (study,name)
);
CREATE TABLE IF NOT EXISTS identities (
    study INTEGER REFERENCES studies, equation TEXT, method TEXT, status TEXT,
    residual TEXT, budget TEXT, PRIMARY KEY (study,equation)
);
CREATE TABLE IF NOT EXISTS terms (
    study INTEGER, equation TEXT, name TEXT, power INTEGER, coefficient INTEGER,
    PRIMARY KEY (study,equation,name,power),
    FOREIGN KEY (study,equation) REFERENCES identities, FOREIGN KEY (study,name) REFERENCES study_values
);
CREATE INDEX IF NOT EXISTS term_name ON terms(study,name);
"""
HERE = Path(__file__).resolve().parent
INSTALLED = HERE.name == 'bin'
BINS = (HERE / 'ries-rust', HERE / 'ries-rust-double') if INSTALLED else (
    HERE.parent / 'ries', HERE.parent / 'harness/target/ries-double')


def equation(target, source, expr):
    """Orient simple inverse operations consistently on positive catalog values."""
    if len(expr) == 3 and expr[1] == 'x' and expr[2] in '+*':
        expr = 'x' + expr[0] + expr[2]
    if target < source:
        return f'{target}={expr}({source})'
    inverse = {'xr': 'xr', 'xs': 'xq', 'xq': 'xs', 'xE': 'xl', 'xl': 'xE'}
    if len(expr) == 3 and expr.count('x') == 1 and expr[2] in '+-*/':
        a, b, op = expr
        if b == 'x' and op in '-/':
            inverse[expr] = expr
        elif a == 'x' or b == 'x':
            inverse[expr] = 'x' + (a if b == 'x' else b) + dict(zip('+-*/', '-+/*'))[op]
    if expr in inverse:
        return f'{source}={inverse[expr]}({target})'
    return f'{target}={expr}({source})'


def output(binary, *args):
    return subprocess.check_output([binary, '-p', *args], text=True)


def parse(text, pairs):
    header, *lines, trailer = text.splitlines()
    if (header.split() != 'target input formula postfix weight places residual class'.split()
            or trailer != f'#\t{pairs}\t{len(lines)}'):
        raise ValueError('incomplete or incompatible relation output')
    for line in lines:
        target, source, formula, expr, weight, places, residual, label = line.split('\t')
        if (target == source or 'x' not in expr or not 0 <= float(residual) <= 10.0**-int(places)
                or label not in {'known control', 'known family', 'candidate'}):
            raise ValueError(f'invalid evidence {line}')
        yield (target, source, formula, expr, int(weight), int(places), residual, label,
               equation(target, source, expr))


def scan(db, level, threads, bins=BINS):
    level = int(level)

    def hashes():
        return [hashlib.sha256(b.read_bytes()).hexdigest() for b in bins]

    binaries = hashes()
    catalogs = [output(b, '--list-constants') for b in bins]
    if catalogs[0] != catalogs[1]:
        raise ValueError('the two RIES builds have different catalogs')
    constants = [line.split()[1:] for line in catalogs[0].splitlines()[1:]]
    pairs = len(constants) * (len(constants) - 1)
    results = []
    fingerprint = hashlib.sha256(repr((binaries, level, constants)).encode())
    for mode, binary in zip(('extended', 'double'), bins):
        precision = 'double' if mode == 'double' else 'long double'
        if f'precision: {precision} (' not in output(binary, '--version'):
            raise ValueError(f'expected {mode} build at {binary}')
        text = output(binary, '--relations-tsv', '--constants', 'catalog',
                      f'-l{level:g}', '--threads', str(threads))
        fingerprint.update(text.encode())
        results.extend((mode, *row) for row in parse(text, pairs))
    if hashes() != binaries:
        raise ValueError('RIES binaries changed during scan')
    # A failed second pass or invalid row must never leave a partial run.
    with db:
        key = fingerprint.hexdigest()
        existing = db.execute('SELECT id FROM runs WHERE fingerprint=?', (key,)).fetchone()
        if existing:
            return existing[0]
        run = db.execute('INSERT INTO runs(level,pairs,extended_sha256,double_sha256,fingerprint) '
                         'VALUES(?,?,?,?,?)', (level, pairs, *binaries, key)).lastrowid
        db.executemany('INSERT INTO constants VALUES(?,?,?,?,?,?)', ((run, *c) for c in constants))
        db.executemany('INSERT INTO evidence VALUES(?,?,?,?,?,?,?,?,?,?,?)',
                       ((run, *r) for r in results))
        return run


def review(db, run, first, second, note):
    a, b = sorted((first, second))
    if not db.execute('SELECT 1 FROM evidence WHERE run=? AND min(target,input)=? '
                      'AND max(target,input)=?', (run, a, b)).fetchone():
        raise ValueError('no evidence for this pair in the selected run')
    with db:
        db.execute('INSERT OR REPLACE INTO reviews VALUES (?,?,?,?)',
                   (run, a, b, ' '.join(note.split())))


RECOGNIZER = (HERE if INSTALLED else HERE.parent) / 'ries-recognize'


def replay(values, names, coefficients, polynomial):
    """Check stored decimals with exact rational arithmetic independent of MPFR."""
    if polynomial:
        name, = names
        x, unit = values[name]

        def evaluate(y):
            total = 0
            for k in reversed(coefficients):
                total = total*y + k
            return total

        lo, hi = evaluate(x-unit), evaluate(x+unit)
        if not coefficients[0] or not coefficients[-1] or lo*hi >= 0:
            raise ValueError('polynomial has no strict sign change')
        return [(name, power, k) for power, k in enumerate(coefficients)]
    if len(set(names)) != len(names) or len(names) < 2 or not all(coefficients):
        raise ValueError('invalid linear relation')
    terms = list(zip(names, coefficients, strict=True))
    if abs(sum(values[n][0]*k for n, k in terms)) > sum(values[n][1]*abs(k) for n, k in terms):
        raise ValueError('linear residual exceeds input uncertainty')
    return [(n, 1, k) for n, k in terms]


def classify(terms, pivots):
    """Sparse elimination identifies redundant rows, without discarding evidence."""
    row = {n: Fraction(k) for n, _, k in terms}
    while any(row.values()):
        pivot = min(n for n in row if row[n])
        scale = row[pivot]
        if pivot not in pivots:
            pivots[pivot] = {n: v/scale for n, v in row.items() if v}
            return 'basis row'
        for n, v in pivots[pivot].items():
            row[n] = row.get(n, 0) - scale*v
    return 'dependent row'


def recognize(db, options, binary=RECOGNIZER):
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    text = subprocess.check_output([binary, '--tsv', *options], text=True)
    if digest != hashlib.sha256(binary.read_bytes()).hexdigest():
        raise ValueError('recognizer changed during scan')
    lines = text.splitlines()
    values, rows = {}, []
    for line in lines[:-1]:
        kind, *data = line.split('\t')
        if kind == 'value':
            name, decimal, places, source = data
            values[name] = decimal, int(places), source
        elif kind == 'hit':
            method, names, coeff, residual, budget, formula = data
            rows.append((method, names.split(','), list(map(int, coeff.split(','))),
                         residual, budget, formula))
        else:
            raise ValueError('unexpected recognizer record')
    if not values or lines[-1] != f'#\t{len(values)}\t{len(rows)}':
        raise ValueError('incomplete recognition results')
    for name, (_, _, source) in values.items():
        if source.startswith('derived:'):
            for parent in source[8:].split(','):
                if parent not in values or values[parent][2].startswith('derived:'):
                    raise ValueError(f'invalid operand {parent} for {name}')
    exact = {n: (Fraction(x), Fraction(1, 10**p)) for n, (x, p, _) in values.items()}
    key = hashlib.sha256(repr((digest, options, text)).encode()).hexdigest()
    db.executescript(STUDIES)
    with db:
        previous = db.execute('SELECT id FROM studies WHERE fingerprint=?', (key,)).fetchone()
        if previous:
            return previous[0]
        study = db.execute('INSERT INTO studies(options,binary_sha256,fingerprint) VALUES(?,?,?)',
                           (' '.join(options), digest, key)).lastrowid
        db.executemany('INSERT INTO study_values VALUES(?,?,?,?,?)',
                       ((study, name, *data) for name, data in values.items()))
        pivots = {}
        for method, names, coeff, residual, budget, formula in sorted(
                rows, key=lambda r: (len(r[1]), sum(map(abs, r[2])), r[-1])):
            poly = method == 'polynomial'
            terms = replay(exact, names, coeff, poly)
            status = 'bracketed root' if poly else classify(terms, pivots)
            db.execute('INSERT INTO identities VALUES(?,?,?,?,?,?)',
                       (study, formula, method, status, residual, budget))
            db.executemany('INSERT INTO terms VALUES(?,?,?,?,?)',
                           ((study, formula, *term) for term in terms))
        return study


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    for op in ('scan', 'list', 'runs', 'review'):
        cmd = commands.add_parser(op)
        cmd.add_argument('database', type=Path)
        if op == 'scan':
            cmd.add_argument('-l', '--level', type=int, choices=range(-4, 6), default=-1)
            cmd.add_argument('-j', '--threads', type=int, default=1)
        if op in ('list', 'review'):
            cmd.add_argument('--run', type=int, help='run number (default latest)')
        if op == 'review':
            cmd.add_argument('first')
            cmd.add_argument('second')
            cmd.add_argument('note', help='record or replace the review note for this pair')
        if op == 'list':
            cmd.add_argument('--name', help='show all evidence involving this constant')
            cmd.add_argument('--all', action='store_true', help='include controls and known families')
    cmd = commands.add_parser('recognize', help='archive a high-precision recognition search')
    cmd.add_argument('database', type=Path)
    modes = cmd.add_mutually_exclusive_group()
    modes.add_argument('--geometry', metavar='SLOPE', help='affine deadline geometry')
    modes.add_argument('--nonlinear', action='store_true', help='products, transforms and quadratics')
    cmd.add_argument('--focus', help='limit nonlinear search to one input')
    modes.add_argument('--pslq', metavar='VALUE,TERM,...')
    modes.add_argument('--algebraic', metavar='VALUE')
    cmd.add_argument('--degree', type=int)
    cmd.add_argument('--height', type=int)
    cmd.add_argument('--triple-height', type=int)
    cmd = commands.add_parser('identities', help='show a recognition study')
    cmd.add_argument('database', type=Path)
    cmd.add_argument('--study', type=int, help='study number (default latest)')
    cmd.add_argument('--name')
    args = parser.parse_args()
    if args.command not in ('scan', 'recognize') and not args.database.is_file():
        parser.error('database does not exist')
    db = sqlite3.connect(args.database)
    db.execute('PRAGMA foreign_keys=ON')
    if args.command == 'recognize':
        options = ['--catalog']
        if args.focus and not args.nonlinear:
            parser.error('--focus requires --nonlinear')
        if args.nonlinear:
            options = ['--nonlinear']
            if args.focus:
                options.extend(['--focus', args.focus])
        elif args.geometry is not None:
            options = ['--geometry', args.geometry]
        elif args.pslq is not None:
            options = ['--pslq', args.pslq]
        elif args.algebraic is not None:
            options = ['--algebraic', args.algebraic]
        for param in ('degree', 'height', 'triple_height'):
            if (limit := getattr(args, param)) is not None:
                options.extend(['--' + param.replace('_', '-'), str(limit)])
        try:
            study = recognize(db, options)
        except (ValueError, OSError, subprocess.CalledProcessError) as error:
            parser.error(str(error))
        print(f'Study {study}. Numerical evidence only.')
        for status, count in db.execute('SELECT status,count(*) FROM identities WHERE study=? '
                                        'GROUP BY status ORDER BY status', (study,)):
            print(status, count, sep='\t')
    elif args.command == 'identities':
        if not db.execute("SELECT 1 FROM sqlite_master WHERE name='studies'").fetchone():
            parser.error('run recognize first')
        study = args.study if args.study is not None else db.execute('SELECT max(id) FROM studies').fetchone()[0]
        if not db.execute('SELECT 1 FROM studies WHERE id=?', (study,)).fetchone():
            parser.error('no such study')
        rows = db.execute('''SELECT status,method,equation,residual,budget FROM identities
            WHERE study=? AND (? IS NULL OR equation IN
                (SELECT equation FROM terms JOIN study_values USING(study,name)
                 WHERE study=? AND (name=? OR (source LIKE 'derived:%' AND
                     instr(',' || substr(source,9) || ',', ',' || ? || ',') > 0))))
            ORDER BY status,method,equation''', (study, args.name, study, args.name, args.name))
        print(*(c[0] for c in rows.description), sep='\t')
        for row in rows:
            print(*row, sep='\t')
    elif args.command == 'scan':
        db.executescript(SCHEMA)
        run = scan(db, args.level, args.threads)
        pairs, = db.execute('SELECT pairs FROM runs WHERE id=?', (run,)).fetchone()
        print(f'Run {run}, {pairs} directed pairs per mode. Numerical matches only.')
        for label, count, both in db.execute('SELECT class,count(*),sum(modes=2) FROM equations '
                                             'WHERE run=? GROUP BY class ORDER BY class', (run,)):
            print(f'{label}  {count} equations, {both} in both modes')
    elif args.command == 'runs':
        for row in db.execute('SELECT id,created,level,pairs,fingerprint FROM runs ORDER BY id'):
            print(*row, sep='\t')
    else:
        run = args.run if args.run is not None else db.execute('SELECT max(id) FROM runs').fetchone()[0]
        if not db.execute('SELECT 1 FROM runs WHERE id=?', (run,)).fetchone():
            parser.error('no such run')
        if args.command == 'review':
            if not args.note.strip():
                parser.error('review note cannot be empty')
            try:
                review(db, run, args.first, args.second, args.note)
            except ValueError as error:
                parser.error(str(error))
            return
        rows = db.execute("""
            SELECT e.class,q.modes,e.mode,e.target,e.formula,e.weight,e.places,e.residual,
                   t.source AS target_source,s.source AS input_source,ifnull(r.note,'') AS review
            FROM evidence e JOIN equations q USING(run,equation,class)
            JOIN constants t ON t.run=e.run AND t.name=e.target
            JOIN constants s ON s.run=e.run AND s.name=e.input
            LEFT JOIN reviews r ON r.run=e.run AND r.a=min(e.target,e.input) AND r.b=max(e.target,e.input)
            WHERE e.run=? AND ((e.class='candidate' AND r.note IS NULL) OR ? OR ? IN (e.input,e.target))
              AND (? IS NULL OR ? IN (e.input,e.target))
            ORDER BY q.modes DESC,q.places DESC,q.weight,e.equation,e.target,e.mode
            """, (run, args.all, args.name, args.name, args.name))
        print(*(c[0] for c in rows.description), sep='\t')
        for row in rows:
            print(*row, sep='\t')


if __name__ == '__main__':
    main()
