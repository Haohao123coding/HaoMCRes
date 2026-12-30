// Shared java.util.Random sequence for Java Edition's legacy world calculations.
pub(crate) struct JavaRandom(u64);

const MULTIPLIER: u64 = 0x5deece66d;
const MASK: u64 = (1 << 48) - 1;

impl JavaRandom {
    pub(crate) fn new(seed: i64) -> Self {
        Self((seed as u64 ^ MULTIPLIER) & MASK)
    }

    pub(crate) fn next_bits(&mut self, bits: u32) -> u32 {
        self.0 = self.0.wrapping_mul(MULTIPLIER).wrapping_add(11) & MASK;
        (self.0 >> (48 - bits)) as u32
    }

    pub(crate) fn next_int(&mut self, bound: u32) -> u32 {
        if bound.is_power_of_two() {
            return ((u64::from(bound) * u64::from(self.next_bits(31))) >> 31) as u32;
        }
        loop {
            let bits = self.next_bits(31);
            let value = bits % bound;
            if bits - value + bound - 1 <= i32::MAX as u32 {
                return value;
            }
        }
    }
}
