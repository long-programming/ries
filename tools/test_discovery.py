"""Offline integration tests for the release binaries and catalog tools."""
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
