//! Numbers kept under an index: `megabuf` of expressions.

/// How many numbers there are.
pub const MEMORY_SIZE: u32 = 1 << 16;

/// Numbers per page, the unit in which they are cleared.
const PAGE: usize = 256;

/// An index without a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutsideMemory;

/// The numbers of `megabuf`, all 0 at the beginning. Takes memory only when one is written.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    numbers: Vec<f64>,
    /// One bit for each page that was written to.
    written: [u64; 4],
}

impl Memory {
    /// Without a number.
    pub const fn new() -> Self {
        Self {
            numbers: Vec::new(),
            written: [0; 4],
        }
    }

    /// Makes all numbers 0 again.
    pub(crate) fn clear(&mut self) {
        if self.written == [0; 4] {
            return;
        }
        for (at, page) in self.numbers.chunks_mut(PAGE).enumerate() {
            if self.written[at / 64] >> (at % 64) & 1 == 1 {
                page.fill(0.0);
            }
        }
        self.written = [0; 4];
    }

    pub(crate) fn load(&self, index: f64) -> Result<f64, OutsideMemory> {
        let at = place(index)?;
        Ok(self.numbers.get(at).copied().unwrap_or(0.0))
    }

    pub(crate) fn store(&mut self, index: f64, value: f64) -> Result<(), OutsideMemory> {
        let at = place(index)?;
        if self.numbers.is_empty() {
            self.numbers.resize(MEMORY_SIZE as usize, 0.0);
        }
        self.numbers[at] = value;
        self.written[at / PAGE / 64] |= 1 << (at / PAGE % 64);
        Ok(())
    }

    /// The index of the point nearest to `at` among `count` points of three numbers, the first
    /// one at `index` and each `stride` behind the one before; -1 if there are none.
    pub(crate) fn closest(
        &self,
        at: [f64; 3],
        index: f64,
        count: u32,
        stride: f64,
    ) -> Result<f64, OutsideMemory> {
        let (mut nearest, mut found) = (f64::INFINITY, -1.0);
        for number in 0..count {
            let first = index.trunc() + f64::from(number) * stride.trunc();
            let mut distance = 0.0;
            for (axis, own) in [0.0, 1.0, 2.0].into_iter().zip(at) {
                distance += (self.load(first + axis)? - own).powi(2);
            }
            if distance < nearest {
                nearest = distance;
                found = first;
            }
        }
        Ok(found)
    }
}

fn place(index: f64) -> Result<usize, OutsideMemory> {
    if index > -1.0 && index < f64::from(MEMORY_SIZE) {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked to be in the memory"
        )]
        return Ok(index as usize);
    }
    Err(OutsideMemory)
}
