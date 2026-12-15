"""Offline integration tests for the release binaries and catalog tools."""
from fractions import Fraction
import sqlite3
import unittest
from unittest.mock import patch

import discover
import oeis


class Discovery(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(':memory:')
        self.addCleanup(self.db.close)
        self.db.execute('PRAGMA foreign_keys=ON')
        self.db.executescript(discover.SCHEMA)

    def test_catalog_run_and_idempotent_replay(self):
        run = discover.scan(self.db, -1, 2)
        self.assertEqual(discover.scan(self.db, -1, 1), run)
        count, = self.db.execute('SELECT count(*) FROM constants').fetchone()
        self.assertGreaterEqual(count, 213)
        self.assertEqual(self.db.execute('SELECT pairs FROM runs').fetchall(),
                         [(count * (count - 1),)])
        self.assertEqual(self.db.execute(
            "SELECT modes,directions,places FROM equations WHERE class='known control'"
        ).fetchall(), [(2, 2, 37)])
        self.assertEqual(self.db.execute(
            "SELECT count(*) FROM evidence WHERE input='omega' AND target='inverse_omega' "
            "AND class='known family' AND postfix='xr' AND weight=25"
        ).fetchone(), (2,))

        discover.review(self.db, run, 'omega', 'inverse_omega', 'one')
        discover.review(self.db, run, 'inverse_omega', 'omega', 'updated')
        self.assertEqual(self.db.execute('SELECT note FROM reviews').fetchall(), [('updated',)])
        with self.assertRaises(ValueError):
            discover.review(self.db, run, 'omega', 'omega', 'invalid')

    def test_reject_incomplete_second_pass(self):
        original = discover.output

        def truncated(binary, *args):
            if binary == discover.BINS[1] and args[0] == '--relations-tsv':
                return 'header\npartial\n'
            return original(binary, *args)

        with patch.object(discover, 'output', truncated), self.assertRaises(ValueError):
            discover.scan(self.db, -2, 1)
        self.assertFalse(self.db.execute('SELECT * FROM runs').fetchall())

    def test_full_recognition_study_preserves_the_pair_archive(self):
        run = discover.scan(self.db, -2, 2)
        study = discover.recognize(self.db, ['--catalog'])
        self.assertEqual(self.db.execute('SELECT id FROM runs').fetchall(), [(run,)])
        self.assertEqual(self.db.execute('SELECT DISTINCT method FROM identities ORDER BY method').fetchall(),
                         [('indexed',), ('polynomial',), ('pslq',)])
        self.assertEqual(self.db.execute('SELECT equation FROM terms WHERE study=? AND name=?',
                                         (study, 'deadline')).fetchall(), [('deadline - bstar - 1 = 0',)])
        self.assertFalse(self.db.execute('PRAGMA foreign_key_check').fetchall())

    def test_recognition_and_replay(self):
        opts = ['--pslq', 'euler_1_4,euler_gamma,pi,ln2']
        study = discover.recognize(self.db, opts)
        self.assertEqual(discover.recognize(self.db, opts), study)
        self.assertEqual(self.db.execute('SELECT count(*) FROM terms').fetchone(), (4,))
        self.assertEqual(self.db.execute("SELECT coefficient FROM terms WHERE name='euler_1_4'").fetchone(), (-8,))
        discover.recognize(self.db, ['--algebraic', 'plastic'])
        self.assertEqual(self.db.execute("SELECT count(*) FROM terms WHERE name='plastic'").fetchone(), (4,))
        self.assertFalse(self.db.execute('PRAGMA foreign_key_check').fetchall())

    def test_nonlinear_search_and_provenance(self):
        study = discover.recognize(self.db, ['--nonlinear', '--height', '2', '--triple-height', '1'])
        self.assertEqual(self.db.execute(
            "SELECT source FROM study_values WHERE study=? AND name='gauss*pi'", (study,)
        ).fetchone(), ('derived:gauss,pi',))
        self.assertIn(('product', 'lemniscate - gauss*pi = 0'), self.db.execute(
            'SELECT method,equation FROM identities WHERE study=?', (study,)).fetchall())
        self.assertFalse(self.db.execute("SELECT name FROM terms WHERE name='W(e)'").fetchall())
        self.assertFalse(self.db.execute('PRAGMA foreign_key_check').fetchall())

    def test_nonlinear_missing_operand(self):
        text = 'value\tx^2\t2\t25\tderived:x\n#\t1\t0\n'
        with patch('subprocess.check_output', return_value=text), self.assertRaises(ValueError):
            discover.recognize(self.db, ['--nonlinear'])

    def test_geometry_study(self):
        c = '1.5'+'0'*29
        study = discover.recognize(self.db, ['--geometry', c, '--degree', '3'])
        self.assertEqual(self.db.execute(
            'SELECT count(*) FROM study_values WHERE study=? AND source=?',
            (study, 'derived:'+c)).fetchone(), (11,))
        self.assertIn((f'x^3 - 2*x^2 + x - 4 = 0 (x = extent({c}))',), self.db.execute(
            'SELECT equation FROM identities WHERE study=?', (study,)).fetchall())

    def test_bad_evidence_rolls_back(self):
        text = ('value\tx\t1.4\t30\tuser\nhit\tpolynomial\tx\t-2,0,1\t0\t1e-30\tfake\n#\t1\t1\n')
        with patch('subprocess.check_output', return_value=text), self.assertRaises(ValueError):
            discover.recognize(self.db, ['--catalog'])
        self.assertFalse(self.db.execute('SELECT * FROM studies').fetchall())
        exact = {'x': (Fraction(1), Fraction(1, 100)), 'y': (Fraction(2), Fraction(1, 100))}
        with self.assertRaises(ValueError):
            discover.replay(exact, ['x', 'y'], [1, -1], False)

    def test_exact_rank(self):
        pivots = {}
        def classify(row):
            return discover.classify([(n, 1, k) for n, k in zip('abc', row)], pivots)
        self.assertEqual(classify([2, -1, 0]), 'basis row')
        self.assertEqual(classify([1, 0, -1]), 'basis row')
        self.assertEqual(classify([0, 1, -2]), 'dependent row')

    def test_inverse_keys(self):
        for expr, inverse in [('xr', 'xr'), ('x1+', 'x1-'), ('px*', 'xp/'), ('xq', 'xs'),
                              ('2x/', '2x/'), ('xl', 'xE')]:
            self.assertEqual(discover.equation('a', 'b', expr),
                             discover.equation('b', 'a', inverse))
        self.assertNotEqual(discover.equation('a', 'b', '1x-'),
                            discover.equation('b', 'a', 'x1-'))

    def test_offsets_and_bad_digits(self):
        row = dict(K='nonn,cons', O='0,1', S='1,2,3,', T='4,5,', U=','.join('6'*70))
        self.assertTrue(oeis.decimal(row).startswith('0.123456'))
        self.assertTrue(oeis.decimal(dict(row, O='1,1')).startswith('1.23456'))
        for change in [dict(O='2,1'), dict(K='cons,sign'), dict(K='nonn,cons,dead'),
                       dict(T='3,10,'), dict(U='8,9')]:
            self.assertIsNone(oeis.decimal(dict(row, **change)))


if __name__ == '__main__':
    unittest.main()
