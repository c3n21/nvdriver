extern crate std;
use super::*;
use std::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Read(u32),
    Write(u32, u32),
}

struct Mock {
    fifo_access: u32,
    ops: Vec<Op>,
}

impl Mock {
    fn new(fifo_access: u32) -> Self {
        Self {
            fifo_access,
            ops: Vec::new(),
        }
    }
}

impl RegisterIo for Mock {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.ops.push(Op::Read(offset));
        Ok(if offset == FIFO_ACCESS {
            self.fifo_access
        } else {
            0
        })
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.ops.push(Op::Write(offset, value));
        if offset == FIFO_ACCESS {
            self.fifo_access = value;
        }
        Ok(())
    }
}

#[test]
fn fifo_access_follows_nv033529rm() {
    let mut io = Mock::new(0xffff_ffff);
    set_fifo_access(&mut io, false).unwrap();
    assert_eq!(
        io.ops,
        [Op::Read(FIFO_ACCESS), Op::Write(FIFO_ACCESS, 0xfffe_fffe)]
    );
    let mut io = Mock::new(0x0000_0100);
    set_fifo_access(&mut io, true).unwrap();
    assert_eq!(
        io.ops,
        [Op::Read(FIFO_ACCESS), Op::Write(FIFO_ACCESS, 0x0001_0101)]
    );
}

// The GP106 FECS boot interrupt: before this module the Pascal path cleared it without the
// service bracket, so access the interrupt took away was never given back.
#[test]
fn a_serviced_interrupt_leaves_fifo_access_enabled() {
    let mut io = Mock::new(0);
    let serviced =
        service_gr_interrupt(&mut io, 0x4, |io| io.write32(GR_INTR, 0x0008_0000)).unwrap();
    assert!(serviced);
    assert_eq!(
        io.ops,
        [
            Op::Read(FIFO_ACCESS),
            Op::Write(FIFO_ACCESS, 0),
            Op::Write(GR_INTR, 0x0008_0000),
            Op::Read(FIFO_ACCESS),
            Op::Write(FIFO_ACCESS, FIFO_ACCESS_ENABLE),
        ]
    );
    assert_eq!(io.fifo_access & FIFO_ACCESS_ENABLE, FIFO_ACCESS_ENABLE);
}

#[test]
fn nothing_pending_touches_nothing() {
    let mut io = Mock::new(0);
    let serviced =
        service_gr_interrupt(&mut io, 0, |_| panic!("acknowledge must not run")).unwrap();
    assert!(!serviced);
    assert!(io.ops.is_empty());
}

#[test]
fn a_failed_acknowledge_still_restores_access() {
    let mut io = Mock::new(0x10001);
    let result = service_gr_interrupt(&mut io, 1, |_| Err(NvStatus(0x40)));
    assert_eq!(result, Err(NvStatus(0x40)));
    assert_eq!(io.fifo_access, FIFO_ACCESS_ENABLE);
}

#[test]
fn zcull_map_is_four_registers_for_a_gtx_1060() {
    // GP106 GTX 1060 6GB: 2 GPCs x 5 TPCs, tiles alternating between the GPCs.
    let tile = [0u8, 1, 0, 1, 0, 1, 0, 1, 0, 1];
    let words = zcull_map(&tile, 10, 2).unwrap();
    assert_eq!(words.len(), 4);
    // Entries: 0,0,1,1,2,2,3,3 | 4,4 | - | -
    assert_eq!(words, [0x3322_1100, 0x0000_0044, 0, 0]);
}

#[test]
fn zcull_map_covers_the_largest_pascal_topology() {
    // GP102: 6 GPCs x 5 TPCs = 30 entries, still inside 4 x 8.
    let tile: Vec<u8> = (0..30).map(|i| (i % 6) as u8).collect();
    let words = zcull_map(&tile, 30, 6).unwrap();
    // Tiles 0..7 visit GPCs 0,1,2,3,4,5,0,1: entries 0,0,0,0,0,0,1,1.
    assert_eq!(words[0], 0x1100_0000);
    assert_eq!(words[3] >> 24, 0, "entries 30 and 31 stay zero");
}

#[test]
fn zcull_map_refuses_inconsistent_input() {
    assert_eq!(zcull_map(&[0u8; 33], 33, 1), None);
    assert_eq!(zcull_map(&[2u8, 0], 2, 2), None, "GPC outside the topology");
    assert_eq!(
        zcull_map(&[0u8; 9], 9, 1),
        None,
        "more than 8 TPCs in one GPC"
    );
    assert_eq!(
        zcull_map(&[0u8; 4], 5, 1),
        None,
        "tile shorter than the TPC count"
    );
}
