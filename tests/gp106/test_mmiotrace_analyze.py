import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


TOOL = Path(__file__).resolve().parents[2] / 'tools/gp106/mmiotrace_analyze.py'
HEADER = '''VERSION 20070824
PCIDEV 0100 10de1c03 0 e0000000 0 0 0 0 0 0 1000000 0 0 0 0 0 0
MAP 0.000001 7 0xe0000000 0xffff888100000000 0x1000000 0x0 0
'''


def access(kind, offset, value, time='1.000000', map_id=7, base=0xe0000000):
    return f'{kind} 4 {time} {map_id} {base + offset:#x} {value:#x} 0x0 0\n'


class AnalyzeTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.trace = self.root / 'mmiotrace.txt'

    def run_tool(self, command, *args, content):
        self.trace.write_text(HEADER + content)
        result = subprocess.run([sys.executable, TOOL, command, self.trace, *args],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def test_phases_and_unknown_units_with_map_fallback(self):
        out = self.run_tool('phases', content=(
            access('R', 0x100, 1) + 'MARK 2.000000 MARK modprobe\n'
            + access('W', 0x100, 1, '2.000001')
            + access('R', 0xf00000, 0, '2.000002')
            + 'UNMAP 3.000000 7 0x0 0\nMARK 4.000000 MARK end\n'))
        self.assertRegex(out, r'(?s)before-first-marker.*BAR0\s+R=1 W=0.*\[modprobe\].*BAR0\s+R=1 W=1')
        self.assertRegex(out, r'UNKNOWN\s+R=1 W=0')
        self.assertIn('[end]', out)

    def test_lspci_regions_prevent_unrelated_map_from_becoming_bar0(self):
        (self.root / 'lspci.txt').write_text('''0000:01:00.0 VGA controller [10de:1c03]
\tRegion 0: Memory at e0000000 (32-bit) [size=16M]
\tRegion 1: Memory at 100000000 (64-bit, prefetchable) [size=256M]
\tRegion 3: Memory at 110000000 (64-bit, prefetchable) [size=32M]
''')
        out = self.run_tool('phases', content=(
            'MAP 0.001000 8 0x100001000 0x10000 0x1000 0x0 0\n'
            'MAP 0.002000 9 0x110000000 0x20000 0x1000000 0x0 0\n'
            + access('R', 0x1000, 0, map_id=8, base=0x100000000)
            + access('W', 0, 0, map_id=9, base=0x110000000)))
        self.assertRegex(out, r'BAR1\s+R=1 W=0')
        self.assertRegex(out, r'BAR3\s+R=0 W=1')

    def test_poll_only_collapses_consecutive_identical_selected_reads(self):
        content = 'MARK 0.001000 cuda\n' + access('R', 0x140, 1) * 2
        content += access('R', 0x140, 2) + access('W', 0x140, 2) + access('R', 0x140, 2)
        content += 'MARK 2.000000 end\n' + access('R', 0x140, 1, '3.000000')
        out = self.run_tool('regs', '--range', '140-140', '--phase', 'cuda', content=content)
        self.assertEqual(len(out.splitlines()), 4)
        self.assertEqual(out.count('x2'), 1)
        self.assertNotIn('[end]', out)

    def test_dmem_direction_port_and_auto_increment(self):
        content = ''.join(access(kind, reg, val) for kind, reg, val in (
            ('W', 0x10a1c0, 0x01000080), ('W', 0x10a1c4, 0x04030201),
            ('W', 0x10a1c8, 0x02000100), ('R', 0x10a1cc, 0xddccbbaa),
            ('R', 0x10a1c4, 0), ('W', 0x10a1c4, 0x08070605),
            ('W', 0x10a1c0, 0x02000080), ('R', 0x10a1c4, 0x04030201),
            ('R', 0x10a1c4, 0x08070605)))
        out = self.run_tool('pmu', content=content)
        self.assertRegex(out, r'DMEM W port=0.*0x80.*0102030405060708')
        self.assertRegex(out, r'DMEM R port=0.*0x80.*0102030405060708')
        self.assertRegex(out, r'DMEM R port=1.*0x100.*aabbccdd')
        self.assertNotIn(' unit=', out)

    def test_pmu_uses_directional_queue_evidence_and_resets_after_loss(self):
        content = 'MARK 0.000100 MARK cuda\n'
        content += ''.join(access(kind, reg, val) for kind, reg, val in (
            ('R', 0x10a4a0, 0x80), ('R', 0x10a4b0, 0x78),
            ('W', 0x10a1c0, 0x01000080),
            ('W', 0x10a1c4, 0x42010818), ('W', 0x10a1c4, 0x04030201),
            ('W', 0x10a4a0, 0x88), ('R', 0x10a4c8, 0xc8),
            ('R', 0x10a4cc, 0xc0), ('W', 0x10a1c0, 0x020000c0),
            ('R', 0x10a1c4, 0x42000818), ('R', 0x10a1c4, 0x08070605),
            ('W', 0x10a4cc, 0xc8)))
        content += 'MARK 0.000000 Lost 3 events.\n' + access('W', 0x10a1c4, 0)
        out = self.run_tool('pmu', content=content)
        self.assertRegex(out, r'\[cuda\] CMD HPQ.*unit=0x18 size=8 ctrl=0x01 seq=0x42 payload=01020304')
        self.assertRegex(out, r'\[cuda\] MSG MSGQ.*unit=0x18 size=8 ctrl=0x00 seq=0x42 payload=05060708')
        self.assertRegex(out, r'\[cuda\].*DMEM W port=0.*unknown')
        self.assertLess(out.index('CMD HPQ'), out.index('MSG MSGQ'))
        self.assertIn('HPQ TAIL R4 0x10a4b0=0x00000078', out)

    def test_fbq_index_does_not_label_unrelated_dmem(self):
        out = self.run_tool('pmu', content=''.join(access(kind, reg, val) for kind, reg, val in (
            ('R', 0x10a4a0, 4), ('W', 0x10a1c0, 0x01000004),
            ('W', 0x10a1c4, 0x42010418), ('W', 0x10a4a0, 5))))
        self.assertIn('HPQ: packet not resolved', out)
        self.assertNotIn('CMD HPQ', out)

    def test_checklist_cites_evidence_and_missing_registers(self):
        out = self.run_tool('checklist', content=access('R', 0x610018, 0x02080000))
        self.assertRegex(out, r'(?s)m9a-display-rea\.md §.*R4 0x610018=0x02080000')
        self.assertRegex(out, r'(?m)^m2h-interrupt-latency\.md §5: MSI rearm .*not seen$')

    def test_diff_ignores_reads_and_physical_base_and_shows_changed_write(self):
        other = self.root / 'other.txt'
        other.write_text(HEADER.replace('0xe0000000', '0xd0000000')
                         + access('W', 0x140, 2, base=0xd0000000))
        out = self.run_tool('diff', other, '--range', '140-140', content=(
            access('R', 0x140, 5) + access('W', 0x140, 1)))
        self.assertIn('-W4 0x000140=0x00000001', out)
        self.assertIn('+W4 0x000140=0x00000002', out)
        self.assertNotIn('00000005', out)


if __name__ == '__main__':
    unittest.main()
