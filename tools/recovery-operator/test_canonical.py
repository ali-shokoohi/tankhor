import unittest

import rfc8785


class CanonicalDependencyTest(unittest.TestCase):
    def test_rfc8785_section_3_2_4_utf8_octets(self):
        # The input is the example from §3.2.2; the octets are transcribed
        # independently from §3.2.4, https://www.rfc-editor.org/rfc/rfc8785.
        value = {'numbers': [333333333.33333329, 1E30, 4.50, 2e-3,
                             0.000000000000000000000000001],
                 'string': '€$\x0f\nA\'B"\\\\"/', 'literals': [None, True, False]}
        expected = bytes.fromhex('''
        7b 22 6c 69 74 65 72 61 6c 73 22 3a 5b 6e 75 6c 6c 2c 74 72 75
        65 2c 66 61 6c 73 65 5d 2c 22 6e 75 6d 62 65 72 73 22 3a 5b
        33 33 33 33 33 33 33 33 33 2e 33 33 33 33 33 33 33 2c 31 65
        2b 33 30 2c 34 2e 35 2c 30 2e 30 30 32 2c 31 65 2d 32 37 5d
        2c 22 73 74 72 69 6e 67 22 3a 22 e2 82 ac 24 5c 75 30 30 30
        66 5c 6e 41 27 42 5c 22 5c 5c 5c 5c 5c 22 2f 22 7d''')
        self.assertEqual(rfc8785.dumps(value), expected)
