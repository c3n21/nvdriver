import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


TOOL = Path(__file__).resolve().parents[2] / 'tools/gp106/display_trace.py'
BAR0 = 0x80000000
BAR1 = 0x7000000000
BAR3 = 0x7010000000


def access(kind, time, offset, value, *, base=BAR0, ident=4, width=4):
    return f'{kind} {width} {time} {ident} {base + offset:#x} {value:#x} 0x0 0\n'


class DisplayTraceTest(unittest.TestCase):
    def run_tool(self, trace, *args):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / 'mmiotrace.txt'
            path.write_text('VERSION 20070824\n' + trace)
            path.with_name('lspci.txt').write_text(
                '0000:01:00.0 VGA controller [10de:1c03]\n'
                '\tRegion 0: Memory at 80000000 (32-bit) [size=16M]\n'
                '\tRegion 1: Memory at 7000000000 (64-bit) [size=256M]\n'
                '\tRegion 3: Memory at 7010000000 (64-bit) [size=32M]\n')
            result = subprocess.run([sys.executable, TOOL, path, *args],
                                    capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def test_orders_selected_blocks_and_collapses_only_repeated_reads(self):
        out = self.run_tool(
            access('W', '1.0', 0x627100, 4) + 'MARK 2.0 MARK modeset\n'
            + access('W', '2.1', 0x627130, 2)
            + access('R', '2.2', 0x6100ac, 2) + access('R', '2.3', 0x6100ac, 2)
            + access('W', '2.4', 0x6100ac, 2) + access('W', '2.5', 0x6100ac, 2)
            + access('R', '2.6', 0x615944, 0x35e02)
            + access('R', '2.7', 0x615954, 0xaa)
            + 'MARK 3.0 MARK modeset_settled\n' + access('R', '3.1', 0x617e18, 2),
            '--phase', 'modeset')
        self.assertRegex(out, r'(?s)2\.1.*DPU.*CPUCTL_ALIAS.*2\.2.*SUPERVISOR_2.*x2.*2\.4.*ack.*2\.5.*ack.*2\.6.*VPLL.*2\.7.*VPLL.*unknown')
        self.assertIn('m9e-display-trace.md', out)
        self.assertNotIn('0x627100', out)
        self.assertNotIn('0x617e18', out)

    def test_aux_summary_stays_at_request_in_trace_order(self):
        out = self.run_tool('MARK 2.0 modeset\n' + ''.join(
            access(kind, time, reg, value) for kind, time, reg, value in (
                ('W', '2.1', 0xd9f0, 0x102), ('W', '2.2', 0xd9d0, 0x21),
                ('W', '2.3', 0xd9f4, 0x118000), ('W', '2.35', 0x617e18, 2),
                ('R', '2.4', 0xd9f4, 0x108000), ('R', '2.5', 0xd9f8, 0x10000000))))
        self.assertRegex(out, r'(?s)2\.3.*AUX\[2\].*CTRL.*AUXWR.*TRAINING_PATTERN_SET.*ACK.*data=\[21\].*2\.35.*SOR')

    def test_evo_push_reads_only_pre_put_bytes_from_an_explicit_live_map(self):
        trace = ('MAP 1.0 8 0x7000002000 0x10000 0x1000 0x0 0\n'
                 'MAP 1.1 18 0x7010002000 0x20000 0x1000 0x0 0\n'
                 'MARK 2.0 modeset\n')
        trace += access('W', '2.1', 0x610490, 0x1000013)
        trace += access('W', '2.2', 0x640000, 0)
        trace += access('W', '2.3', 0x2000, (0x1234 << 32) | 0x80414,
                        base=BAR1, ident=8, width=8)
        trace += access('W', '2.4', 0x2008, 0x5678, base=BAR1, ident=8)
        trace += access('W', '2.5', 0x640000, 12)
        trace += access('R', '2.6', 0x640004, 12)
        trace += access('W', '2.65', 0x654084, 12)
        trace += access('W', '2.7', 0x200c, 0x40080, base=BAR1, ident=8)
        trace += access('W', '2.8', 0x2010, 0x99, base=BAR3, ident=18)
        trace += access('W', '2.9', 0x640000, 20)
        trace += access('W', '2.91', 0x2010, 0x55, base=BAR1, ident=8)
        trace += 'UNMAP 2.92 8 0x0 0\n'
        trace += access('W', '2.93', 0x640000, 24)
        trace += access('W', '2.94', 0x640000, 0)
        out = self.run_tool(trace, '--push-map', '0:8')
        self.assertRegex(out, r'2\.1.*EVO.*Core.*CHANNEL_CTL')
        self.assertRegex(out, r'(?s)2\.5.*PUT.*0x0 -> 0xc.*0x0414.*RASTER_SIZE.*0x00001234.*0x0418.*0x00005678.*2\.6.*GET')
        self.assertRegex(out, r'2\.65.*Cursor.*0x654084.*unknown')
        self.assertIn('missing bytes', out)
        self.assertIn('map 8 not live', out)
        self.assertIn('wrap/reset', out)
        unmapped = self.run_tool(trace)
        self.assertIn('no proven BAR1/BAR3 binding', unmapped)
        self.assertNotIn('0x00001234', unmapped)

    def test_bar3_binding_rejects_a_truncated_packet_then_decodes_next_put(self):
        trace = ('MAP 1.0 18 0x7010002000 0x20000 0x1000 0x0 0\n'
                 'MARK 2.0 modeset\n' + access('W', '2.1', 0x644000, 0)
                 + access('W', '2.2', 0x2000, 0x80408, base=BAR3, ident=18)
                 + access('W', '2.3', 0x644000, 4)
                 + access('W', '2.4', 0x2004, 0x40080408, base=BAR3, ident=18)
                 + access('W', '2.5', 0x2008, 0x05a00d70, base=BAR3, ident=18)
                 + access('W', '2.6', 0x200c, 0x05a00d71, base=BAR3, ident=18)
                 + access('W', '2.7', 0x644000, 16))
        out = self.run_tool(trace, '--push-map', '4:18')
        self.assertIn('0x0 -> 0x4: incomplete method packet', out)
        self.assertIn('0x4 -> 0x10: 2 method write(s) (supplied map 18;', out)
        self.assertIn('0x0408 Base[head 3] SURFACE_SET_SIZE(0) = 0x05a00d70', out)
        self.assertIn('0x0408 Base[head 3] SURFACE_SET_SIZE(0) = 0x05a00d71', out)

    def test_loss_invalidates_mapping_bytes_and_put_baseline(self):
        out = self.run_tool('MARK 1.0 modeset\n' + access('W', '1.1', 0x640000, 0)
                            + 'MARK 2.0 Lost 5 events.\n'
                            + access('W', '2.1', 0x640000, 8))
        self.assertRegex(out, r'(?s)2\.0.*Lost 5 events.*2\.1.*unknown PUT baseline')


if __name__ == '__main__':
    unittest.main()
